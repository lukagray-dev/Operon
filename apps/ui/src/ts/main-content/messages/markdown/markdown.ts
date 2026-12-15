/**
 * Live Streaming Markdown Coordinator & DOM Post-Processor
 * (`apps/ui/src/ts/main-content/messages/markdown/markdown.ts`).
 *
 * Responsibilities:
 * - Renders user messages on send/load and assistant messages live as `TextDelta`
 *   tokens stream in using 60fps `requestAnimationFrame` batching.
 * - Enhances `<pre><code>` blocks with Highlight.js syntax highlighting, language
 *   badge, monochrome copy button, and line-number gutters.
 * - Typesets `.math.math-inline` and `.math.math-display` expressions via bundled KaTeX.
 * - Intercepts external links via `getRpc().call("shell.open_external", ...)` and
 *   wires interactive `[[n]]` citation pills.
 */

import { getRpc } from "../../../shared/rpc.js";
import { compileMarkdownToHtml } from "./parser.js";
import type { RenderMarkdownOptions } from "./types.js";

declare global {
  interface Window {
    katex?: {
      render(
        tex: string,
        element: HTMLElement,
        options?: { displayMode?: boolean; throwOnError?: boolean; errorColor?: string },
      ): void;
    };
    hljs?: {
      highlightElement(element: HTMLElement): void;
      getLanguage?(languageName: string): unknown;
      highlight(
        code: string,
        options: { language: string; ignoreIllegals?: boolean },
      ): { value: string };
    };
  }
}

interface StreamElementState {
  element: HTMLElement;
  latestText: string;
  options: RenderMarkdownOptions;
  onFrameCallback?: () => void;
}

class LiveMarkdownStreamManager {
  private readonly activeStreams = new Map<HTMLElement, StreamElementState>();
  private rafId: number | null = null;

  /**
   * Queues an updated accumulated Markdown string for an active streaming message
   * container, coalescing rapid token arrivals into at most one DOM update per frame.
   */
  public queueStreamUpdate(
    element: HTMLElement,
    fullText: string,
    options: RenderMarkdownOptions = {},
    onFrameComplete?: () => void,
  ): void {
    const existing = this.activeStreams.get(element);
    if (existing) {
      existing.latestText = fullText;
      existing.options = options;
      if (onFrameComplete) {
        existing.onFrameCallback = onFrameComplete;
      }
    } else {
      this.activeStreams.set(element, {
        element,
        latestText: fullText,
        options,
        onFrameCallback: onFrameComplete,
      });
    }

    this.scheduleFlush();
  }

  /**
   * Flushes the final Markdown output for a completed turn, running full KaTeX
   * math rendering, syntax highlighting, code-block card decoration, and citation wiring.
   */
  public finalizeStream(
    element: HTMLElement,
    fullText: string,
    options: RenderMarkdownOptions = {},
  ): void {
    this.activeStreams.delete(element);
    renderMarkdownIntoElement(element, fullText, {
      ...options,
      renderMath: options.renderMath ?? true,
    });
  }

  public cleanupElement(element: HTMLElement): void {
    this.activeStreams.delete(element);
  }

  public clearAll(): void {
    this.activeStreams.clear();
    if (this.rafId !== null && typeof cancelAnimationFrame === "function") {
      cancelAnimationFrame(this.rafId);
      this.rafId = null;
    }
  }

  private scheduleFlush(): void {
    if (this.rafId !== null) {
      return;
    }
    const schedule =
      typeof requestAnimationFrame === "function"
        ? requestAnimationFrame
        : (cb: FrameRequestCallback) => setTimeout(() => cb(Date.now()), 16) as unknown as number;

    this.rafId = schedule(() => {
      this.rafId = null;
      this.flushPendingStreams();
    });
  }

  private flushPendingStreams(): void {
    const entries = Array.from(this.activeStreams.values());
    this.activeStreams.clear();

    for (const state of entries) {
      if (!state.element.isConnected) {
        continue;
      }
      renderMarkdownIntoElement(state.element, state.latestText, {
        ...state.options,
        // Keep streaming updates lightweight by deferring KaTeX until finalization.
        renderMath: false,
      });
      state.onFrameCallback?.();
    }
  }
}

/** Singleton coordinator for 60fps streaming Markdown updates. */
export const liveMarkdownRenderer = new LiveMarkdownStreamManager();

/**
 * Compiles `markdownText`, mounts it inside `element`, and runs all post-processing
 * enhancements (Highlight.js, Code Cards, KaTeX, external link interception, citations).
 */
export function renderMarkdownIntoElement(
  element: HTMLElement,
  markdownText: string,
  options: RenderMarkdownOptions = {},
): void {
  const html = compileMarkdownToHtml(markdownText, options.sourcesByIndex);
  element.innerHTML = html;
  postProcessMarkdownElement(element, options);
}

/**
 * Applies syntax highlighting, Code Card headers/gutters, KaTeX typesetting,
 * external link interception, and citation pill click handlers onto a rendered container.
 */
export function postProcessMarkdownElement(
  container: HTMLElement,
  options: RenderMarkdownOptions = {},
): void {
  const enhanceCode = options.enhanceCodeBlocks ?? true;
  const highlightSyntax = options.highlightSyntax ?? true;
  const renderMath = options.renderMath ?? true;
  const interceptLinks = options.interceptLinks ?? true;
  const showLineNumbers = options.showLineNumbers ?? true;

  if (highlightSyntax) {
    highlightCodeBlocks(container);
  }
  if (enhanceCode) {
    enhanceCodeBlocks(container, showLineNumbers);
  }
  enhanceTables(container);
  if (renderMath) {
    renderMathFormulas(container);
  }
  if (interceptLinks) {
    interceptExternalLinks(container, options.onLocalLinkClick);
  }
  if (options.onCitationClick) {
    wireCitationPills(container, options.onCitationClick);
  }
}

function highlightCodeBlocks(container: HTMLElement): void {
  const hljs = typeof window !== "undefined" ? window.hljs : undefined;
  if (!hljs) {
    return;
  }
  const codeBlocks = container.querySelectorAll<HTMLElement>("pre code:not(.hljs)");
  for (const block of codeBlocks) {
    try {
      const langClass = Array.from(block.classList).find((c) => c.startsWith("language-"));
      const lang = langClass ? langClass.slice("language-".length).toLowerCase() : "";
      if (lang && typeof hljs.getLanguage === "function" && !hljs.getLanguage(lang)) {
        block.classList.add("hljs");
        continue;
      }
      hljs.highlightElement(block);
    } catch {
      // Fall back to unhighlighted monospace code cleanly.
    }
  }
}

function createLineNumbersElement(rawCode: string): HTMLElement {
  const gutter = document.createElement("div");
  gutter.className = "code-line-numbers";
  gutter.setAttribute("aria-hidden", "true");

  const lines = rawCode.replace(/\n$/, "").split("\n");
  const count = Math.max(1, lines.length);
  for (let i = 1; i <= count; i += 1) {
    const span = document.createElement("span");
    span.textContent = String(i);
    gutter.appendChild(span);
  }
  return gutter;
}

function enhanceCodeBlocks(container: HTMLElement, showLineNumbers: boolean): void {
  const preElements = container.querySelectorAll<HTMLPreElement>("pre");

  for (const pre of preElements) {
    if (pre.closest(".code-block-wrapper")) {
      continue;
    }

    const codeEl = pre.querySelector("code");
    const rawCode = codeEl ? (codeEl.textContent ?? "") : (pre.textContent ?? "");

    let lang = "code";
    if (codeEl) {
      for (const cls of codeEl.classList) {
        if (cls.startsWith("language-")) {
          const parsed = cls.slice("language-".length).toLowerCase().trim();
          if (parsed) {
            lang = parsed;
            break;
          }
        }
      }
    }

    const wrapper = document.createElement("div");
    wrapper.className = "code-block-wrapper";

    const header = document.createElement("div");
    header.className = "code-block-header";

    const langLabel = document.createElement("span");
    langLabel.className = "code-block-lang";
    langLabel.textContent = lang;

    const copyBtn = document.createElement("button");
    copyBtn.className = "code-block-copy-btn";
    copyBtn.type = "button";
    copyBtn.setAttribute("aria-label", "Copy code");
    copyBtn.setAttribute("data-tooltip", "Copy code");

    const copyIcon = document.createElement("span");
    copyIcon.className = "ui-icon code-block-copy-icon";
    copyIcon.setAttribute("aria-hidden", "true");

    const copyLabel = document.createElement("span");
    copyLabel.className = "code-block-copy-label";
    copyLabel.textContent = "Copy";

    copyBtn.appendChild(copyIcon);
    copyBtn.appendChild(copyLabel);

    copyBtn.addEventListener("click", (event) => {
      event.stopPropagation();
      void copyTextToClipboard(rawCode).then((copied) => {
        if (!copied) {
          return;
        }
        copyBtn.classList.add("copied");
        copyLabel.textContent = "Copied";
        window.setTimeout(() => {
          copyBtn.classList.remove("copied");
          copyLabel.textContent = "Copy";
        }, 1800);
      });
    });

    header.appendChild(langLabel);
    header.appendChild(copyBtn);

    const body = document.createElement("div");
    body.className = "code-block-body";
    if (showLineNumbers) {
      body.appendChild(createLineNumbersElement(rawCode));
    }

    if (pre.parentNode) {
      pre.parentNode.insertBefore(wrapper, pre);
      wrapper.appendChild(header);
      wrapper.appendChild(body);
      body.appendChild(pre);
    }
  }
}

function enhanceTables(container: HTMLElement): void {
  const tables = container.querySelectorAll<HTMLTableElement>("table");
  for (const table of tables) {
    if (table.parentElement?.classList.contains("markdown-table-scroll")) {
      continue;
    }
    table.classList.add("markdown-table");
    const scrollWrap = document.createElement("div");
    scrollWrap.className = "markdown-table-scroll";
    table.parentNode?.insertBefore(scrollWrap, table);
    scrollWrap.appendChild(table);
  }
}

function renderMathFormulas(container: HTMLElement): void {
  const katex = typeof window !== "undefined" ? window.katex : undefined;
  if (!katex) {
    return;
  }

  const inlineSpans = container.querySelectorAll<HTMLElement>(
    "span.math.math-inline:not(.katex-rendered)",
  );
  for (const el of inlineSpans) {
    el.classList.add("katex-rendered");
    const tex = el.textContent?.trim() ?? "";
    if (!tex) {
      continue;
    }
    try {
      katex.render(tex, el, { displayMode: false, throwOnError: false });
    } catch {
      // Keep raw TeX fallback cleanly if KaTeX rejects malformed expression.
    }
  }

  const displayBlocks = container.querySelectorAll<HTMLElement>(
    ".math.math-display:not(.katex-rendered)",
  );
  for (const el of displayBlocks) {
    el.classList.add("katex-rendered");
    const tex = el.textContent?.trim() ?? "";
    if (!tex) {
      continue;
    }
    try {
      katex.render(tex, el, { displayMode: true, throwOnError: false });
    } catch {
      // Keep raw TeX fallback cleanly.
    }
  }
}

function interceptExternalLinks(
  container: HTMLElement,
  onLocalLinkClick?: (href: string) => void,
): void {
  const links = container.querySelectorAll<HTMLAnchorElement>("a[href]:not(.handled-link)");
  for (const link of links) {
    link.classList.add("handled-link");
    const href = link.getAttribute("href");
    if (!href) {
      continue;
    }
    if (/^(https?|mailto):/i.test(href)) {
      link.setAttribute("target", "_blank");
      link.setAttribute("rel", "noopener noreferrer");
      link.addEventListener("click", (event) => {
        event.preventDefault();
        void getRpc()
          .call("shell.open_external", { url: href })
          .catch(() => {
            window.open(href, "_blank", "noopener,noreferrer");
          });
      });
    } else if (onLocalLinkClick && !href.startsWith("#")) {
      link.addEventListener("click", (event) => {
        event.preventDefault();
        onLocalLinkClick(href);
      });
    }
  }
}

function wireCitationPills(
  container: HTMLElement,
  onCitationClick: (sourceIndex: number, anchorElement: HTMLElement) => void,
): void {
  const pills = container.querySelectorAll<HTMLButtonElement>(
    "button.citation-pill:not(.handled-citation)",
  );
  for (const pill of pills) {
    pill.classList.add("handled-citation");
    pill.addEventListener("click", (event) => {
      event.stopPropagation();
      const idxAttr = pill.getAttribute("data-source-index");
      const idx = idxAttr ? Number.parseInt(idxAttr, 10) : Number.NaN;
      if (Number.isFinite(idx)) {
        onCitationClick(idx, pill);
      }
    });
  }
}

/** Copies text via Clipboard API with textarea fallback for constrained WebViews. */
export async function copyTextToClipboard(text: string): Promise<boolean> {
  if (typeof navigator !== "undefined" && navigator.clipboard?.writeText) {
    try {
      await navigator.clipboard.writeText(text);
      return true;
    } catch {
      // Fall through to execCommand fallback.
    }
  }
  if (typeof document === "undefined") {
    return false;
  }
  const textarea = document.createElement("textarea");
  textarea.value = text;
  textarea.style.position = "fixed";
  textarea.style.opacity = "0";
  document.body.appendChild(textarea);
  textarea.select();
  let ok = false;
  try {
    ok = document.execCommand("copy");
  } catch {
    ok = false;
  }
  textarea.remove();
  return ok;
}

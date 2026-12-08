/**
 * Pure, deterministic Markdown -> sanitized HTML compiler powered by `marked`
 * and `DOMPurify` (`apps/ui/src/ts/main-content/messages/markdown/parser.ts`).
 *
 * Designed to run identically in:
 * - Browser WebViews (strict CSP, zero inline scripts, zero bundlers)
 * - Node unit tests (`npm test`) without requiring `window` or `jsdom`.
 */

import type { SourceEntry } from "../../../shared/types.js";
import type { TokenizerAndRendererExtension, Tokens } from "../../../../../node_modules/marked/lib/marked.js";
import { Marked } from "./vendor/marked.esm.js";
import DOMPurify from "./vendor/purify.es.mjs";

const ALLOWED_LINK_PROTOCOLS = new Set(["http:", "https:", "mailto:", "file:"]);

/** Escapes special HTML characters so untrusted raw HTML or math strings are inert. */
export function escapeHtml(text: string): string {
  return text
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;")
    .replace(/'/g, "&#39;");
}

/**
 * Validates hyperlink/image URLs against safe schemes (`http:`, `https:`, `mailto:`, `file:`,
 * or fragment `#...` / relative paths), blocking `javascript:`, `vbscript:`, and `data:`.
 */
export function sanitizeUrl(rawHref: string | null | undefined): string | null {
  if (!rawHref) {
    return null;
  }
  const trimmed = rawHref.trim();
  if (!trimmed) {
    return null;
  }
  if (trimmed.startsWith("#") || trimmed.startsWith("/")) {
    return trimmed;
  }
  try {
    const parsed = new URL(trimmed);
    return ALLOWED_LINK_PROTOCOLS.has(parsed.protocol) ? trimmed : null;
  } catch {
    // Reject scheme-prefixed strings that failed `new URL(...)`, allow plain relative paths.
    if (/^[a-zA-Z][a-zA-Z0-9+.-]*:/.test(trimmed)) {
      return null;
    }
    return trimmed;
  }
}

interface MathToken extends Tokens.Generic {
  type: "blockMath" | "inlineMath";
  text: string;
}

interface CitationToken extends Tokens.Generic {
  type: "citation";
  index: number;
}

const blockMathExtension: TokenizerAndRendererExtension = {
  name: "blockMath",
  level: "block",
  start(src: string): number {
    return src.indexOf("$$");
  },
  tokenizer(src: string): MathToken | undefined {
    const match = /^\$\$([\s\S]+?)\$\$ *(?:\n+|$)/.exec(src);
    if (!match) {
      return undefined;
    }
    const tex = match[1].trim();
    if (!tex) {
      return undefined;
    }
    return {
      type: "blockMath",
      raw: match[0],
      text: tex,
    };
  },
  renderer(token): string {
    const mathToken = token as MathToken;
    return `<div class="math math-display">${escapeHtml(mathToken.text)}</div>\n`;
  },
};

const inlineMathExtension: TokenizerAndRendererExtension = {
  name: "inlineMath",
  level: "inline",
  start(src: string): number {
    return src.indexOf("$");
  },
  tokenizer(src: string): MathToken | undefined {
    // Require non-whitespace immediately inside `$...$` and avoid `$100` currency false positives.
    const match = /^\$(?!\$)([^\s$](?:[^$\n]*?[^\s$])?)\$(?!\d)/.exec(src);
    if (!match) {
      return undefined;
    }
    return {
      type: "inlineMath",
      raw: match[0],
      text: match[1].trim(),
    };
  },
  renderer(token): string {
    const mathToken = token as MathToken;
    return `<span class="math math-inline">${escapeHtml(mathToken.text)}</span>`;
  },
};

function createCitationExtension(
  sourcesByIndex?: ReadonlyMap<number, SourceEntry>,
): TokenizerAndRendererExtension {
  return {
    name: "citation",
    level: "inline",
    start(src: string): number {
      return src.indexOf("[[");
    },
    tokenizer(src: string): CitationToken | undefined {
      const match = /^\[\[(\d+)\]\]/.exec(src);
      if (!match) {
        return undefined;
      }
      const index = Number.parseInt(match[1], 10);
      if (!Number.isFinite(index) || index <= 0) {
        return undefined;
      }
      return {
        type: "citation",
        raw: match[0],
        index,
      };
    },
    renderer(token): string {
      const cit = token as CitationToken;
      const source = sourcesByIndex?.get(cit.index);
      const tooltipAttr = source
        ? ` data-tooltip="${escapeHtml(`${source.title}${source.domain ? ` (${source.domain})` : ""}`)}"`
        : "";
      return `<button type="button" class="citation-pill" data-source-index="${cit.index}" aria-label="Source ${cit.index}"${tooltipAttr}>${cit.index}</button>`;
    },
  };
}

/**
 * Compiles Markdown text into sanitized HTML.
 *
 * - Supports GFM tables, task lists, strikethrough, fenced code blocks, and blockquotes.
 * - Preserves `$...$` and `$$...$$` LaTeX blocks without Markdown emphasis corruption.
 * - Converts `[[n]]` tokens into interactive `.citation-pill` buttons.
 * - Escapes raw HTML blocks and unsafe URI protocols before passing through `DOMPurify`.
 */
export function compileMarkdownToHtml(
  markdownText: string,
  sourcesByIndex?: ReadonlyMap<number, SourceEntry>,
): string {
  if (!markdownText || markdownText.trim().length === 0) {
    return "";
  }

  const marked = new Marked({
    gfm: true,
    breaks: false,
  });

  marked.use({
    extensions: [
      blockMathExtension,
      inlineMathExtension,
      createCitationExtension(sourcesByIndex),
    ],
    renderer: {
      html({ text }): string {
        // Escape raw inline/block HTML so untrusted tags never execute even in non-DOM test envs.
        return escapeHtml(text);
      },
      link({ href, title, tokens }): string {
        const safeHref = sanitizeUrl(href);
        const labelHtml = this.parser.parseInline(tokens);
        if (!safeHref) {
          return labelHtml;
        }
        const titleAttr = title ? ` title="${escapeHtml(title)}"` : "";
        return `<a href="${escapeHtml(safeHref)}"${titleAttr}>${labelHtml}</a>`;
      },
      image({ href, title, text }): string {
        const safeHref = sanitizeUrl(href);
        if (!safeHref) {
          return escapeHtml(text || "");
        }
        const titleAttr = title ? ` title="${escapeHtml(title)}"` : "";
        return `<img src="${escapeHtml(safeHref)}" alt="${escapeHtml(text || "")}"${titleAttr} />`;
      },
    },
  });

  const compiled = marked.parse(markdownText) as string;

  // Run DOMPurify as defense-in-depth whenever a browser DOM is active.
  if (DOMPurify.isSupported) {
    return DOMPurify.sanitize(compiled, {
      ADD_TAGS: ["button"],
      ADD_ATTR: ["data-source-index", "data-tooltip", "type", "aria-label"],
      ALLOW_UNKNOWN_PROTOCOLS: false,
    });
  }

  return compiled;
}

/** Wire xterm's byte stream to one persistent desktop PTY per terminal instance. */
import { appState } from "../../../../shared/state.js";
import {
  closeTerminalIpc,
  resizeTerminalIpc,
  spawnTerminalSessionIpc,
  subscribeTerminalIpc,
  writeTerminalIpc,
  type TerminalDimensions,
} from "../ipc.js";
import { terminalState } from "../state.js";
import type { TerminalInstance } from "../types.js";

interface FitAddon {
  fit(): void;
}

interface XtermBufferLine {
  isWrapped: boolean;
  translateToString(trimRight?: boolean): string;
}

interface Xterm {
  cols: number;
  rows: number;
  buffer?: {
    active: {
      length: number;
      getLine(y: number): XtermBufferLine | undefined;
    };
  };
  open(parent: HTMLElement): void;
  write(data: string | Uint8Array): void;
  focus(): void;
  dispose(): void;
  loadAddon(addon: FitAddon): void;
  onData(handler: (data: string) => void): void;
  onResize(handler: (size: TerminalDimensions) => void): void;
}

interface Mount {
  element: HTMLElement;
  ready: Promise<boolean>;
  writes: Promise<void>;
  closed: boolean;
  exited: boolean;
  write(data: string | Uint8Array): void;
  focus(): void;
  fit(): void;
  readTail(maxLines: number, maxChars: number): { text: string; lineCount: number } | null;
  dispose(): void;
}

const mounts = new Map<string, Mount>();

function terminalDocument(): Document {
  const nonce = document.querySelector<HTMLStyleElement>("#terminal-style-nonce")?.nonce;
  if (!nonce) return document;
  // xterm creates theme and cell-metric styles through its document override.
  // Apply the page nonce to those elements without changing the shared CSP.
  return new Proxy(document, {
    get(target, property) {
      if (property === "createElement") {
        return (tag: string, options?: ElementCreationOptions) => {
          const element = target.createElement(tag, options);
          if (element instanceof HTMLStyleElement) element.nonce = nonce;
          return element;
        };
      }
      const value = Reflect.get(target, property, target);
      return typeof value === "function" ? value.bind(target) : value;
    },
  });
}

export function initTerminalNotifications(): void {
  subscribeTerminalIpc(
    (id, bytes) => mounts.get(id)?.write(bytes),
    (id, code) => {
      const mount = mounts.get(id);
      if (!mount) return;
      mount.exited = true;
      mount.write(`\r\n[Terminal exited${code === null ? "" : ` with code ${code}`}]\r\n`);
      terminalState.exited(id);
    },
  );
}

function queueInput(mount: Mount, id: string, data: string): void {
  // Webview IPC is concurrent. Serializing writes preserves the order of
  // keystrokes and terminal replies, including escapes and pasted text.
  mount.writes = mount.writes
    .then(async () => {
      if (!(await mount.ready) || mount.closed || mount.exited) return;
      let start = 0;
      while (start < data.length && !mount.closed && !mount.exited) {
        let end = Math.min(start + 8192, data.length);
        const boundary = data.charCodeAt(end - 1);
        if (end < data.length && boundary >= 0xd800 && boundary <= 0xdbff) end--;
        await writeTerminalIpc(id, data.slice(start, end));
        start = end;
      }
    })
    .catch((error) => {
      if (!mount.closed && !mount.exited) mount.write(`\r\n[${String(error)}]\r\n`);
    });
}

function createFallback(mount: Mount, id: string): void {
  const surface = document.createElement("div");
  surface.className = "terminal-fallback-surface";
  const output = document.createElement("pre");
  output.className = "terminal-fallback-entry";
  const form = document.createElement("form");
  form.className = "terminal-fallback-prompt-row";
  const input = document.createElement("input");
  input.className = "terminal-fallback-input";
  input.setAttribute("aria-label", "Terminal input");
  form.onsubmit = (event) => {
    event.preventDefault();
    queueInput(mount, id, input.value + "\r");
    input.value = "";
  };
  form.append(input);
  surface.append(output, form);
  mount.element.append(surface);
  const decoder = new TextDecoder();
  mount.write = (data) => {
    const text = typeof data === "string" ? data : decoder.decode(data, { stream: true });
    output.textContent = ((output.textContent ?? "") + text).slice(-65536);
    surface.scrollTop = surface.scrollHeight;
  };
  mount.readTail = (maxLines, maxChars) => {
    const raw = (output.textContent ?? "").replace(/\r\n/g, "\n").replace(/\r/g, "\n");
    return extractTailLines(raw.split("\n"), maxLines, maxChars);
  };
  mount.focus = () => input.focus();
}

function mountTerminal(pane: HTMLElement, instance: TerminalInstance): Mount {
  const element = document.createElement("div");
  element.className = "terminal-xterm-mount";
  const mount: Mount = {
    element,
    ready: Promise.resolve(false),
    writes: Promise.resolve(),
    closed: false,
    exited: false,
    write: () => {},
    focus: () => {},
    fit: () => {},
    readTail: () => null,
    dispose: () => {},
  };
  mounts.set(instance.id, mount);
  pane.append(element);

  const globals = window as unknown as {
    Terminal?: new (options: Record<string, unknown>) => Xterm;
    FitAddon?: { FitAddon?: new () => FitAddon };
  };
  let dimensions = { cols: 80, rows: 24 };
  if (globals.Terminal) {
    // The same configured code font also supplies xterm's character metrics.
    const fontFamily = getComputedStyle(element).getPropertyValue("--mono-font").trim();
    const xterm = new globals.Terminal({
      cursorBlink: true,
      cursorStyle: "block",
      fontFamily: fontFamily || "monospace",
      documentOverride: terminalDocument(),
      fontSize: 13,
      lineHeight: 1.45,
      scrollback: 2000,
      theme: {
        background: "#000000",
        foreground: "#e4e4e7",
        cursor: "#ffffff",
        cursorAccent: "#000000",
        selectionBackground: "rgba(255, 255, 255, 0.18)",
      },
    });
    const Fit = globals.FitAddon?.FitAddon;
    const addon = Fit ? new Fit() : undefined;
    if (addon) xterm.loadAddon(addon);
    xterm.open(element);
    mount.fit = () => {
      if (element.isConnected && element.clientWidth > 0 && element.clientHeight > 0) addon?.fit();
    };
    mount.fit();
    dimensions = { cols: xterm.cols, rows: xterm.rows };
    mount.write = (data) => xterm.write(data);
    mount.focus = () => xterm.focus();
    mount.readTail = (maxLines, maxChars) => {
      const buf = xterm.buffer?.active;
      if (!buf || buf.length === 0) return null;
      const logical: string[] = [];
      let current = "";
      for (let y = 0; y < buf.length; y++) {
        const line = buf.getLine(y);
        if (!line) continue;
        const text = line.translateToString(true);
        if (line.isWrapped && logical.length > 0) {
          current += text;
          logical[logical.length - 1] = current;
        } else {
          current = text;
          logical.push(current);
        }
      }
      return extractTailLines(logical, maxLines, maxChars);
    };
    xterm.onData((data) => queueInput(mount, instance.id, data));
    // Resize events can arrive faster than IPC. Send only the latest size and
    // wait for the previous resize before issuing another one.
    let pendingSize: TerminalDimensions | undefined;
    let resizeQueued = false;
    const flushResize = async () => {
      try {
        const ready = await mount.ready;
        while (ready && pendingSize && !mount.closed && !mount.exited) {
          const size = pendingSize;
          pendingSize = undefined;
          await resizeTerminalIpc(instance.id, size);
        }
      } catch (error) {
        if (!mount.closed && !mount.exited) mount.write(`\r\n[${String(error)}]\r\n`);
      } finally {
        resizeQueued = false;
      }
    };
    xterm.onResize((size) => {
      pendingSize = size;
      if (!resizeQueued) {
        resizeQueued = true;
        void flushResize();
      }
    });
    const observer = new ResizeObserver(mount.fit);
    observer.observe(element);
    mount.dispose = () => {
      observer.disconnect();
      xterm.dispose();
    };
  } else {
    createFallback(mount, instance.id);
  }

  mount.ready = spawnTerminalSessionIpc(instance.id, instance.cwd, dimensions)
    .then(({ shell, cwd }) => {
      if (!mount.closed) terminalState.started(instance.id, shell, cwd);
      return true;
    })
    .catch((error) => {
      if (!mount.closed) {
        mount.write(`\r\n[${String(error)}]\r\n`);
        terminalState.exited(instance.id);
      }
      return false;
    });
  return mount;
}

export function pruneClosedTerminalMounts(activeIds: ReadonlySet<string>): void {
  for (const [id, mount] of mounts) {
    if (activeIds.has(id)) continue;
    mounts.delete(id);
    mount.closed = true;
    mount.dispose();
    mount.element.remove();
    // Close after the spawn response, even when the user closes a starting tab.
    void mount.ready
      .then(async (started) => {
        if (started && !mount.exited) await closeTerminalIpc(id);
      })
      .catch(() => {});
  }
}

/**
 * Extracts the last `maxLines` lines (trimming trailing blank lines) and caps the result
 * at `maxChars` characters from the tail. Pure helper for Node unit testing.
 */
export function extractTailLines(
  rawLines: readonly string[],
  maxLines: number = 200,
  maxChars: number = 16_000,
): { text: string; lineCount: number } | null {
  let end = rawLines.length;
  while (end > 0 && rawLines[end - 1]!.trim().length === 0) {
    end -= 1;
  }
  if (end === 0) {
    return null;
  }
  const safeMaxLines = Math.max(1, Math.floor(maxLines));
  const slice = rawLines.slice(Math.max(0, end - safeMaxLines), end);
  let text = slice.join("\n");
  let lineCount = slice.length;
  if (text.length > maxChars) {
    const marker = "[... earlier lines truncated ...]\n";
    const budget = Math.max(0, maxChars - marker.length);
    text = marker + text.slice(text.length - budget);
    lineCount = text.split("\n").length;
  }
  return { text, lineCount };
}

/** Reads the last `maxLines` lines from the active Desktop terminal mount (or null if empty). */
export function readActiveTerminalTail(
  maxLines: number = 200,
  maxChars: number = 16_000,
): { text: string; lineCount: number } | null {
  const activeId = terminalState.getDisplayModel().activeTerminal?.id;
  if (activeId) {
    const activeMount = mounts.get(activeId);
    if (activeMount && !activeMount.closed) {
      return activeMount.readTail(maxLines, maxChars);
    }
  }
  // Fall back to the most recently mounted non-closed terminal tab if none is selected.
  const entries = Array.from(mounts.values()).reverse();
  for (const mount of entries) {
    if (!mount.closed) {
      return mount.readTail(maxLines, maxChars);
    }
  }
  return null;
}

export function renderTerminalMainContent(
  parent: HTMLElement,
  active: TerminalInstance | null,
): void {
  const previous = parent.querySelector<HTMLElement>(".terminal-main-pane");
  if (previous && previous.dataset.terminalId === (active?.id ?? "")) return;
  const pane = document.createElement("section");
  pane.className = "terminal-main-pane";
  pane.dataset.terminalId = active?.id ?? "";
  pane.setAttribute("aria-label", "Terminal viewport");
  if (previous) previous.replaceWith(pane);
  else parent.prepend(pane);

  if (!active) {
    const empty = document.createElement("div");
    empty.className = "terminal-empty-state";
    const message = document.createElement("p");
    message.className = "terminal-empty-text";
    message.textContent = "No terminals open.";
    const create = document.createElement("button");
    create.type = "button";
    create.className = "terminal-empty-cta";
    create.textContent = "New Terminal";
    create.onclick = () => terminalState.createTerminal(appState.getActiveWorkspaceDir());
    empty.append(message, create);
    pane.append(empty);
    return;
  }

  const mount = mounts.get(active.id) ?? mountTerminal(pane, active);
  if (mount.element.parentElement !== pane) pane.append(mount.element);
  requestAnimationFrame(() => {
    if (!mount.element.isConnected) return;
    mount.fit();
    mount.focus();
  });
}

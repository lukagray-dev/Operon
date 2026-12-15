/**
 * Terminal Main Content Viewport Renderer
 * (`apps/ui/src/ts/right-sidebar/main-content/terminal/main-content/terminalMain.ts`).
 *
 * Mounts the active terminal viewport on the left side of the Terminal panel:
 * - Uses bundled `window.Terminal` (`assets/vendor/xterm/xterm.js`) + `FitAddon`
 *   when loaded in the browser, routing commands through `terminal/ipc.ts` (`getRpc()`).
 * - Falls back cleanly to a lightweight accessible DOM terminal surface in headless
 *   or test environments without xterm loaded.
 */

import { execTerminalCommandIpc, spawnTerminalSessionIpc } from "../ipc.js";
import { terminalState } from "../state.js";
import type { TerminalInstance } from "../types.js";

interface XtermAddonLike {
  fit?: () => void;
  dispose?: () => void;
}

interface XtermTerminalLike {
  open(parent: HTMLElement): void;
  write(data: string): void;
  writeln(data: string): void;
  clear(): void;
  focus(): void;
  dispose(): void;
  loadAddon(addon: XtermAddonLike): void;
  onData(handler: (data: string) => void): { dispose?: () => void } | void;
}

interface XtermWindowGlobals {
  Terminal?: new (options: Record<string, unknown>) => XtermTerminalLike;
  FitAddon?: { FitAddon?: new () => XtermAddonLike };
}

interface CachedXtermMount {
  xterm: XtermTerminalLike;
  fitAddon: XtermAddonLike | null;
  wrapperEl: HTMLElement;
  inputBuffer: string;
  lastEntryCount: number;
  resizeObserver: ResizeObserver | null;
}

const xtermMounts = new Map<string, CachedXtermMount>();
const spawnedIds = new Set<string>();

function formatPromptAnsi(prefix: string): string {
  return `\x1b[37m${prefix}\x1b[0m`;
}

async function dispatchTerminalCommand(terminalId: string, rawCommand: string): Promise<void> {
  const pending = terminalState.recordSubmittedCommand(terminalId, rawCommand);
  if (!pending) {
    return;
  }

  try {
    const res = await execTerminalCommandIpc(terminalId, pending.cwd, pending.command);
    terminalState.finishCommand(terminalId, {
      output: res.is_error ? undefined : res.output,
      error: res.is_error ? res.output : undefined,
      cwd: res.cwd,
    });
  } catch (err) {
    terminalState.finishCommand(terminalId, {
      error: err instanceof Error ? err.message : String(err),
    });
  }
}

/** Triggers initial `terminal.spawn` handshake once per terminal tab ID. */
export function ensureTerminalSpawned(instance: TerminalInstance): void {
  if (spawnedIds.has(instance.id)) {
    return;
  }
  spawnedIds.add(instance.id);
  void spawnTerminalSessionIpc(instance.cwd === "." ? null : instance.cwd, instance.shellName)
    .then((res) => {
      terminalState.applySpawnMetadata(instance.id, {
        banner: res.banner,
        cwd: res.cwd,
        promptPrefix: res.prompt_prefix,
      });
    })
    .catch((err) => {
      terminalState.appendEntry(
        instance.id,
        "error",
        err instanceof Error ? err.message : String(err),
      );
    });
}

function hydrateXtermEntries(mount: CachedXtermMount, instance: TerminalInstance): void {
  if (instance.entries.length < mount.lastEntryCount) {
    mount.xterm.clear();
    mount.lastEntryCount = 0;
  }

  for (let i = mount.lastEntryCount; i < instance.entries.length; i++) {
    const entry = instance.entries[i];
    if (entry.kind === "banner") {
      mount.xterm.writeln(entry.text);
    } else if (entry.kind === "command") {
      if (i > 0) {
        mount.xterm.writeln("");
      }
      mount.xterm.write(`${formatPromptAnsi(`PS ${entry.cwdSnapshot}> `)}${entry.text}`);
    } else if (entry.kind === "error") {
      mount.xterm.writeln(`\r\n\x1b[31m${entry.text}\x1b[0m`);
    } else {
      mount.xterm.writeln(`\r\n${entry.text}`);
    }
  }

  const hadInitialRender = mount.lastEntryCount === 0;
  mount.lastEntryCount = instance.entries.length;

  const lastEntry = instance.entries[instance.entries.length - 1];
  if (hadInitialRender || (lastEntry && lastEntry.kind !== "banner")) {
    if (!hadInitialRender || instance.entries.length > 0) {
      mount.xterm.write(`\r\n${formatPromptAnsi(instance.promptPrefix)}`);
    }
  }
}

function getOrCreateXtermMount(instance: TerminalInstance): CachedXtermMount | null {
  const existing = xtermMounts.get(instance.id);
  if (existing) {
    return existing;
  }

  const globals = window as unknown as XtermWindowGlobals;
  if (typeof globals.Terminal !== "function") {
    return null;
  }

  const wrapperEl = document.createElement("div");
  wrapperEl.className = "terminal-xterm-mount";
  wrapperEl.dataset.terminalId = instance.id;

  const xterm = new globals.Terminal({
    cursorBlink: true,
    cursorStyle: "block",
    fontFamily: '"JetBrains Mono", "Cascadia Mono", Consolas, monospace',
    fontSize: 13,
    lineHeight: 1.45,
    scrollback: 2000,
    allowProposedApi: false,
    theme: {
      background: "#000000",
      foreground: "#e4e4e7",
      cursor: "#ffffff",
      cursorAccent: "#000000",
      selectionBackground: "rgba(255, 255, 255, 0.18)",
      black: "#000000",
      brightBlack: "#71717a",
      white: "#f4f4f5",
      brightWhite: "#ffffff",
    },
  });

  const FitAddonCtor = globals.FitAddon?.FitAddon;
  const fitAddon = typeof FitAddonCtor === "function" ? new FitAddonCtor() : null;
  if (fitAddon) {
    xterm.loadAddon(fitAddon);
  }

  xterm.open(wrapperEl);
  fitAddon?.fit?.();

  const mount: CachedXtermMount = {
    xterm,
    fitAddon,
    wrapperEl,
    inputBuffer: "",
    lastEntryCount: 0,
    resizeObserver: null,
  };

  if (typeof ResizeObserver !== "undefined") {
    const observer = new ResizeObserver(() => {
      fitAddon?.fit?.();
    });
    observer.observe(wrapperEl);
    mount.resizeObserver = observer;
  }

  xterm.onData((chunk: string) => {
    for (const ch of chunk) {
      if (ch === "\r") {
        const commandToRun = mount.inputBuffer;
        mount.inputBuffer = "";
        void dispatchTerminalCommand(instance.id, commandToRun);
        return;
      }
      if (ch === "\u007f" || ch === "\b") {
        if (mount.inputBuffer.length > 0) {
          mount.inputBuffer = mount.inputBuffer.slice(0, -1);
          xterm.write("\b \b");
        }
        continue;
      }
      if (ch === "\u0003") {
        mount.inputBuffer = "";
        const current = terminalState.getTerminals().find((t) => t.id === instance.id);
        xterm.write(`^C\r\n${formatPromptAnsi(current?.promptPrefix ?? instance.promptPrefix)}`);
        return;
      }
      if (ch === "\u000c") {
        mount.inputBuffer = "";
        terminalState.clearTerminal(instance.id);
        return;
      }
      if (ch >= " ") {
        mount.inputBuffer += ch;
        xterm.write(ch);
      }
    }
  });

  xtermMounts.set(instance.id, mount);
  return mount;
}

/** Disposes cached xterm mounts whose terminal IDs were closed. */
export function pruneClosedTerminalMounts(activeIds: ReadonlySet<string>): void {
  for (const [id, mount] of xtermMounts.entries()) {
    if (!activeIds.has(id)) {
      mount.resizeObserver?.disconnect();
      mount.fitAddon?.dispose?.();
      mount.xterm.dispose();
      mount.wrapperEl.remove();
      xtermMounts.delete(id);
      spawnedIds.delete(id);
    }
  }
}

/** Renders the left-hand Terminal viewport inside `parent`. */
export function renderTerminalMainContent(
  parent: HTMLElement,
  activeTerminal: TerminalInstance | null,
): void {
  const pane = document.createElement("section");
  pane.className = "terminal-main-pane";
  pane.setAttribute("aria-label", "Terminal Viewport");

  if (!activeTerminal) {
    const empty = document.createElement("div");
    empty.className = "terminal-empty-state";

    const msg = document.createElement("p");
    msg.className = "terminal-empty-text";
    msg.textContent = "No active terminal session.";

    const createBtn = document.createElement("button");
    createBtn.type = "button";
    createBtn.className = "terminal-empty-cta";
    createBtn.textContent = "New Terminal";
    createBtn.addEventListener("click", () => {
      terminalState.createTerminal(null);
    });

    empty.append(msg, createBtn);
    pane.appendChild(empty);
    parent.appendChild(pane);
    return;
  }

  ensureTerminalSpawned(activeTerminal);

  const mount = getOrCreateXtermMount(activeTerminal);
  if (mount) {
    hydrateXtermEntries(mount, activeTerminal);
    pane.appendChild(mount.wrapperEl);
    parent.appendChild(pane);

    requestAnimationFrame(() => {
      mount.fitAddon?.fit?.();
      mount.xterm.focus();
    });
    return;
  }

  // Accessible monochrome DOM terminal surface when running without window.Terminal.
  const surface = document.createElement("div");
  surface.className = "terminal-fallback-surface";

  for (const entry of activeTerminal.entries) {
    const block = document.createElement("div");
    block.className = `terminal-fallback-entry is-${entry.kind}`;
    if (entry.kind === "command") {
      const prompt = document.createElement("span");
      prompt.className = "terminal-fallback-prompt";
      prompt.textContent = activeTerminal.promptPrefix;
      const cmd = document.createElement("span");
      cmd.textContent = entry.text;
      block.append(prompt, cmd);
    } else {
      block.textContent = entry.text;
    }
    surface.appendChild(block);
  }

  const promptRow = document.createElement("form");
  promptRow.className = "terminal-fallback-prompt-row";
  promptRow.addEventListener("submit", (event) => {
    event.preventDefault();
    const input = promptRow.querySelector<HTMLInputElement>(".terminal-fallback-input");
    const cmd = input?.value ?? "";
    if (input) {
      input.value = "";
    }
    void dispatchTerminalCommand(activeTerminal.id, cmd);
  });

  const promptLabel = document.createElement("span");
  promptLabel.className = "terminal-fallback-prompt";
  promptLabel.textContent = activeTerminal.promptPrefix;

  const cmdInput = document.createElement("input");
  cmdInput.type = "text";
  cmdInput.className = "terminal-fallback-input";
  cmdInput.setAttribute("aria-label", "Terminal command input");
  cmdInput.autocomplete = "off";
  cmdInput.spellcheck = false;

  promptRow.append(promptLabel, cmdInput);
  surface.appendChild(promptRow);

  surface.addEventListener("click", () => {
    cmdInput.focus();
  });

  pane.appendChild(surface);
  parent.appendChild(pane);
}

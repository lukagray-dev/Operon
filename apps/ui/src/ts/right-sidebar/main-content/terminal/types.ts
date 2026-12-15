/**
 * Type definitions for the Right Sidebar Terminal Panel
 * (`apps/ui/src/ts/right-sidebar/main-content/terminal/types.ts`).
 */

/** Lifecycle status of an individual terminal instance. */
export type TerminalInstanceStatus = "idle" | "running" | "exited";

/** Single output chunk or entered command recorded in a terminal buffer. */
export interface TerminalBufferEntry {
  id: string;
  kind: "banner" | "command" | "output" | "error";
  text: string;
  cwdSnapshot: string;
  timestampMs: number;
}

/** Represents a single shell tab inside the Right Sidebar Terminal view. */
export interface TerminalInstance {
  id: string;
  title: string;
  shellName: string;
  cwd: string;
  status: TerminalInstanceStatus;
  bannerText: string;
  promptPrefix: string;
  entries: TerminalBufferEntry[];
  createdAtMs: number;
}

/** Pure, DOM-free view model consumed by the Terminal Main Content & Sidebar renderers. */
export interface TerminalDisplayModel {
  terminals: TerminalInstance[];
  activeTerminalId: string | null;
  activeTerminal: TerminalInstance | null;
  sidebarOpen: boolean;
}

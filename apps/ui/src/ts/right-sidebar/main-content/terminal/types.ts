/** Display state for a shell owned by the desktop terminal service. */
export interface TerminalInstance {
  id: string;
  title: string;
  cwd: string | null;
  status: "starting" | "running" | "exited";
}

export interface TerminalDisplayModel {
  terminals: TerminalInstance[];
  activeTerminalId: string | null;
  activeTerminal: TerminalInstance | null;
  sidebarOpen: boolean;
}

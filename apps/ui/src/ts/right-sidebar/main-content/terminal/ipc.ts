/** Terminal commands and notifications use the shared host transport. */
import { getRpc } from "../../../shared/rpc.js";

export interface TerminalDimensions {
  cols: number;
  rows: number;
}

interface TerminalOpened {
  terminal_id: string;
  shell: string;
  cwd: string;
}

export function spawnTerminalSessionIpc(
  terminalId: string,
  workspaceDir: string | null,
  dimensions: TerminalDimensions,
) {
  return getRpc().call<TerminalOpened>("terminal.spawn", {
    terminal_id: terminalId,
    workspace_dir: workspaceDir,
    ...dimensions,
  });
}

export function writeTerminalIpc(terminalId: string, data: string) {
  return getRpc().call("terminal.write", { terminal_id: terminalId, data });
}

export function resizeTerminalIpc(terminalId: string, dimensions: TerminalDimensions) {
  return getRpc().call("terminal.resize", { terminal_id: terminalId, ...dimensions });
}

export function closeTerminalIpc(terminalId: string) {
  return getRpc().call("terminal.close", { terminal_id: terminalId });
}

export function subscribeTerminalIpc(
  output: (terminalId: string, data: Uint8Array) => void,
  exit: (terminalId: string, exitCode: number | null) => void,
): () => void {
  const rpc = getRpc();
  const unsubscribeOutput = rpc.onNotification<{ terminal_id: string; data_base64: string }>(
    "terminal.output",
    (event) =>
      output(
        event.terminal_id,
        Uint8Array.from(atob(event.data_base64), (byte) => byte.charCodeAt(0)),
      ),
  );
  const unsubscribeExit = rpc.onNotification<{ terminal_id: string; exit_code: number | null }>(
    "terminal.exit",
    (event) => exit(event.terminal_id, event.exit_code),
  );
  return () => {
    unsubscribeOutput();
    unsubscribeExit();
  };
}

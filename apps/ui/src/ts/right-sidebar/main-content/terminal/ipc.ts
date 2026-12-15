/**
 * JSON-RPC 2.0 Transport Adapters for the Right Sidebar Terminal Panel
 * (`apps/ui/src/ts/right-sidebar/main-content/terminal/ipc.ts`).
 *
 * Strictly routes every terminal process request through `getRpc()`
 * (`docs/UI-ARCHITECTURE-AND-MOCKING.md`).
 */

import { getRpc } from "../../../shared/rpc.js";

export interface TerminalSpawnResult {
  terminal_id: string;
  shell: string;
  cwd: string;
  banner: string;
  prompt_prefix: string;
}

export interface TerminalExecResult {
  output: string;
  exit_code: number;
  cwd: string;
  is_error?: boolean;
}

/** Spawns a shell session in the daemon/mock transport and returns its banner/prompt. */
export async function spawnTerminalSessionIpc(
  workspaceDir: string | null,
  shellHint?: string,
): Promise<TerminalSpawnResult> {
  return getRpc().call<TerminalSpawnResult>("terminal.spawn", {
    workspace_dir: workspaceDir,
    shell: shellHint,
  });
}

/** Executes a terminal command line via the backend PTY / mock transport. */
export async function execTerminalCommandIpc(
  terminalId: string,
  cwd: string,
  command: string,
): Promise<TerminalExecResult> {
  return getRpc().call<TerminalExecResult>("terminal.exec", {
    terminal_id: terminalId,
    cwd,
    command,
  });
}

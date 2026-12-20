/**
 * Browser Settings RPC wrappers (`settings/main-content/browser/ipc.ts`).
 */

import { getRpc } from "../../../shared/rpc.js";
import type { AppConfig } from "../../../shared/types.js";
import { saveAppConfigIpc } from "../../ipc.js";

/** Persists `config/config.json` (including `browser` preferences) atomically. */
export function persistBrowserAppConfigIpc(
  app: AppConfig,
): Promise<{ ok: boolean; app: AppConfig }> {
  return saveAppConfigIpc(app);
}

/** Clears cookies and site storage (excluding cache/history) in Desktop's built-in browser. */
export function clearAllBrowserDataIpc(): Promise<{ ok: boolean; scope: string }> {
  return getRpc().call<{ ok: boolean; scope: string }>("browser.clear_all_data", {});
}

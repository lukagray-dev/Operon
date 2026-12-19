/**
 * JSON-RPC 2.0 adapter for General Settings (`general/ipc.ts`).
 */

import {
  saveAppConfigIpc,
  signInGoogleIpc,
  signOutGoogleIpc,
  syncNowIpc,
} from "../../ipc.js";
import type { AppConfig } from "../../../shared/types.js";

export function persistGeneralAppConfigIpc(
  app: AppConfig,
): Promise<{ ok: boolean; app: AppConfig }> {
  return saveAppConfigIpc(app);
}

export { signInGoogleIpc, signOutGoogleIpc, syncNowIpc };

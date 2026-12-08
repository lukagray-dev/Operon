/**
 * JSON-RPC 2.0 adapter for General Settings (`general/ipc.ts`).
 */

import {
  saveAppConfigIpc,
  saveProfileConfigIpc,
  signInGoogleIpc,
  signOutGoogleIpc,
  syncNowIpc,
} from "../../ipc.js";
import type { AppConfig, ProfileConfig } from "../../../shared/types.js";

export function persistGeneralAppConfigIpc(
  app: AppConfig,
): Promise<{ ok: boolean; app: AppConfig }> {
  return saveAppConfigIpc(app);
}

export function persistGeneralProfileIpc(
  profile: ProfileConfig,
): Promise<{ ok: boolean; profile_redacted: ProfileConfig }> {
  return saveProfileConfigIpc(profile);
}

export { signInGoogleIpc, signOutGoogleIpc, syncNowIpc };

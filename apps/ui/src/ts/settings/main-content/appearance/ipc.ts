/**
 * JSON-RPC 2.0 adapter for Appearance Settings (`appearance/ipc.ts`).
 */

import { saveAppConfigIpc } from "../../ipc.js";
import type { AppConfig } from "../../../shared/types.js";

export function persistAppearanceConfigIpc(
  app: AppConfig,
): Promise<{ ok: boolean; app: AppConfig }> {
  return saveAppConfigIpc(app);
}

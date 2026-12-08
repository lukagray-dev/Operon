/**
 * JSON-RPC 2.0 adapter for Permissions Settings (`permissions/ipc.ts`).
 */

import { savePermissionsConfigIpc } from "../../ipc.js";
import type { PermissionsConfig } from "../../../shared/types.js";

export function persistPermissionsConfigIpc(
  permissions: PermissionsConfig,
): Promise<{ ok: boolean; permissions: PermissionsConfig }> {
  return savePermissionsConfigIpc(permissions);
}

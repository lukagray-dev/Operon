/**
 * Shared JSON-RPC 2.0 adapter for the Settings shell (`apps/ui/src/ts/settings/ipc.ts`).
 *
 * Strictly delegates every backend call through `getRpc()` (`../shared/rpc.js`)
 * so Desktop, Mobile, VS Code, Chrome, and `?mock=1` previews behave identically.
 */

import { buildGoogleSignInParams, type GoogleSignInOverrides } from "../shared/authError.js";
import { openHostLink } from "../shared/links.js";
import { getRpc } from "../shared/rpc.js";
import type {
  AppConfig,
  AuthStatusResult,
  McpConfig,
  PermissionsConfig,
  ProfileConfig,
  SettingsBundle,
  SettingsTabId,
  ShellOpenSettingsResult,
  SyncNowResult,
  SystemInfoResult,
} from "../shared/types.js";

/** Fetches the complete `~/.operon/config/*` bundle (`settings.get`). */
export function getSettingsBundleIpc(): Promise<SettingsBundle> {
  return getRpc().call<SettingsBundle>("settings.get", {});
}

/** Saves `config/config.json` atomically (`settings.save_app`). */
export function saveAppConfigIpc(app: AppConfig): Promise<{ ok: boolean; app: AppConfig }> {
  return getRpc().call<{ ok: boolean; app: AppConfig }>("settings.save_app", { app });
}

/** Saves `config/profile.json` atomically (`settings.save_profile`). */
export function saveProfileConfigIpc(
  profile: ProfileConfig,
): Promise<{ ok: boolean; profile_redacted: ProfileConfig }> {
  return getRpc().call<{ ok: boolean; profile_redacted: ProfileConfig }>("settings.save_profile", {
    profile,
  });
}

/** Saves `config/permissions.json` atomically (`settings.save_permissions`). */
export function savePermissionsConfigIpc(
  permissions: PermissionsConfig,
): Promise<{ ok: boolean; permissions: PermissionsConfig }> {
  return getRpc().call<{ ok: boolean; permissions: PermissionsConfig }>(
    "settings.save_permissions",
    {
      permissions,
    },
  );
}

/** Saves `config/mcp.json` atomically (`settings.save_mcp`). */
export function saveMcpConfigIpc(mcp: McpConfig): Promise<{ ok: boolean; mcp: McpConfig }> {
  return getRpc().call<{ ok: boolean; mcp: McpConfig }>("settings.save_mcp", {
    mcp,
  });
}

/** Queries current Google OAuth status (`auth.status`). */
export function getAuthStatusIpc(): Promise<AuthStatusResult> {
  return getRpc().call<AuthStatusResult>("auth.status", {});
}

/** Initiates Google OAuth PKCE sign-in (`auth.signin`). */
export function signInGoogleIpc(overrides?: GoogleSignInOverrides): Promise<AuthStatusResult> {
  return getRpc().call<AuthStatusResult>("auth.signin", buildGoogleSignInParams(overrides));
}

/** Revokes local Google OAuth tokens (`auth.signout`). */
export function signOutGoogleIpc(): Promise<AuthStatusResult> {
  return getRpc().call<AuthStatusResult>("auth.signout", {});
}

/** Triggers immediate Google Drive `appDataFolder` sync (`sync.now`). */
export function syncNowIpc(): Promise<SyncNowResult> {
  return getRpc().call<SyncNowResult>("sync.now", {});
}

/** Queries daemon version, OS, `~/.operon` path, and host capabilities (`system.info`). */
export function getSystemInfoIpc(): Promise<SystemInfoResult> {
  return getRpc().call<SystemInfoResult>("system.info", {});
}

/** Opens an external HTTPS link from Settings/About locally on this device (`localOnly: true`). */
export function openExternalUrlIpc(url: string): Promise<{ ok: boolean }> {
  return openHostLink(url, { localOnly: true });
}

/**
 * Requests VS Code or Chrome host shells to open Settings in a dedicated editor/browser tab.
 * Returns `{ opened_in_tab: false }` when running in standalone browser `?mock=1` preview.
 */
export function openSettingsHostTabIpc(tab?: SettingsTabId): Promise<ShellOpenSettingsResult> {
  return getRpc().call<ShellOpenSettingsResult>("shell.open_settings", tab ? { tab } : {});
}

export { pickDirectoryWithFallback } from "../shared/directoryPicker.js";

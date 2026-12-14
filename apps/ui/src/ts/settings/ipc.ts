/**
 * Shared JSON-RPC 2.0 adapter for the Settings shell (`apps/ui/src/ts/settings/ipc.ts`).
 *
 * Strictly delegates every backend call through `getRpc()` (`../shared/rpc.js`)
 * so Desktop, Mobile, VS Code, Chrome, and `?mock=1` previews behave identically.
 */

import { buildGoogleSignInParams, type GoogleSignInOverrides } from "../shared/authError.js";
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

/** Opens an external HTTPS link via the host shell (`shell.open_external`). */
export function openExternalUrlIpc(url: string): Promise<{ ok: boolean }> {
  return getRpc().call<{ ok: boolean }>("shell.open_external", { url });
}

/**
 * Requests VS Code or Chrome host shells to open Settings in a dedicated editor/browser tab.
 * Returns `{ opened_in_tab: false }` when running in standalone browser `?mock=1` preview.
 */
export function openSettingsHostTabIpc(tab?: SettingsTabId): Promise<ShellOpenSettingsResult> {
  return getRpc().call<ShellOpenSettingsResult>("shell.open_settings", tab ? { tab } : {});
}

/** Minimal File System Access API shape for browsers supporting `showDirectoryPicker`. */
interface DirectoryPickerWindow extends Window {
  showDirectoryPicker?: (options?: { mode?: "read" | "readwrite" }) => Promise<{ name?: string }>;
}

/**
 * Triggers a hidden `<input type="file" webkitdirectory>` as a native OS folder picker
 * when `showDirectoryPicker` is unavailable or blocked (e.g. non-secure context).
 */
function pickDirectoryViaFileInput(): Promise<string | null> {
  if (typeof document === "undefined" || !document.body) {
    return Promise.resolve(null);
  }

  return new Promise<string | null>((resolve) => {
    const input = document.createElement("input") as HTMLInputElement & {
      webkitdirectory?: boolean;
    };
    input.type = "file";
    input.webkitdirectory = true;
    input.setAttribute("webkitdirectory", "");
    input.style.display = "none";

    let settled = false;
    const finish = (value: string | null) => {
      if (settled) return;
      settled = true;
      input.remove();
      resolve(value);
    };

    input.addEventListener("change", () => {
      const files = input.files;
      if (!files || files.length === 0) {
        finish(null);
        return;
      }
      // Browser security hides the full OS path, so extract the selected root folder name.
      const firstRel =
        (files[0] as File & { webkitRelativePath?: string }).webkitRelativePath || "";
      const rootFolder = firstRel.split("/")[0]?.trim() || files[0]?.name?.trim() || null;
      finish(rootFolder);
    });

    input.addEventListener("cancel", () => finish(null));
    document.body.appendChild(input);
    input.click();
  });
}

/**
 * Invokes the native OS folder picker via `shell.pick_directory` on Desktop and VS Code,
 * falling back to the browser's native OS directory picker (`showDirectoryPicker` or
 * `<input type="file" webkitdirectory>`) with zero custom popups.
 */
export async function pickDirectoryWithFallback(opts: {
  title: string;
  defaultPath?: string;
}): Promise<string | null> {
  try {
    const res = await getRpc().call<{ supported?: boolean; path?: string | null }>(
      "shell.pick_directory",
      {
        title: opts.title,
        default_path: opts.defaultPath ?? "",
      },
    );
    if (res.supported) {
      return res.path && res.path.trim() ? res.path.trim() : null;
    }
  } catch {
    // Host transport omitted `shell.pick_directory`; continue to browser native picker.
  }

  // Try modern File System Access API first so the OS folder dialog opens directly.
  const win = typeof window !== "undefined" ? (window as DirectoryPickerWindow) : null;
  if (win && typeof win.showDirectoryPicker === "function") {
    try {
      const handle = await win.showDirectoryPicker({ mode: "read" });
      return handle?.name && handle.name.trim() ? handle.name.trim() : null;
    } catch (error) {
      // If the user explicitly cancelled the OS picker, do not open a second dialog.
      if (error instanceof DOMException && error.name === "AbortError") {
        return null;
      }
    }
  }

  return pickDirectoryViaFileInput();
}

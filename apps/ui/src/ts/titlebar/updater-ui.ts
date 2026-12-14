/**
 * Desktop Titlebar Auto-Updater Controller (`apps/ui/src/ts/titlebar/updater-ui.ts`).
 *
 * Mirrors `D:\Nexus\Nexus Parent\desktop\`'s updater UX:
 * - Keeps `#btn-restart-to-update` hidden whenever status is `idle`, `checking`,
 *   `up-to-date`, `downloading`, or `error`.
 * - Shows `#btn-restart-to-update` in the titlebar as soon as Rust finishes
 *   downloading and verifying a newer GitHub stable release (`status === "ready"`).
 * - Runs a background check 4 seconds after startup and every 6 hours while
 *   `config.behavior.auto_update_checks` is enabled on `host === "desktop"`.
 * - Supports manual checks from `Help -> Check for update`.
 */

import { showConfirmDialog } from "../shared/dialog.js";
import { getRpc } from "../shared/rpc.js";
import { appState } from "../shared/state.js";
import type { RpcOkResult, UpdateStatusPayload } from "../shared/types.js";

const STARTUP_CHECK_DELAY_MS = 4000;
const PERIODIC_CHECK_INTERVAL_MS = 6 * 60 * 60 * 1000;

/** Updates visibility and tooltip of `#btn-restart-to-update` based on updater status. */
export function syncTitlebarUpdateButton(
  button: HTMLButtonElement | null,
  payload: UpdateStatusPayload | null,
): void {
  if (!button) {
    return;
  }

  const isReady = payload?.status === "ready";
  button.classList.toggle("hidden", !isReady);

  if (isReady && payload?.availableVersion) {
    button.setAttribute("title", `Restart to update to v${payload.availableVersion}`);
    button.setAttribute("aria-label", `Restart to update to v${payload.availableVersion}`);
  } else {
    button.setAttribute("title", "Restart to apply update");
    button.setAttribute("aria-label", "Restart to apply update");
  }
}

async function getUpdateStatusIpc(): Promise<UpdateStatusPayload> {
  return getRpc().call<UpdateStatusPayload>("updater.status");
}

async function checkForUpdatesIpc(manual: boolean): Promise<UpdateStatusPayload> {
  return getRpc().call<UpdateStatusPayload>("updater.check", { manual });
}

async function restartToUpdateIpc(): Promise<void> {
  await getRpc().call<RpcOkResult>("updater.restart");
}

/** Triggers a manual update check from `Help -> Check for update`. */
export async function runManualUpdateCheck(): Promise<UpdateStatusPayload | null> {
  if (appState.getHostKind() !== "desktop") {
    return null;
  }

  try {
    const result = await checkForUpdatesIpc(true);
    if (result.status === "ready" && result.availableVersion) {
      const shouldRestart = await showConfirmDialog({
        title: "Update Ready",
        message: `Operon v${result.availableVersion} has been downloaded and verified. Restart now to apply the update?`,
        confirmText: "Restart Now",
        cancelText: "Later",
        icon: "info",
      });
      if (shouldRestart) {
        await restartToUpdateIpc();
      }
    } else if (result.status === "up-to-date") {
      await showConfirmDialog({
        title: "Operon is Up to Date",
        message: `You are running the latest stable version (v${result.currentVersion}).`,
        confirmText: "OK",
        cancelText: "Close",
        icon: "info",
      });
    } else if (result.status === "error" && result.errorMessage) {
      await showConfirmDialog({
        title: "Update Check Failed",
        message: result.errorMessage,
        confirmText: "OK",
        cancelText: "Close",
        icon: "warning",
      });
    }
    return result;
  } catch (err) {
    const msg = err instanceof Error ? err.message : String(err);
    await showConfirmDialog({
      title: "Update Check Failed",
      message: msg,
      confirmText: "OK",
      cancelText: "Close",
      icon: "warning",
    });
    return null;
  }
}

/** Initializes the titlebar update button and the background auto-update scheduler. */
export function setupTitlebarUpdater(): () => void {
  const button = document.getElementById("btn-restart-to-update") as HTMLButtonElement | null;
  syncTitlebarUpdateButton(button, null);

  let disposed = false;
  let startupTimer: ReturnType<typeof setTimeout> | null = null;
  let periodicTimer: ReturnType<typeof setInterval> | null = null;

  const triggerBackgroundCheck = (): void => {
    if (disposed || appState.getHostKind() !== "desktop") {
      return;
    }
    if (!appState.getBehaviorPreferences().autoUpdateChecks) {
      return;
    }
    void checkForUpdatesIpc(false).catch((err) => {
      console.warn("[Titlebar:Updater] Background update check failed:", err);
    });
  };

  const syncScheduler = (enabled: boolean): void => {
    if (enabled && !periodicTimer) {
      periodicTimer = setInterval(triggerBackgroundCheck, PERIODIC_CHECK_INTERVAL_MS);
    } else if (!enabled && periodicTimer) {
      clearInterval(periodicTimer);
      periodicTimer = null;
    }
  };

  void getUpdateStatusIpc()
    .then((snapshot) => {
      if (!disposed) {
        syncTitlebarUpdateButton(button, snapshot);
      }
    })
    .catch(() => {
      // Safe fallback on non-desktop or mock previews.
    });

  const unlistenRpc = getRpc().onNotification<UpdateStatusPayload>(
    "updater.status",
    (payload) => {
      if (!disposed) {
        syncTitlebarUpdateButton(button, payload);
      }
    },
  );

  if (appState.getBehaviorPreferences().autoUpdateChecks) {
    startupTimer = setTimeout(triggerBackgroundCheck, STARTUP_CHECK_DELAY_MS);
    syncScheduler(true);
  }

  const unsubAppState = appState.subscribe(() => {
    syncScheduler(appState.getBehaviorPreferences().autoUpdateChecks);
  });

  button?.addEventListener("click", (event) => {
    event.stopPropagation();
    button.disabled = true;
    void restartToUpdateIpc().catch((err) => {
      button.disabled = false;
      const msg = err instanceof Error ? err.message : String(err);
      void showConfirmDialog({
        title: "Update Failed",
        message: msg,
        confirmText: "OK",
        cancelText: "Close",
        icon: "warning",
      });
    });
  });

  return () => {
    disposed = true;
    unlistenRpc();
    unsubAppState();
    if (startupTimer) {
      clearTimeout(startupTimer);
      startupTimer = null;
    }
    if (periodicTimer) {
      clearInterval(periodicTimer);
      periodicTimer = null;
    }
  };
}

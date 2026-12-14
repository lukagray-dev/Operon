/**
 * Desktop-only Titlebar entrypoint (`apps/ui/src/ts/titlebar/titlebar.ts`).
 *
 * Operon shares one static HTML/CSS/TS bundle across `desktop`, `mobile`,
 * `vscode`, and `chrome`. Only the Tauri Desktop app owns its own window
 * chrome, so `initTitlebar(host)` returns early on all non-desktop surfaces.
 */

import type { HostKind } from "../shared/types.js";
import { setupBrandLogoToggle, setupWindowActions } from "./actions.js";
import { setupMenus } from "./menu.js";
import { setupTitlebarUpdater } from "./updater-ui.js";

/**
 * Mounts titlebar event listeners when running inside the Desktop surface.
 * Returns `true` if initialized on `desktop`, or `false` if skipped on other surfaces.
 */
export function initTitlebar(host: HostKind): boolean {
  if (host !== "desktop") {
    return false;
  }

  setupBrandLogoToggle();
  setupMenus();
  setupWindowActions();
  setupTitlebarUpdater();
  return true;
}

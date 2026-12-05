/**
 * Desktop titlebar window controls: minimize, maximize/restore, close,
 * single-click drag vs. double-click maximize, and brand sidebar toggle.
 */

import { appState } from "../shared/state.js";
import {
  closeWindowIpc,
  isWindowMaximizedIpc,
  minimizeWindowIpc,
  startWindowDraggingIpc,
  toggleMaximizeWindowIpc,
} from "./ipc.js";

/** Action classified from a `mousedown` event on the Desktop titlebar. */
export type TitlebarPointerAction = "ignore" | "drag" | "toggle-maximize";

/**
 * Pure decision helper separating single-click drag from double-click maximize.
 *
 * Why this distinction matters on Windows / Tauri:
 * - Single primary click (`detail % 2 === 1`) starts native OS window dragging.
 * - Double click (`detail % 2 === 0`) toggles maximize/restore WITHOUT calling
 *   `start_dragging`; calling `start_dragging` on the second click would make
 *   Windows interpret it as an Aero Snap tear-off and immediately unmaximize.
 */
export function classifyTitlebarPointerDown(
  button: number,
  detail: number,
  isInteractiveTarget: boolean,
  isDragZone: boolean,
): TitlebarPointerAction {
  if (button !== 0 || isInteractiveTarget || !isDragZone) {
    return "ignore";
  }

  return detail % 2 === 0 ? "toggle-maximize" : "drag";
}

/** Synchronizes `#icon-max-restore` CSS classes and button tooltip with `isMaximized`. */
function renderMaximizeButton(
  maxBtn: HTMLElement | null,
  maxIcon: HTMLElement | null,
  isMaximized: boolean,
): void {
  if (maxIcon) {
    maxIcon.classList.toggle("icon-maximize", !isMaximized);
    maxIcon.classList.toggle("icon-unmaxmize", isMaximized);
  }
  if (maxBtn) {
    const label = isMaximized ? "Restore" : "Maximize";
    maxBtn.setAttribute("title", label);
    maxBtn.setAttribute("aria-label", `${label} window`);
  }
}

/** Attaches window control listeners, initial maximize sync, and OS resize sync. */
export function setupWindowActions(): void {
  const minBtn = document.getElementById("btn-minimize");
  const maxBtn = document.getElementById("btn-maximize");
  const closeBtn = document.getElementById("btn-close");
  const maxIcon = document.getElementById("icon-max-restore");

  minBtn?.addEventListener("click", (event) => {
    event.stopPropagation();
    void minimizeWindowIpc().catch((err) => {
      console.warn("[Titlebar] minimize failed:", err);
    });
  });

  maxBtn?.addEventListener("click", (event) => {
    event.stopPropagation();
    void toggleMaximizeWindowIpc()
      .then((isMax) => {
        appState.setIsMaximized(isMax);
      })
      .catch((err) => {
        console.warn("[Titlebar] toggle maximize failed:", err);
      });
  });

  closeBtn?.addEventListener("click", (event) => {
    event.stopPropagation();
    void closeWindowIpc().catch((err) => {
      console.warn("[Titlebar] close failed:", err);
    });
  });

  // Query initial window state in case the Desktop window launched maximized.
  void isWindowMaximizedIpc()
    .then((isMax) => {
      appState.setIsMaximized(isMax);
    })
    .catch(() => {
      // Safe fallback when opened without a native Desktop bridge or mock flag.
    });

  renderMaximizeButton(maxBtn, maxIcon, appState.getIsMaximized());
  appState.subscribe((snapshot) => {
    renderMaximizeButton(maxBtn, maxIcon, snapshot.isMaximized);
  });

  // Keep maximize/restore icon accurate after Aero Snap, Win+Up/Down, or OS resize.
  let resizeFramePending = false;
  window.addEventListener("resize", () => {
    if (resizeFramePending) {
      return;
    }
    resizeFramePending = true;
    requestAnimationFrame(() => {
      resizeFramePending = false;
      void isWindowMaximizedIpc()
        .then((isMax) => {
          appState.setIsMaximized(isMax);
        })
        .catch(() => {
          // Ignore resize sync failures outside Desktop/mock hosts.
        });
    });
  });

  setupWindowDragging();
}

/** Wires single-click dragging and double-click maximization on draggable titlebar areas. */
export function setupWindowDragging(): void {
  const titlebar = document.getElementById("app-titlebar");
  const dragSpacer = document.querySelector(".titlebar-drag-spacer");
  if (!titlebar) {
    return;
  }

  titlebar.addEventListener("mousedown", (event: MouseEvent) => {
    const target = event.target as HTMLElement | null;
    const isInteractive = Boolean(
      target?.closest("button") ||
        target?.closest(".dropdown-menu") ||
        target?.closest(".brand-container"),
    );
    const isDragZone = Boolean(
      target === titlebar ||
        target === dragSpacer ||
        target?.classList.contains("titlebar-left") ||
        target?.classList.contains("titlebar-menus"),
    );

    const action = classifyTitlebarPointerDown(
      event.button,
      event.detail,
      isInteractive,
      isDragZone,
    );

    if (action === "toggle-maximize") {
      void toggleMaximizeWindowIpc()
        .then((isMax) => {
          appState.setIsMaximized(isMax);
        })
        .catch((err) => {
          console.warn("[Titlebar] double-click maximize failed:", err);
        });
      return;
    }

    if (action === "drag") {
      void startWindowDraggingIpc().catch(() => {
        // Ignore drag failures in non-native browser preview tabs.
      });
    }
  });
}

/** Updates `#brand-toggle-icon` classes to show sidebar-opened vs sidebar-closed glyph. */
function renderBrandToggleGlyph(
  brandContainer: HTMLElement,
  brandToggleIcon: HTMLElement,
  sidebarOpen: boolean,
): void {
  brandToggleIcon.classList.toggle("brand-toggle-icon--opened", sidebarOpen);
  brandToggleIcon.classList.toggle("brand-toggle-icon--closed", !sidebarOpen);
  const label = sidebarOpen ? "Hide Left Sidebar" : "Show Left Sidebar";
  brandContainer.setAttribute("title", label);
  brandContainer.setAttribute("aria-label", label);
}

/** Wires the brand logo hover swap and click-to-toggle left sidebar action. */
export function setupBrandLogoToggle(): void {
  const brandContainer = document.getElementById("brand-container");
  const brandToggleIcon = document.getElementById("brand-toggle-icon");
  if (!brandContainer || !brandToggleIcon) {
    return;
  }

  renderBrandToggleGlyph(brandContainer, brandToggleIcon, appState.getSidebarOpen());
  appState.subscribe((snapshot) => {
    renderBrandToggleGlyph(brandContainer, brandToggleIcon, snapshot.sidebarOpen);
  });

  brandContainer.addEventListener("mouseenter", () => {
    brandContainer.classList.add("hovered");
  });

  brandContainer.addEventListener("mouseleave", () => {
    brandContainer.classList.remove("hovered");
  });

  brandContainer.addEventListener("click", (event) => {
    event.stopPropagation();
    appState.toggleSidebar();
  });
}

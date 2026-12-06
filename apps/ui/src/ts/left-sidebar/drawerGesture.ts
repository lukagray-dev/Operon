/**
 * Mobile Push-Drawer Swipe Gesture Controller (`apps/ui/src/ts/left-sidebar/drawerGesture.ts`).
 *
 * Directly mirrors the ChatGPT-style push drawer behavior from
 * `D:\Nexus\Nexus Parent\...\PushDrawerScaffold.kt`:
 * - Swiping horizontally anywhere on the main surface smoothly drags the left
 *   drawer in while pushing `#content-pane` to the right (`--drawer-progress` 0..1).
 * - Vertical scroll gestures (`|dy| >= |dx|`) are never hijacked.
 * - On release, fast flicks (`|velocity| > 420 px/s`) or drags past `45%` width
 *   snap open or closed smoothly.
 */

const SWIPE_SLOP_PX = 10;
const FLING_VELOCITY_THRESHOLD_PX_S = 420;
const SNAP_PROGRESS_THRESHOLD = 0.45;

/**
 * Decides whether a pointer movement vector should claim horizontal drawer dragging
 * instead of allowing vertical page/chat scrolling.
 */
export function shouldClaimHorizontalSwipe(
  dx: number,
  dy: number,
  thresholdPx: number = SWIPE_SLOP_PX,
): boolean {
  const absX = Math.abs(dx);
  const absY = Math.abs(dy);
  return absX >= thresholdPx && absX > absY * 1.15;
}

/** Clamps normalized drawer open progress strictly into `[0, 1]`. */
export function clampDrawerProgress(progress: number): number {
  if (!Number.isFinite(progress)) {
    return 0;
  }
  return Math.max(0, Math.min(1, progress));
}

/**
 * Resolves whether the push drawer should snap open (`true`) or closed (`false`)
 * upon pointer release, matching `PushDrawerScaffold.kt` velocity + midpoint rules.
 */
export function resolveDrawerSnapTarget(
  progress: number,
  velocityPxPerSec: number,
  currentlyOpen: boolean,
): boolean {
  if (velocityPxPerSec > FLING_VELOCITY_THRESHOLD_PX_S) {
    return true;
  }
  if (velocityPxPerSec < -FLING_VELOCITY_THRESHOLD_PX_S) {
    return false;
  }
  const clamped = clampDrawerProgress(progress);
  if (clamped === 0) {
    return false;
  }
  if (clamped === 1) {
    return true;
  }
  return clamped >= SNAP_PROGRESS_THRESHOLD || (currentlyOpen && clamped >= 0.55);
}

/**
 * Attaches touch/pointer horizontal drag listeners on `#main-viewport` for Mobile.
 * Updates `--drawer-progress` in real time during drag and invokes `onOpenChange`
 * when the gesture completes.
 */
export function setupMobilePushDrawerGesture(
  getIsOpen: () => boolean,
  onOpenChange: (open: boolean) => void,
): void {
  const viewport = document.getElementById("main-viewport");
  const sidebar = document.getElementById("left-sidebar");
  if (!viewport || !sidebar) {
    return;
  }

  let tracking = false;
  let dragging = false;
  let activePointerId: number | null = null;
  let startX = 0;
  let startY = 0;
  let lastX = 0;
  let lastTimeMs = 0;
  let velocityPxPerSec = 0;
  let startProgress = 0;
  let currentProgress = 0;
  let drawerWidthPx = 280;

  const isTargetInsideInteractiveControl = (target: EventTarget | null): boolean => {
    const el = target as HTMLElement | null;
    if (!el) {
      return false;
    }
    // Never hijack drags starting inside text inputs or modal overlays.
    return Boolean(el.closest("input, textarea, .dialog-overlay, .session-context-menu"));
  };

  viewport.addEventListener("pointerdown", (event: PointerEvent) => {
    if (event.button !== 0 || isTargetInsideInteractiveControl(event.target)) {
      return;
    }

    const rect = sidebar.getBoundingClientRect();
    drawerWidthPx = rect.width > 0 ? rect.width : 280;
    tracking = true;
    dragging = false;
    activePointerId = event.pointerId;
    startX = event.clientX;
    startY = event.clientY;
    lastX = event.clientX;
    lastTimeMs = performance.now();
    velocityPxPerSec = 0;
    startProgress = getIsOpen() ? 1 : 0;
    currentProgress = startProgress;
  });

  window.addEventListener("pointermove", (event: PointerEvent) => {
    if (!tracking || event.pointerId !== activePointerId) {
      return;
    }

    const dx = event.clientX - startX;
    const dy = event.clientY - startY;

    if (!dragging) {
      if (Math.abs(dy) >= SWIPE_SLOP_PX && Math.abs(dy) > Math.abs(dx)) {
        // Vertical scroll intent won—release gesture cleanly.
        tracking = false;
        activePointerId = null;
        return;
      }
      if (!shouldClaimHorizontalSwipe(dx, dy)) {
        return;
      }
      // Prevent opening gesture when swiping left while already closed, or right when already open.
      if ((startProgress === 0 && dx < 0) || (startProgress === 1 && dx > 0)) {
        tracking = false;
        activePointerId = null;
        return;
      }
      dragging = true;
      viewport.classList.add("is-dragging");
    }

    const now = performance.now();
    const dtSec = Math.max((now - lastTimeMs) / 1000, 0.001);
    velocityPxPerSec = (event.clientX - lastX) / dtSec;
    lastX = event.clientX;
    lastTimeMs = now;

    currentProgress = clampDrawerProgress(startProgress + dx / drawerWidthPx);
    viewport.style.setProperty("--drawer-progress", currentProgress.toFixed(4));
  });

  const finishGesture = (event: PointerEvent) => {
    if (!tracking || event.pointerId !== activePointerId) {
      return;
    }
    tracking = false;
    activePointerId = null;

    if (!dragging) {
      return;
    }
    dragging = false;
    viewport.classList.remove("is-dragging");

    const shouldOpen = resolveDrawerSnapTarget(currentProgress, velocityPxPerSec, getIsOpen());
    viewport.style.setProperty("--drawer-progress", shouldOpen ? "1" : "0");
    onOpenChange(shouldOpen);
  };

  window.addEventListener("pointerup", finishGesture);
  window.addEventListener("pointercancel", finishGesture);
}

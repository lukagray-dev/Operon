/**
 * Shared Liquid Glass Tooltip Controller (`apps/ui/src/ts/shared/tooltip.ts`).
 *
 * Replaces native OS/WebView `title="..."` popups with Operon's OLED Monochrome
 * + Liquid Glass floating tooltip overlay so hover hints match the app theme
 * identically across Desktop, VS Code, and Chrome (while staying suppressed on
 * touch interactions and `mobile`).
 */

/** Minimal bounding box shape matching DOMRect for pure layout calculations. */
export interface TooltipRect {
  left: number;
  top: number;
  right: number;
  bottom: number;
  width: number;
  height: number;
}

/** Width and height pair used for tooltip size and viewport bounds. */
export interface TooltipSize {
  width: number;
  height: number;
}

/** Computed screen coordinates and vertical placement direction for a tooltip. */
export interface TooltipCoordinates {
  left: number;
  top: number;
  placement: "top" | "bottom";
}

/** Parsed display label and optional keyboard shortcut badge extracted from tooltip text. */
export interface ParsedTooltipContent {
  label: string;
  shortcut: string | null;
}

const DEFAULT_SHOW_DELAY_MS = 360;
const WARM_SWITCH_DELAY_MS = 70;
const WARM_WINDOW_MS = 260;
const VIEWPORT_MARGIN_PX = 8;
const ANCHOR_GAP_PX = 7;

/**
 * Splits a trailing shortcut hint such as `"New conversation (Ctrl+N)"` into
 * the human label (`"New conversation"`) and key badge (`"Ctrl+N"`).
 * Normal parenthetical notes without modifier/navigation keys remain part of `label`.
 */
export function parseTooltipText(rawText: string): ParsedTooltipContent {
  const trimmed = rawText.trim();
  const match = trimmed.match(/^(.*?)\s*\(([^()]+)\)\s*$/);
  if (!match) {
    return { label: trimmed, shortcut: null };
  }

  const label = match[1].trim();
  const candidate = match[2].trim();
  const looksLikeShortcut =
    /^(?:Ctrl|Alt|Shift|Cmd|Meta|Super|Esc|Escape|Tab|Enter|Space|F\d{1,2})(?:\+.+)?$/i.test(
      candidate,
    );

  if (!label || !looksLikeShortcut) {
    return { label: trimmed, shortcut: null };
  }

  return { label, shortcut: candidate };
}

/**
 * Computes viewport-clamped `(left, top)` coordinates for a floating tooltip.
 *
 * Placement strategy:
 * - Prefer placing cleanly below `anchorRect` so top-bar tooltips don't clip the window edge.
 * - Flip above `anchorRect` when placing below would overflow the bottom margin.
 * - Center horizontally over `anchorRect`, then clamp inside `[margin, viewportWidth - width - margin]`
 *   so edge buttons (such as the top-right Close or Search icon) never clip outside the viewport.
 */
export function computeTooltipPosition(
  anchorRect: TooltipRect,
  tooltipSize: TooltipSize,
  viewportSize: TooltipSize,
  gap: number = ANCHOR_GAP_PX,
  margin: number = VIEWPORT_MARGIN_PX,
): TooltipCoordinates {
  const maxLeft = Math.max(margin, viewportSize.width - tooltipSize.width - margin);
  const centeredLeft = anchorRect.left + (anchorRect.width - tooltipSize.width) / 2;
  const left = Math.round(Math.max(margin, Math.min(maxLeft, centeredLeft)));

  const belowTop = anchorRect.bottom + gap;
  const fitsBelow = belowTop + tooltipSize.height <= viewportSize.height - margin;

  if (fitsBelow) {
    return {
      left,
      top: Math.round(Math.max(margin, belowTop)),
      placement: "bottom",
    };
  }

  const aboveTop = anchorRect.top - tooltipSize.height - gap;
  if (aboveTop >= margin) {
    return {
      left,
      top: Math.round(aboveTop),
      placement: "top",
    };
  }

  const maxTop = Math.max(margin, viewportSize.height - tooltipSize.height - margin);
  return {
    left,
    top: Math.round(Math.max(margin, Math.min(maxTop, belowTop))),
    placement: "bottom",
  };
}

/**
 * Converts any native HTML `title` attribute on `element` (or its descendants)
 * into `data-tooltip` and removes `title` so the OS/WebView never paints its
 * default rectangular tooltip on hover.
 */
export function promoteTooltipAttributes(target: ParentNode | Element): void {
  const promoteSingle = (el: Element): void => {
    if (!el.hasAttribute("title")) {
      return;
    }
    const raw = el.getAttribute("title");
    el.removeAttribute("title");

    const normalized = raw?.trim() ?? "";
    if (!normalized) {
      el.removeAttribute("data-tooltip");
      return;
    }

    el.setAttribute("data-tooltip", normalized);

    // Preserve screen-reader accessibility when icon-only controls had only `title`.
    if (!el.hasAttribute("aria-label") && (el.textContent?.trim() ?? "") === "") {
      el.setAttribute("aria-label", normalized);
    }
  };

  if (typeof Element !== "undefined" && target instanceof Element) {
    promoteSingle(target);
  }

  if ("querySelectorAll" in target) {
    const titled = target.querySelectorAll("[title]");
    for (const el of titled) {
      promoteSingle(el);
    }
  }
}

function findTooltipAnchor(node: EventTarget | null): HTMLElement | null {
  if (typeof HTMLElement === "undefined" || !(node instanceof Element)) {
    return null;
  }

  // Promote any `title` on the hovered element or its ancestors synchronously
  // before the browser's native hover timer can arm.
  let cursor: Element | null = node;
  while (cursor) {
    promoteTooltipAttributes(cursor);
    if (cursor instanceof HTMLElement && cursor.hasAttribute("data-tooltip")) {
      return cursor;
    }
    cursor = cursor.parentElement;
  }
  return null;
}

/**
 * Mounts the singleton `#operon-tooltip` overlay and observes DOM updates so all
 * static and dynamically rendered `title` attributes render using Operon's Liquid Glass theme.
 */
export function initTooltips(): () => void {
  if (typeof document === "undefined" || !document.body) {
    return () => {};
  }

  let tooltipEl = document.getElementById("operon-tooltip");
  if (!tooltipEl) {
    tooltipEl = document.createElement("div");
    tooltipEl.id = "operon-tooltip";
    tooltipEl.className = "ui-tooltip";
    tooltipEl.setAttribute("role", "tooltip");
    tooltipEl.hidden = true;
    document.body.appendChild(tooltipEl);
  }

  promoteTooltipAttributes(document);

  let activeAnchor: HTMLElement | null = null;
  let showTimer: number | undefined;
  let lastHiddenAt = 0;

  const clearPendingShow = (): void => {
    if (showTimer !== undefined) {
      window.clearTimeout(showTimer);
      showTimer = undefined;
    }
  };

  const renderContent = (rawText: string): void => {
    const parsed = parseTooltipText(rawText);
    tooltipEl!.textContent = "";

    const textSpan = document.createElement("span");
    textSpan.className = "ui-tooltip-text";
    textSpan.textContent = parsed.label;
    tooltipEl!.appendChild(textSpan);

    if (parsed.shortcut) {
      const kbd = document.createElement("kbd");
      kbd.className = "ui-tooltip-kbd";
      kbd.textContent = parsed.shortcut;
      tooltipEl!.appendChild(kbd);
    }
  };

  const positionAndShow = (anchor: HTMLElement): void => {
    const text = anchor.getAttribute("data-tooltip")?.trim() ?? "";
    if (!text || !anchor.isConnected) {
      hideTooltip();
      return;
    }

    renderContent(text);

    // Unhide briefly off-visible while keeping opacity at 0 so getBoundingClientRect()
    // reads the real rendered dimensions before clamping against the viewport.
    tooltipEl!.classList.remove("is-visible");
    tooltipEl!.hidden = false;

    const anchorRect = anchor.getBoundingClientRect();
    const tooltipRect = tooltipEl!.getBoundingClientRect();
    const coords = computeTooltipPosition(anchorRect, tooltipRect, {
      width: window.innerWidth,
      height: window.innerHeight,
    });

    tooltipEl!.dataset.placement = coords.placement;
    tooltipEl!.style.left = `${coords.left}px`;
    tooltipEl!.style.top = `${coords.top}px`;
    tooltipEl!.classList.add("is-visible");
  };

  const hideTooltip = (): void => {
    clearPendingShow();
    if (!tooltipEl!.hidden) {
      lastHiddenAt = Date.now();
    }
    activeAnchor = null;
    tooltipEl!.classList.remove("is-visible");
    tooltipEl!.hidden = true;
  };

  const scheduleShow = (anchor: HTMLElement, immediate: boolean): void => {
    clearPendingShow();
    activeAnchor = anchor;

    if (immediate) {
      positionAndShow(anchor);
      return;
    }

    const withinWarmWindow = Date.now() - lastHiddenAt < WARM_WINDOW_MS;
    const delay = withinWarmWindow ? WARM_SWITCH_DELAY_MS : DEFAULT_SHOW_DELAY_MS;
    showTimer = window.setTimeout(() => {
      showTimer = undefined;
      if (activeAnchor === anchor) {
        positionAndShow(anchor);
      }
    }, delay);
  };

  const onPointerOver = (event: PointerEvent): void => {
    // Do not display hover tooltips for touch taps on mobile/touchscreens.
    if (event.pointerType === "touch" || document.documentElement.dataset.host === "mobile") {
      return;
    }

    const anchor = findTooltipAnchor(event.target);
    if (!anchor) {
      return;
    }
    if (activeAnchor === anchor) {
      return;
    }
    scheduleShow(anchor, false);
  };

  const onPointerOut = (event: PointerEvent): void => {
    if (!activeAnchor) {
      return;
    }
    const related = event.relatedTarget as Node | null;
    if (related && activeAnchor.contains(related)) {
      return;
    }
    const nextAnchor = findTooltipAnchor(related);
    if (nextAnchor === activeAnchor) {
      return;
    }
    hideTooltip();
  };

  const onFocusIn = (event: FocusEvent): void => {
    if (document.documentElement.dataset.host === "mobile") {
      return;
    }
    const anchor = findTooltipAnchor(event.target);
    if (!anchor) {
      return;
    }
    let isKeyboardFocus = false;
    try {
      isKeyboardFocus = anchor.matches(":focus-visible");
    } catch {
      isKeyboardFocus = false;
    }
    if (isKeyboardFocus) {
      scheduleShow(anchor, true);
    }
  };

  const onFocusOut = (): void => {
    hideTooltip();
  };

  const onPointerDown = (): void => {
    hideTooltip();
  };

  const onKeyDown = (event: KeyboardEvent): void => {
    if (event.key === "Escape") {
      hideTooltip();
    }
  };

  const observer = new MutationObserver((mutations) => {
    for (const mutation of mutations) {
      if (mutation.type === "attributes" && mutation.target instanceof Element) {
        promoteTooltipAttributes(mutation.target);
        if (activeAnchor === mutation.target && !tooltipEl!.hidden) {
          positionAndShow(mutation.target as HTMLElement);
        }
      } else if (mutation.type === "childList") {
        for (const added of mutation.addedNodes) {
          if (added instanceof Element) {
            promoteTooltipAttributes(added);
          }
        }
      }
    }
  });

  observer.observe(document.body, {
    childList: true,
    subtree: true,
    attributes: true,
    attributeFilter: ["title"],
  });

  document.addEventListener("pointerover", onPointerOver);
  document.addEventListener("pointerout", onPointerOut);
  document.addEventListener("pointerdown", onPointerDown, true);
  document.addEventListener("focusin", onFocusIn);
  document.addEventListener("focusout", onFocusOut);
  document.addEventListener("keydown", onKeyDown);
  document.addEventListener("scroll", hideTooltip, true);
  window.addEventListener("blur", hideTooltip);
  window.addEventListener("resize", hideTooltip);

  return () => {
    hideTooltip();
    observer.disconnect();
    document.removeEventListener("pointerover", onPointerOver);
    document.removeEventListener("pointerout", onPointerOut);
    document.removeEventListener("pointerdown", onPointerDown, true);
    document.removeEventListener("focusin", onFocusIn);
    document.removeEventListener("focusout", onFocusOut);
    document.removeEventListener("keydown", onKeyDown);
    document.removeEventListener("scroll", hideTooltip, true);
    window.removeEventListener("blur", hideTooltip);
    window.removeEventListener("resize", hideTooltip);
  };
}

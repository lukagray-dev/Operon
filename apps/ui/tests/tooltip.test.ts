/**
 * Unit tests for Operon's shared Liquid Glass Tooltip system (`shared/tooltip.ts`):
 * - Shortcut keycap extraction (`parseTooltipText`)
 * - Viewport-clamped top/bottom tooltip positioning (`computeTooltipPosition`)
 */

import assert from "node:assert/strict";
import test from "node:test";
import { computeTooltipPosition, parseTooltipText } from "../src/ts/shared/tooltip.js";

test("parseTooltipText extracts trailing keyboard shortcuts without altering normal prose", () => {
  assert.deepEqual(parseTooltipText("New conversation (Ctrl+N)"), {
    label: "New conversation",
    shortcut: "Ctrl+N",
  });

  assert.deepEqual(parseTooltipText("Settings (Ctrl+,)"), {
    label: "Settings",
    shortcut: "Ctrl+,",
  });

  assert.deepEqual(parseTooltipText("Close panel (Escape)"), {
    label: "Close panel",
    shortcut: "Escape",
  });

  assert.deepEqual(parseTooltipText("Search conversation"), {
    label: "Search conversation",
    shortcut: null,
  });

  // Non-shortcut parenthetical descriptions must stay intact inside label.
  assert.deepEqual(parseTooltipText("Projects (Work mode)"), {
    label: "Projects (Work mode)",
    shortcut: null,
  });
});

test("computeTooltipPosition prefers below placement and clamps cleanly inside narrow viewports", () => {
  const viewport = { width: 400, height: 600 };

  // Centered button in comfortable vertical space places tooltip cleanly below it.
  const centered = computeTooltipPosition(
    { left: 180, top: 20, right: 210, bottom: 50, width: 30, height: 30 },
    { width: 120, height: 28 },
    viewport,
  );
  assert.deepEqual(centered, {
    left: 135,
    top: 57,
    placement: "bottom",
  });

  // Far-right button (e.g. top-right Search icon in sidebar) clamps inside right margin.
  const nearRightEdge = computeTooltipPosition(
    { left: 372, top: 10, right: 396, bottom: 40, width: 24, height: 30 },
    { width: 140, height: 28 },
    viewport,
  );
  assert.equal(nearRightEdge.placement, "bottom");
  assert.equal(nearRightEdge.left, 252);
  assert.equal(nearRightEdge.top, 47);

  // Far-left button clamps to left margin (8px).
  const nearLeftEdge = computeTooltipPosition(
    { left: 4, top: 12, right: 28, bottom: 42, width: 24, height: 30 },
    { width: 110, height: 28 },
    viewport,
  );
  assert.equal(nearLeftEdge.placement, "bottom");
  assert.equal(nearLeftEdge.left, 8);

  // Button near the bottom edge flips tooltip upward cleanly above the trigger.
  const nearBottom = computeTooltipPosition(
    { left: 120, top: 560, right: 220, bottom: 592, width: 100, height: 32 },
    { width: 140, height: 30 },
    viewport,
  );
  assert.deepEqual(nearBottom, {
    left: 100,
    top: 523,
    placement: "top",
  });
});

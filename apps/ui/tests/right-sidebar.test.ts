/**
 * Comprehensive unit tests for the Right Sidebar Tabbar, Shared Second Topbar,
 * Empty State, and Dedicated Explorer UI:
 * - Docked vs Overlay layout resolution across Desktop, compact Desktop, Mobile, VS Code & Chrome
 * - Tabbar lifecycle (`openTab`, file deduplication, `+` Empty State switch, `selectTab`, `closeTab`)
 * - Shared Second Topbar breadcrumb builder (`buildExplorerBreadcrumbs`, `resolveWorkspaceLabel`)
 * - Hierarchical Explorer tree construction (`buildExplorerTree`, `collectAllDirectoryPaths`,
 *   `extractFileContentFromSession`)
 * - Live omnibox search filtering across Artifacts & Modified Files
 */

import assert from "node:assert/strict";
import test from "node:test";
import { mapSessionBundleToUiItems } from "../src/ts/main-content/messages/shared/state.js";
import {
  buildExplorerTree,
  collectAllDirectoryPaths,
} from "../src/ts/right-sidebar/main-content/explorer/exp-sidebar/state.js";
import { extractFileContentFromSession } from "../src/ts/right-sidebar/main-content/explorer/exp-editor/state.js";
import {
  buildExplorerBreadcrumbs,
  resolveWorkspaceLabel,
} from "../src/ts/right-sidebar/second-topbar/secondTopbar.js";
import {
  buildRightSidebarDisplayModel,
  resolveRightSidebarLayoutMode,
  RIGHT_SIDEBAR_COMPACT_BREAKPOINT_PX,
  rightSidebarState,
  splitFileAndDirectory,
} from "../src/ts/right-sidebar/state.js";
import { createMockTransport } from "../src/ts/shared/mockTransport.js";
import { resetRpcForTests, RpcClient } from "../src/ts/shared/rpc.js";
import { appState } from "../src/ts/shared/state.js";
import type { SessionBundle } from "../src/ts/shared/types.js";

test("resolveRightSidebarLayoutMode handles Desktop docked, compact overlay, and non-desktop overlays", () => {
  assert.equal(
    resolveRightSidebarLayoutMode({
      hostKind: "desktop",
      rightSidebarOpen: false,
      viewportWidthPx: 1280,
    }),
    "hidden",
  );

  assert.equal(
    resolveRightSidebarLayoutMode({
      hostKind: "desktop",
      rightSidebarOpen: true,
      viewportWidthPx: 1280,
    }),
    "docked",
  );

  assert.equal(
    resolveRightSidebarLayoutMode({
      hostKind: "desktop",
      rightSidebarOpen: true,
      viewportWidthPx: RIGHT_SIDEBAR_COMPACT_BREAKPOINT_PX,
    }),
    "overlay",
  );

  for (const host of ["mobile", "vscode", "chrome"] as const) {
    assert.equal(
      resolveRightSidebarLayoutMode({
        hostKind: host,
        rightSidebarOpen: true,
        viewportWidthPx: 1280,
      }),
      "overlay",
    );
  }
});

test("splitFileAndDirectory separates basename and directory cleanly for POSIX and Windows paths", () => {
  assert.deepEqual(splitFileAndDirectory("apps/ui/src/css/main-content/input/input.css"), {
    fileName: "input.css",
    dirPath: "apps/ui/src/css/main-content/input",
  });

  assert.deepEqual(splitFileAndDirectory("crates\\operon-rs\\src\\config\\atomic.rs"), {
    fileName: "atomic.rs",
    dirPath: "crates/operon-rs/src/config",
  });

  assert.deepEqual(splitFileAndDirectory("README.md"), {
    fileName: "README.md",
    dirPath: "",
  });
});

test("rightSidebarState manages Tabbar open, deduplication, + Empty State toggle, and close lifecycle", () => {
  rightSidebarState.reset();

  // 1. Clicking Open File opens an Explorer tab with no file yet.
  const expTab = rightSidebarState.openTab({ kind: "explorer" });
  assert.equal(expTab.title, "Open File");
  assert.equal(rightSidebarState.getActiveTabId(), expTab.id);

  // 2. Selecting a file from Explorer updates the active empty Explorer tab in-place.
  const updated = rightSidebarState.openFileInActiveTab(
    "crates/operon-rs/src/config/loader/persistence.rs",
  );
  assert.equal(updated.id, expTab.id);
  assert.equal(updated.title, "persistence.rs");
  assert.equal(updated.filePath, "crates/operon-rs/src/config/loader/persistence.rs");

  // 3. Clicking `+` (`showEmptyState`) shows Empty State while preserving the open tab.
  rightSidebarState.showEmptyState();
  assert.equal(rightSidebarState.getActiveTabId(), null);
  assert.equal(rightSidebarState.getTabs().length, 1);

  // 4. Opening Side Question adds a second tab and activates it; re-opening persistence.rs focuses tab 1.
  const sideTab = rightSidebarState.openTab({ kind: "side-chat" });
  assert.equal(sideTab.title, "New Side Question");
  assert.equal(rightSidebarState.getTabs().length, 2);

  rightSidebarState.openTab({
    kind: "explorer",
    filePath: "crates/operon-rs/src/config/loader/persistence.rs",
  });
  assert.equal(rightSidebarState.getTabs().length, 2);
  assert.equal(rightSidebarState.getActiveTabId(), expTab.id);

  // 5. Closing active tab selects adjacent tab; closing last returns to Empty State.
  rightSidebarState.closeTab(expTab.id);
  assert.equal(rightSidebarState.getActiveTabId(), sideTab.id);
  rightSidebarState.closeTab(sideTab.id);
  assert.equal(rightSidebarState.getTabs().length, 0);
  assert.equal(rightSidebarState.getActiveTabId(), null);

  rightSidebarState.reset();
});

test("buildExplorerBreadcrumbs and buildExplorerTree construct sorted breadcrumbs and directory-first trees", () => {
  assert.equal(resolveWorkspaceLabel("D:\\Operon"), "Operon");
  assert.equal(resolveWorkspaceLabel(null), "Workspace");

  const crumbs = buildExplorerBreadcrumbs("D:\\Operon", "crates/operon-rs/src/config/atomic.rs");
  assert.deepEqual(
    crumbs.map((c) => c.label),
    ["Operon", "crates", "operon-rs", "src", "config", "atomic.rs"],
  );
  assert.equal(crumbs[0].isFile, false);
  assert.equal(crumbs[crumbs.length - 1].isFile, true);

  const tree = buildExplorerTree([
    { path: "README.md", kind: "file" },
    { path: "crates/operon-rs/src/lib.rs", kind: "file" },
    { path: "apps/ui/src/ts/app.ts", kind: "file" },
    { path: "docs", kind: "directory" },
  ]);

  // Directories (`apps`, `crates`, `docs`) precede root file (`README.md`) alphabetically.
  assert.deepEqual(
    tree.map((n) => `${n.kind}:${n.name}`),
    ["directory:apps", "directory:crates", "directory:docs", "file:README.md"],
  );

  const dirs = collectAllDirectoryPaths(tree);
  assert.ok(dirs.includes("apps/ui/src/ts"));
  assert.ok(dirs.includes("crates/operon-rs/src"));
});

test("buildRightSidebarDisplayModel exposes 5 quick actions, Artifacts, Modified Files, and session preview", async () => {
  const client = new RpcClient(createMockTransport("desktop"));
  resetRpcForTests(client);

  try {
    const res = await client.call<{ session: SessionBundle }>("session.get", {
      session_id: "wrk_01J9X9A1B2C3D4E5F6G7H8J9K0",
    });
    const uiItems = mapSessionBundleToUiItems(res.session);

    appState.resetForTests();
    appState.initHostDefaults("desktop");
    appState.setActiveMode("work");
    appState.selectSession(res.session.id, res.session.workspace_dir);
    appState.setRightSidebarOpen(true);
    rightSidebarState.reset();

    const model = buildRightSidebarDisplayModel(appState.getSnapshot(), uiItems, 1280);
    assert.equal(model.isOpen, true);
    assert.equal(model.isEmptyState, true);
    assert.equal(model.layoutMode, "docked");
    assert.deepEqual(
      model.quickActions.map((a) => a.label),
      ["Review", "Open File", "Terminal", "Browser", "Side Question"],
    );
    assert.equal(model.totalArtifactCount, 2);
    assert.ok(model.totalModifiedCount >= 2);

    const preview = extractFileContentFromSession(uiItems, "crates/operon-rs/src/config/atomic.rs");
    assert.ok(preview);
    assert.equal(preview.language, "rust");
    assert.ok(preview.content.includes("write_atomic"));

    // Search query filters both Artifacts and Modified Files while preserving total counts.
    const filtered = buildRightSidebarDisplayModel(appState.getSnapshot(), uiItems, 1280, "atomic");
    assert.equal(filtered.totalArtifactCount, 2);
    assert.equal(filtered.artifacts.length, 0);
    assert.equal(filtered.modifiedFiles.length, 1);
    assert.equal(filtered.modifiedFiles[0].fileName, "atomic.rs");
  } finally {
    rightSidebarState.reset();
    resetRpcForTests(null);
    appState.resetForTests();
  }
});

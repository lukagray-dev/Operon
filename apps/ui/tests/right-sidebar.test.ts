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
import { resolveArtifactDocument } from "../src/ts/right-sidebar/main-content/artifacts/state.js";
import {
  buildExplorerTree,
  collectAllDirectoryPaths,
} from "../src/ts/right-sidebar/main-content/explorer/exp-sidebar/state.js";
import { extractFileContentFromSession } from "../src/ts/right-sidebar/main-content/explorer/exp-editor/state.js";
import { commitReviewChangesIpc } from "../src/ts/right-sidebar/main-content/review/ipc.js";
import {
  extractReviewChangesFromMessages,
  reviewState,
} from "../src/ts/right-sidebar/main-content/review/state.js";
import { sendSideQuestionIpc } from "../src/ts/right-sidebar/main-content/side-question/ipc.js";
import {
  deriveSideQuestionTitle,
  sideQuestionState,
} from "../src/ts/right-sidebar/main-content/side-question/state.js";
import {
  execTerminalCommandIpc,
  spawnTerminalSessionIpc,
} from "../src/ts/right-sidebar/main-content/terminal/ipc.js";
import {
  resolveDefaultShellSpec,
  terminalState,
} from "../src/ts/right-sidebar/main-content/terminal/state.js";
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

test("terminalState and terminal IPC route spawn and command execution strictly through mockTransport", async () => {
  const client = new RpcClient(createMockTransport("desktop"));
  resetRpcForTests(client);
  terminalState.reset();

  const winSpec = resolveDefaultShellSpec("D:\\Operon");
  assert.equal(winSpec.shellName, "powershell.exe");
  assert.equal(winSpec.promptPrefix, "PS D:\\Operon> ");

  const posixSpec = resolveDefaultShellSpec("/home/operon/repo");
  assert.equal(posixSpec.shellName, "bash");
  assert.equal(posixSpec.promptPrefix, "/home/operon/repo $ ");

  try {
    const first = terminalState.ensureDefaultTerminal("D:\\Operon");
    assert.equal(first.title, "powershell.exe");
    assert.equal(terminalState.isSidebarOpen(), true);

    const spawned = await spawnTerminalSessionIpc("D:\\Operon", first.shellName);
    terminalState.applySpawnMetadata(first.id, {
      banner: spawned.banner,
      cwd: spawned.cwd,
      promptPrefix: spawned.prompt_prefix,
    });
    assert.ok(spawned.banner.includes("Windows PowerShell"));

    const pendingPwd = terminalState.recordSubmittedCommand(first.id, "pwd");
    assert.ok(pendingPwd);
    const pwdRes = await execTerminalCommandIpc(first.id, pendingPwd.cwd, pendingPwd.command);
    terminalState.finishCommand(first.id, { output: pwdRes.output, cwd: pwdRes.cwd });

    const pendingEcho = terminalState.recordSubmittedCommand(first.id, "echo Hello Operon");
    assert.ok(pendingEcho);
    const echoRes = await execTerminalCommandIpc(first.id, pendingEcho.cwd, pendingEcho.command);
    terminalState.finishCommand(first.id, { output: echoRes.output, cwd: echoRes.cwd });

    let updated = terminalState.getActiveTerminal();
    assert.ok(updated);
    assert.ok(updated.entries.some((e) => e.text === "D:\\Operon"));
    assert.ok(updated.entries.some((e) => e.text === "Hello Operon"));

    const second = terminalState.createTerminal("D:\\Operon");
    assert.equal(second.title, "powershell.exe (2)");
    assert.equal(terminalState.getActiveTerminalId(), second.id);

    terminalState.toggleSidebar();
    assert.equal(terminalState.isSidebarOpen(), false);

    assert.equal(terminalState.recordSubmittedCommand(first.id, "clear"), null);
    terminalState.selectTerminal(first.id);
    updated = terminalState.getActiveTerminal();
    assert.equal(updated?.entries.length, 0);

    terminalState.closeTerminal(first.id);
    assert.equal(terminalState.getActiveTerminalId(), second.id);
  } finally {
    terminalState.reset();
    resetRpcForTests(null);
  }
});

test("sideQuestionState transitions from New Side Question to titled RPC turns via mockTransport", async () => {
  const client = new RpcClient(createMockTransport("desktop"));
  resetRpcForTests(client);
  rightSidebarState.reset();
  sideQuestionState.reset();
  appState.resetForTests();

  try {
    const tab = rightSidebarState.openTab({ kind: "side-chat" });
    assert.equal(tab.title, "New Side Question");

    const emptyModel = sideQuestionState.buildDisplayModel(
      tab.id,
      appState.getSelectedModel("work"),
    );
    assert.equal(emptyModel.hasPrompted, false);
    assert.equal(emptyModel.secondTopbarTitle, "New Side Question");
    assert.equal(emptyModel.turns.length, 0);
    assert.equal(emptyModel.canSend, false);

    assert.equal(
      deriveSideQuestionTitle("explain atomic config writes"),
      "Explain atomic config writes",
    );

    sideQuestionState.setDraftText(tab.id, "Hi");
    const readyModel = sideQuestionState.buildDisplayModel(
      tab.id,
      appState.getSelectedModel("work"),
    );
    assert.equal(readyModel.canSend, true);

    const submitted = sideQuestionState.submitPrompt(tab.id, "Hi");
    assert.ok(submitted);
    assert.equal(submitted.turn.status, "pending");

    const rpcReply = await sendSideQuestionIpc({
      sessionId: null,
      prompt: submitted.turn.prompt,
      provider: "gemini",
      model: "gemini-4-hydrogen",
      reasoning: "low",
    });
    assert.equal(rpcReply.title, "General Greeting");
    sideQuestionState.completeTurn(
      tab.id,
      submitted.turn.id,
      rpcReply.response_markdown,
      rpcReply.title,
    );
    rightSidebarState.updateTabTitle(tab.id, rpcReply.title);

    const activeModel = sideQuestionState.buildDisplayModel(
      tab.id,
      appState.getSelectedModel("work"),
    );
    assert.equal(activeModel.hasPrompted, true);
    assert.equal(activeModel.secondTopbarTitle, "Side Question: General Greeting");
    assert.equal(activeModel.turns.length, 1);
    assert.equal(activeModel.turns[0].status, "completed");
    assert.equal(activeModel.draftText, "");

    const retried = sideQuestionState.retryTurn(tab.id, activeModel.turns[0].id);
    assert.ok(retried);
    assert.equal(sideQuestionState.getThread(tab.id)?.turns.length, 2);

    sideQuestionState.clearThread(tab.id);
    const clearedModel = sideQuestionState.buildDisplayModel(
      tab.id,
      appState.getSelectedModel("work"),
    );
    assert.equal(clearedModel.hasPrompted, false);
    assert.equal(clearedModel.turns.length, 0);
  } finally {
    sideQuestionState.reset();
    rightSidebarState.reset();
    resetRpcForTests(null);
    appState.resetForTests();
  }
});

test("Artifacts tabs deduplicate and resolve Walkthrough and Implementation Plan markdown", async () => {
  const client = new RpcClient(createMockTransport("desktop"));
  resetRpcForTests(client);
  rightSidebarState.reset();

  try {
    const res = await client.call<{ session: SessionBundle }>("session.get", {
      session_id: "wrk_01J9X9A1B2C3D4E5F6G7H8J9K0",
    });
    const uiItems = mapSessionBundleToUiItems(res.session);

    const walkthroughTab = rightSidebarState.openTab({
      kind: "artifacts",
      title: "Walkthrough",
      filePath: ".operon/SUMMARY.md",
    });
    assert.equal(walkthroughTab.kind, "artifacts");

    const dupWalkthrough = rightSidebarState.openTab({
      kind: "artifacts",
      title: "Walkthrough",
      filePath: ".operon/SUMMARY.md",
    });
    assert.equal(dupWalkthrough.id, walkthroughTab.id);

    const planTab = rightSidebarState.openTab({
      kind: "artifacts",
      title: "Implementation Plan",
      filePath: ".operon/PLAN.md",
    });
    assert.notEqual(planTab.id, walkthroughTab.id);

    const walkthroughDoc = resolveArtifactDocument(uiItems, {
      title: "Walkthrough",
      filePath: ".operon/SUMMARY.md",
    });
    assert.equal(walkthroughDoc.hasContent, true);
    assert.equal(walkthroughDoc.kind, "walkthrough");
    assert.ok(walkthroughDoc.markdownContent?.includes("# Walkthrough"));
    assert.equal(walkthroughDoc.headingCount, 1);

    const planDoc = resolveArtifactDocument(uiItems, {
      title: "Implementation Plan",
      filePath: ".operon/PLAN.md",
    });
    assert.equal(planDoc.hasContent, true);
    assert.equal(planDoc.kind, "plan");
    assert.ok(planDoc.markdownContent?.includes("Storage Layer Plan"));

    const missingDoc = resolveArtifactDocument(uiItems, {
      title: "Unknown Artifact",
      filePath: ".operon/NONEXISTENT.md",
    });
    assert.equal(missingDoc.hasContent, false);
    assert.equal(missingDoc.markdownContent, null);
  } finally {
    rightSidebarState.reset();
    resetRpcForTests(null);
  }
});

test("reviewState extracts edited file trees, full-file Myers diffs, search filtering, and commit modal", async () => {
  const client = new RpcClient(createMockTransport("desktop"));
  resetRpcForTests(client);
  reviewState.reset();

  try {
    const res = await client.call<{ session: SessionBundle }>("session.get", {
      session_id: "wrk_01J9X9A1B2C3D4E5F6G7H8J9K0",
    });
    const uiItems = mapSessionBundleToUiItems(res.session);

    const changes = extractReviewChangesFromMessages(uiItems);
    assert.ok(changes.length >= 2);

    const atomicChange = changes.find((c) => c.fileName === "atomic.rs");
    assert.ok(atomicChange);
    assert.equal(atomicChange.badge, "M");
    assert.equal(atomicChange.language, "rust");
    assert.ok(atomicChange.deletions >= 1);
    assert.ok(atomicChange.insertions >= 1);
    assert.ok(atomicChange.lines.some((l) => l.type === "del"));
    assert.ok(atomicChange.lines.some((l) => l.type === "add"));

    const model = reviewState.buildDisplayModel(uiItems);
    assert.equal(model.scope, "uncommitted");
    assert.equal(model.sidebarOpen, true);
    assert.ok(model.totalInsertions >= atomicChange.insertions);
    assert.ok(model.totalDeletions >= atomicChange.deletions);

    reviewState.setScope("agent_edits");
    reviewState.selectFile("crates/operon-rs/src/config/atomic.rs");
    let scoped = reviewState.buildDisplayModel(uiItems);
    assert.equal(scoped.scope, "agent_edits");
    assert.equal(scoped.selectedFile?.fileName, "atomic.rs");

    reviewState.toggleSearch();
    reviewState.setSearchQuery("atomic");
    scoped = reviewState.buildDisplayModel(uiItems);
    assert.equal(scoped.searchOpen, true);
    assert.equal(scoped.files.length, 1);

    reviewState.toggleSidebar();
    assert.equal(reviewState.isSidebarOpen(), false);

    reviewState.openCommitModal("main");
    reviewState.setCommitIncludeUnstaged(false);
    reviewState.setCommitMessage("Implement review diff explorer");
    let modalState = reviewState.buildDisplayModel(uiItems);
    assert.equal(modalState.commitModalOpen, true);
    assert.equal(modalState.commitBranch, "main");
    assert.equal(modalState.commitIncludeUnstaged, false);

    const commitRes = await commitReviewChangesIpc({
      workspaceDir: res.session.workspace_dir,
      branch: modalState.commitBranch,
      message: modalState.commitMessage,
      includeUnstaged: modalState.commitIncludeUnstaged,
      fileCount: scoped.allScopeFilesCount,
    });
    reviewState.finishCommit({ statusMessage: commitRes.summary, succeeded: commitRes.ok });
    modalState = reviewState.buildDisplayModel(uiItems);
    assert.equal(modalState.commitModalOpen, false);
    assert.ok(modalState.lastCommitStatus?.includes("Implement review diff explorer"));
  } finally {
    reviewState.reset();
    resetRpcForTests(null);
  }
});

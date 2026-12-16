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
import { parseSideQuestionPrompt } from "../src/ts/main-content/input/state.js";
import { mapSessionBundleToUiItems } from "../src/ts/main-content/messages/shared/state.js";
import { resolveArtifactDocument } from "../src/ts/right-sidebar/main-content/artifacts/state.js";
import {
  buildExplorerTree,
  collectAllDirectoryPaths,
} from "../src/ts/right-sidebar/main-content/explorer/exp-sidebar/state.js";
import {
  readFile,
  saveFile,
} from "../src/ts/right-sidebar/main-content/explorer/exp-editor/ipc.js";
import {
  editorLineEnding,
  ExplorerDraftStore,
  extractFileContentFromSession,
  type ExplorerDraft,
} from "../src/ts/right-sidebar/main-content/explorer/exp-editor/state.js";
import {
  commitReviewChangesIpc,
  listChanges,
} from "../src/ts/right-sidebar/main-content/review/ipc.js";
import {
  extractReviewChangesFromMessages,
  reviewState,
} from "../src/ts/right-sidebar/main-content/review/state.js";
import {
  cancelSideQuestionIpc,
  deleteSideChatIpc,
  getSideChatIpc,
  listSideChatsIpc,
  sendSideQuestionIpc,
  subscribeSideQuestionIpc,
} from "../src/ts/right-sidebar/main-content/side-question/ipc.js";
import {
  deriveSideQuestionTitle,
  sideQuestionState,
} from "../src/ts/right-sidebar/main-content/side-question/state.js";
import {
  closeTerminalIpc,
  resizeTerminalIpc,
  spawnTerminalSessionIpc,
  subscribeTerminalIpc,
  writeTerminalIpc,
} from "../src/ts/right-sidebar/main-content/terminal/ipc.js";
import { terminalState } from "../src/ts/right-sidebar/main-content/terminal/state.js";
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

test("terminal IPC streams input and output for independent shells and closes them", async () => {
  const client = new RpcClient(createMockTransport("desktop"));
  resetRpcForTests(client);
  terminalState.reset();

  const outputs = new Map<string, string>();
  const exits = new Map<string, number | null>();
  const unsubscribe = subscribeTerminalIpc(
    (id, bytes) => outputs.set(id, (outputs.get(id) ?? "") + new TextDecoder().decode(bytes)),
    (id, code) => exits.set(id, code),
  );

  try {
    terminalState.ensureDefaultTerminal("D:\\Operon");
    const first = terminalState.getActiveTerminal()!;
    const second = terminalState.createTerminal("/home/operon");
    const size = { cols: 80, rows: 24 };
    for (const term of [first, second]) {
      const opened = await spawnTerminalSessionIpc(term.id, term.cwd, size);
      terminalState.started(term.id, opened.shell, opened.cwd);
      assert.equal(opened.terminal_id, term.id);
    }
    await writeTerminalIpc(first.id, "echo draft");
    await writeTerminalIpc(second.id, "pwd\r");
    await writeTerminalIpc(first.id, "\u0003echo café\r");
    assert.match(outputs.get(first.id) ?? "", /\^C\r\n.*\r\ncafé\r\n/);
    assert.match(outputs.get(second.id) ?? "", /\r\n\/home\/operon\r\n/);
    assert.ok(!outputs.get(second.id)?.includes("café"));
    await resizeTerminalIpc(first.id, { cols: 120, rows: 35 });
    await writeTerminalIpc(first.id, "exit\r");
    assert.equal(exits.get(first.id), 0);
    terminalState.exited(first.id);
    terminalState.closeTerminal(first.id);
    assert.equal(terminalState.getActiveTerminalId(), second.id);
    await closeTerminalIpc(second.id);
    await assert.rejects(writeTerminalIpc(second.id, "pwd\r"), /closed/);
    terminalState.closeTerminal(second.id);
    terminalState.ensureDefaultTerminal("D:\\Operon");
    assert.equal(terminalState.getActiveTerminal(), null);
  } finally {
    unsubscribe();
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

    const threadId = sideQuestionState.getThread(tab.id)!.threadId;
    const unsubscribe = subscribeSideQuestionIpc((event) => sideQuestionState.applyDeltas([event]));
    const request = {
      sessionId: null,
      threadId,
      mode: "work",
      turnId: submitted.turn.id,
      prompt: submitted.turn.prompt,
      provider: "gemini",
      model: "gemini-4-hydrogen",
      reasoning: "low",
    } as const;
    const rpcReply = await sendSideQuestionIpc(request);
    assert.match(sideQuestionState.getThread(tab.id)?.turns[0].thinking ?? "", /Considering/);
    assert.equal(sideQuestionState.getThread(tab.id)?.turns[0].status, "streaming");
    assert.match(rpcReply.response_markdown, /Hello/);
    sideQuestionState.completeTurn(tab.id, submitted.turn.id, rpcReply.response_markdown);

    const activeModel = sideQuestionState.buildDisplayModel(
      tab.id,
      appState.getSelectedModel("work"),
    );
    assert.equal(activeModel.hasPrompted, true);
    assert.equal(activeModel.secondTopbarTitle, "Side Question: Hi");
    assert.equal(activeModel.turns.length, 1);
    assert.equal(activeModel.turns[0].status, "completed");
    assert.equal(activeModel.draftText, "");

    const retried = sideQuestionState.retryTurn(tab.id, activeModel.turns[0].id);
    assert.ok(retried);
    assert.equal(sideQuestionState.getThread(tab.id)?.turns.length, 2);
    assert.equal(sideQuestionState.submitPrompt(tab.id, "Avoid a competing turn"), null);
    const pending = sendSideQuestionIpc({ ...request, turnId: retried.turn.id });
    assert.equal((await cancelSideQuestionIpc(threadId, submitted.turn.id)).ok, false);
    assert.equal((await cancelSideQuestionIpc(threadId, retried.turn.id)).ok, true);
    assert.equal((await pending).cancelled, true);
    sideQuestionState.cancelTurn(tab.id, retried.turn.id);

    unsubscribe();
    rightSidebarState.closeTab(tab.id);
    assert.equal((await listSideChatsIpc()).chats[0].thread_id, threadId);
    sideQuestionState.reset();
    const { chat } = await getSideChatIpc(threadId);
    sideQuestionState.restore(chat);
    const reopened = rightSidebarState.openTab({
      kind: "side-chat",
      sideChatId: threadId,
      title: chat.title,
    });
    assert.equal(reopened.id, tab.id);
    assert.equal(sideQuestionState.getThread(reopened.id)?.turns.length, 2);
    assert.ok((await deleteSideChatIpc(threadId)).ok);
    assert.equal((await listSideChatsIpc()).chats.length, 0);
  } finally {
    sideQuestionState.reset();
    rightSidebarState.reset();
    resetRpcForTests(null);
    appState.resetForTests();
  }
});

test("the main composer recognizes only a leading /side-question token", () => {
  assert.equal(parseSideQuestionPrompt(" /side-question  "), "");
  assert.equal(
    parseSideQuestionPrompt("/side-question\nExplain this\nsecond line"),
    "Explain this\nsecond line",
  );
  assert.equal(parseSideQuestionPrompt("/side-questionnaires text"), null);
  assert.equal(parseSideQuestionPrompt("Use /side-question to ask something"), null);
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
      sessionId: res.session.id,
      branch: modalState.commitBranch,
      message: modalState.commitMessage,
      includeUnstaged: modalState.commitIncludeUnstaged,
    });
    reviewState.finishCommit({ statusMessage: commitRes.summary, succeeded: commitRes.ok });
    modalState = reviewState.buildDisplayModel(uiItems);
    assert.equal(modalState.commitModalOpen, false);
    assert.match(modalState.lastCommitStatus ?? "", /Committed on main/);
    const remaining = await listChanges(res.session.id, false);
    assert.ok(remaining.files.some((file) => file.status === "untracked"));
    assert.ok(remaining.files.every((file) => !file.staged));
  } finally {
    reviewState.reset();
    resetRpcForTests(null);
  }
});

test("Explorer save preserves a versioned draft and exposes the save in Git Review", async () => {
  resetRpcForTests(new RpcClient(createMockTransport("desktop")));
  try {
    const sessionId = "wrk_01J9X9A1B2C3D4E5F6G7H8J9K0";
    const target = { session_id: sessionId, path: "README.md", ranges: [] };
    const original = await readFile(target);
    assert.ok(original.revision);
    const saved = await saveFile(
      sessionId,
      original.absolute_path,
      original.revision,
      "# Edited\r\n",
    );
    await assert.rejects(saveFile(sessionId, original.absolute_path, original.revision, "stale"));
    assert.equal((await readFile(target)).text, "# Edited\r\n");
    assert.equal((await readFile(target)).revision, saved.revision);
    const changes = await listChanges(sessionId, false);
    assert.equal(changes.files.find((file) => file.path === target.path)?.status, "modified");
    assert.equal(editorLineEnding("first\r\nsecond\r\n"), "\r\n");
    assert.equal(editorLineEnding("first\nsecond\n"), "\n");
    assert.equal(editorLineEnding("first\r\nsecond\n"), null);
  } finally {
    resetRpcForTests(null);
  }
});

test("Explorer keeps newer edits when an earlier save completes", () => {
  const store = new ExplorerDraftStore();
  const key = "session-a/project/README.md";
  const draft: ExplorerDraft = {
    path: "README.md",
    revision: "first",
    lineEnding: "\r\n",
    saved: "original\n",
    text: "original\n",
    saving: false,
    status: "",
  };
  assert.equal(store.update(key, draft), false);
  draft.text = "submitted\n";
  assert.equal(store.update(key, draft), true);
  draft.saving = true;
  assert.equal(store.update(key, draft), false);
  assert.equal(store.discard(key), false);
  draft.text = "typed during the save\n";
  draft.revision = "second";
  draft.saved = "submitted\n";
  draft.saving = false;
  assert.equal(store.update(key, draft), false);
  assert.equal(store.get(key)?.text, "typed during the save\n");
  assert.equal(store.get("session-b/project/README.md"), undefined);

  // Undoing to the last persisted contents clears the indicator and draft cache.
  draft.text = draft.saved;
  assert.equal(store.update(key, draft), true);
  assert.equal(store.get(key), undefined);
  draft.text = "take another pass\n";
  assert.equal(store.update(key, draft), true);
  assert.equal(store.discard(key), true);
  assert.equal(store.get(key), undefined);
});

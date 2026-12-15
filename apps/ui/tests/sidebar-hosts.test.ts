/** Cross-surface regressions for the same shared sidebar entry points. */
import assert from "node:assert/strict";
import test from "node:test";
import { appState } from "../src/ts/shared/state.js";
import { createMockTransport } from "../src/ts/shared/mockTransport.js";
import { RpcClient, resetRpcForTests } from "../src/ts/shared/rpc.js";
import { buildRightSidebarDisplayModel, rightSidebarState } from "../src/ts/right-sidebar/state.js";
import { fetchWorkspaceTreeEntriesIpc } from "../src/ts/right-sidebar/main-content/explorer/exp-sidebar/ipc.js";
import {
  canPreviewMedia,
  listSessionMedia,
  previewSessionImage,
} from "../src/ts/right-sidebar/main-content/media/ipc.js";

test.afterEach(() => {
  appState.resetForTests();
  rightSidebarState.reset();
  resetRpcForTests(null);
});

test("VS Code filters stale tabs and prevents alternate paths into host-native features", () => {
  appState.initHostDefaults("desktop");
  rightSidebarState.openTab({ kind: "review" });
  appState.initHostDefaults("vscode");
  appState.openSummaryTarget("files");
  assert.equal(appState.getRightSidebarOpen(), false);
  const model = buildRightSidebarDisplayModel(appState.getSnapshot(), [], 500);
  assert.deepEqual(
    model.quickActions.map((a) => a.label),
    ["Side Question", "Media"],
  );
  assert.equal(model.tabs.length, 0);
  assert.equal(model.activeTab, null);
  for (const kind of ["review", "terminal", "explorer", "browser"] as const) {
    assert.throws(() => rightSidebarState.openTab({ kind }), /Unsupported sidebar/);
  }
  for (const kind of ["side-chat", "artifacts", "media"] as const) {
    assert.equal(rightSidebarState.openTab({ kind }).kind, kind);
  }
});

test("workspace alias comparison preserves POSIX case and deduplicates Windows paths", () => {
  appState.initHostDefaults("desktop");
  appState.setActiveWorkspaceDir("/project");
  const open = (filePath: string) => rightSidebarState.openTab({ kind: "explorer", filePath }).id;
  assert.notEqual(open("a.ts"), open("A.ts"));
  assert.equal(open("/project/a.ts"), open("a.ts"));
  assert.notEqual(open("/external/a.ts"), open("external/a.ts"));
  rightSidebarState.reset();
  appState.setActiveWorkspaceDir("C:\\project");
  assert.equal(open("C:\\project\\A.ts"), open("a.ts"));

  // Same relative path in a different workspace opens a separate tab.
  appState.setActiveWorkspaceDir("C:\\other-project");
  assert.notEqual(open("a.ts"), open("C:\\project\\a.ts"));
});

test("Explorer directory IPC pages large lists and stops cleanly on stale switches", async () => {
  let pageCount = 0;
  let active = true;
  resetRpcForTests({
    call: async (_method: string, params: { offset: number }) => {
      pageCount++;
      if (params.offset === 0) {
        return {
          entries: [{ path: "dir", kind: "directory" }],
          next_offset: 1,
        };
      }
      if (params.offset === 1) {
        return {
          entries: [{ path: "dir/file.ts", kind: "file" }],
          next_offset: null,
        };
      }
      throw new Error("unexpected offset");
    },
  } as unknown as RpcClient);

  const full = await fetchWorkspaceTreeEntriesIpc("wrk_1", "", () => active);
  assert.equal(pageCount, 2);
  assert.equal(full.length, 2);

  // If the caller becomes stale mid-pagination, no further pages are fetched.
  pageCount = 0;
  const stale = await fetchWorkspaceTreeEntriesIpc("wrk_1", "", () => {
    if (pageCount === 1) active = false;
    return active;
  });
  assert.equal(pageCount, 1);
  assert.equal(stale.length, 1);
});

test("Media loads session-owned images on demand and rejects mismatched sessions", async () => {
  resetRpcForTests(new RpcClient(createMockTransport("vscode")));
  const sessionId = "wrk_01J9X9A1B2C3D4E5F6G7H8J9K0";
  const [media] = await listSessionMedia(sessionId);
  assert.equal(media.filename, "architecture-wireframe.png");
  assert.equal(canPreviewMedia(media.mime_type), true);
  assert.equal(canPreviewMedia("image/svg+xml"), false);
  assert.equal(canPreviewMedia("application/pdf"), false);
  assert.match(await previewSessionImage(sessionId, media.media_id), /^data:image\/png;base64,/);
  await assert.rejects(previewSessionImage("wrk_missing", media.media_id));
  await assert.rejects(previewSessionImage(sessionId, "med_unknown"));
});

/** Cross-surface regressions for the same shared sidebar entry points. */
import assert from "node:assert/strict";
import test from "node:test";
import { appState } from "../src/ts/shared/state.js";
import { createMockTransport } from "../src/ts/shared/mockTransport.js";
import { RpcClient, resetRpcForTests } from "../src/ts/shared/rpc.js";
import { buildRightSidebarDisplayModel, rightSidebarState } from "../src/ts/right-sidebar/state.js";
import { fetchWorkspaceTreeEntriesIpc } from "../src/ts/right-sidebar/main-content/explorer/exp-sidebar/ipc.js";
import {
  sessionAttachment,
  deleteSessionAttachment,
} from "../src/ts/right-sidebar/main-content/media/ipc.js";
import { canPreviewAttachment } from "../src/ts/shared/attachmentPreview.js";
import { openHostLink } from "../src/ts/shared/links.js";
import type { SessionBundle, SessionEventNotification } from "../src/ts/shared/types.js";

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
    ["Browser", "Side Question"],
  );
  assert.equal(model.tabs.length, 0);
  assert.equal(model.activeTab, null);
  for (const kind of ["review", "terminal", "explorer", "browser"] as const) {
    assert.throws(() => rightSidebarState.openTab({ kind }), /Unsupported sidebar/);
  }
  for (const kind of ["side-chat", "artifacts"] as const) {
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

test("VS Code app links call the native browser and reject unsafe addresses", async () => {
  appState.initHostDefaults("vscode");
  const calls: unknown[][] = [];
  resetRpcForTests({
    call: async (...args: unknown[]) => {
      calls.push(args);
      return { ok: true };
    },
  } as unknown as RpcClient);
  await openHostLink("https://example.com/report#findings");
  assert.deepEqual(calls, [["shell.open_browser", { url: "https://example.com/report#findings" }]]);
  await assert.rejects(openHostLink("javascript:alert(1)"), /HTTP or HTTPS/);
  await assert.rejects(openHostLink("https://user:password@example.com/"), /without credentials/);
  assert.equal(calls.length, 1);
});

test("Editing retains selected uploads, accepts new media, and deletion sticks after reload", async () => {
  const client = new RpcClient(createMockTransport("vscode"));
  resetRpcForTests(client);
  const sessionId = "wrk_01J9X9A1B2C3D4E5F6G7H8J9K0";
  const fetchBundle = async () =>
    (await client.call<{ session: SessionBundle }>("session.get", { session_id: sessionId }))
      .session;
  const initial = await fetchBundle();
  const prompt = initial.messages.find((message) =>
    message.content.some((block) => block.type === "media_ref"),
  );
  const media = prompt?.content.find((block) => block.type === "media_ref");
  assert.ok(prompt && media);
  assert.equal(media.filename, "architecture-wireframe.png");
  const preview = (owner: string) =>
    sessionAttachment(owner, media.media_id, media.filename, media.mime_type).load!();
  assert.match(await preview(sessionId), /^data:image\/png;base64,/);
  await assert.rejects(preview("wrk_missing"));
  assert.equal(canPreviewAttachment("image/svg+xml"), false);

  const done = new Promise<void>((resolve) => {
    const unsubscribe = client.onNotification<SessionEventNotification>(
      "session.event",
      (event) => {
        if (event.session_id !== sessionId || event.event.type !== "Done") return;
        unsubscribe();
        resolve();
      },
    );
  });
  await assert.rejects(
    client.call("session.send", {
      session_id: sessionId,
      text: "Invalid edit",
      edit: { message_id: prompt.id, retained_media_ids: ["med_other"] },
    }),
    /Unknown retained attachment/,
  );
  assert.deepEqual((await fetchBundle()).messages, initial.messages);
  await client.call("session.send", {
    session_id: sessionId,
    edit: { message_id: prompt.id, retained_media_ids: [media.media_id] },
    attachments: [
      { filename: "notes.txt", mime_type: "text/plain", size_bytes: 4, data_base64: "bm90ZQ==" },
    ],
  });
  await assert.rejects(deleteSessionAttachment(sessionId, media.media_id), /active turn/);
  await done;

  const edited = await fetchBundle();
  assert.ok(!edited.messages.some((message) => message.id === prompt.id));
  const replacement = edited.messages.filter((message) => message.role === "user").at(-1);
  assert.deepEqual(
    replacement?.content
      .filter((block) => block.type === "media_ref")
      .map((block) => block.filename),
    ["architecture-wireframe.png", "notes.txt"],
  );
  assert.match(await preview(sessionId), /^data:image\/png;base64,/);
  await deleteSessionAttachment(sessionId, media.media_id);
  await deleteSessionAttachment(sessionId, media.media_id);
  await assert.rejects(preview(sessionId));
  const afterDelete = await fetchBundle();
  assert.ok(
    afterDelete.messages.some((message) =>
      message.content.some((block) => block.type === "media_ref" && block.filename === "notes.txt"),
    ),
  );
});

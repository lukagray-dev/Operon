/** Exercise the same activity model for streamed results and reopened sessions. */
import test from "node:test";
import assert from "node:assert/strict";
import {
  fileActivities,
  localPath,
} from "../src/ts/main-content/messages/asistant/work-group/file-activity.js";
import {
  messagesState,
  mapSessionBundleToUiItems,
} from "../src/ts/main-content/messages/shared/state.js";
import { getWorkGroupSummaryText } from "../src/ts/main-content/messages/asistant/work-group/work-group.js";
import {
  verifiedLines,
  sliceDigest,
} from "../src/ts/right-sidebar/main-content/explorer/exp-editor/state.js";
import { renderableDiff, reviewState } from "../src/ts/right-sidebar/main-content/review/state.js";
import { createMockTransport } from "../src/ts/shared/mockTransport.js";
import { RpcClient, resetRpcForTests } from "../src/ts/shared/rpc.js";
import { appState } from "../src/ts/shared/state.js";
import type { SessionBundle, FileOutcome } from "../src/ts/shared/types.js";
import type { UiConversationItem } from "../src/ts/main-content/messages/shared/types.js";

const session_id = "wrk_01J9X9A1B2C3D4E5F6G7H8J9K0";
function activity(items: UiConversationItem[]) {
  const turn = items.find((item) => item.kind === "assistant");
  const group = turn?.blocks.find((block) => block.kind === "work_group");
  assert.ok(group);
  const tool = group.data.items.find((item) => item.kind === "tool");
  assert.ok(tool);
  assert.equal(getWorkGroupSummaryText(group.data.items), "1 tool call");
  return fileActivities(tool);
}

test("a failed sibling and repeated ranges survive live and historical projection", async () => {
  const client = new RpcClient(createMockTransport("desktop"));
  const { session } = await client.call<{ session: SessionBundle }>("session.get", { session_id });
  const input = { paths: ["dir/a.rs#1-1", "b.rs", "dir/a.rs#3-EOF"] };
  const name = "read_files",
    call_id = "batch";
  const content =
    "=== dir/a.rs | Line 1 to 1 ===\nfirst\n=== b.rs | ERROR: denied ===\n=== dir/a.rs | Line 3 to End Of File ===\nthird";
  const file_outcomes: FileOutcome[] = [
    {
      path: "dir/a.rs",
      operation: "read",
      status: "ok",
      range: { start: 1, end: 1, sha256: await sliceDigest("first") },
    },
    { path: "b.rs", operation: "read", status: "failed", diagnostic: "denied" },
    {
      path: "dir/a.rs",
      operation: "read",
      status: "ok",
      range: { start: 3, end: 3, sha256: await sliceDigest("third") },
    },
  ];
  messagesState.resetForTests();
  messagesState.applySessionEvent(session_id, { type: "ToolCallStart", call_id, name });
  messagesState.applySessionEvent(session_id, {
    type: "ToolCallArgsReady",
    call_id,
    name,
    args_json: JSON.stringify(input),
  });
  assert.deepEqual(
    activity(messagesState.getItems()).map((f) => f.path),
    ["dir/a.rs", "b.rs"],
  );
  messagesState.applySessionEvent(session_id, {
    type: "ToolCallResult",
    call_id,
    name,
    content,
    file_outcomes,
    is_error: true,
  });
  const rows = activity(messagesState.getItems());
  assert.deepEqual(
    rows.map((f) => f.item.tool_status),
    ["completed", "failed"],
  );
  assert.doesNotMatch(rows[0].item.tool_result, /denied/);
  assert.equal(rows[0].ranges.length, 2);
  const verified = await verifiedLines("first\r\nsecond\r\nchanged\r\n", rows[0].ranges);
  assert.deepEqual([...verified.highlight], [1]);
  assert.equal(verified.changed, true);
  session.messages = [
    {
      ...session.messages[0],
      role: "assistant",
      kind: "message",
      content: [{ type: "tool_use", id: call_id, name, input }],
    },
    {
      ...session.messages[1],
      role: "tool",
      kind: "tool_result",
      content: [
        { type: "tool_result", tool_use_id: call_id, name, content, is_error: true, file_outcomes },
      ],
    },
  ];
  assert.deepEqual(activity(mapSessionBundleToUiItems(session)), rows);
  messagesState.resetForTests();
});

test("legacy batches keep individual result reports and partial successes", () => {
  const files = fileActivities({
    kind: "tool",
    tool_name: "edit_file",
    tool_status: "failed",
    is_expanded: false,
    call_id: "edit",
    tool_title: "",
    tool_args: JSON.stringify({ operations: [{ path: "a" }, { path: "b" }] }),
    tool_result:
      "=== Partially applied ===\n[FAILED] a (patched: 1 of 2 hunks applied; 1 failed)\n  - [OK] Hunk 1\n[FAILED] b: missing",
  });
  assert.equal(files[0].item.tool_status, "completed");
  assert.equal(files[1].item.tool_status, "failed");
  assert.doesNotMatch(files[0].item.tool_result, /missing/);
  assert.equal(localPath("\\\\?\\D:\\Project\\Code.rs", "d:\\project"), "Code.rs");
  assert.equal(localPath("/home/project-2/a", "/home/project"), "/home/project-2/a");
});

test("review keeps external edits out of the two recorded changes", () => {
  const comparison = renderableDiff({
    sections: [
      { title: "First", before: "A", after: "B" },
      { title: "Second", before: "C", after: "D" },
    ],
  });
  assert.deepEqual(
    [...comparison.headings],
    [
      [0, "First"],
      [2, "Second"],
    ],
  );
  assert.deepEqual(
    comparison.lines.map((line) => line.content),
    ["A", "B", "C", "D"],
  );
  assert.deepEqual(
    comparison.lines.map((line) => line.newLineNum),
    [null, 1, null, 1],
  );
});

test("switching Review scope ignores a late file response", async () => {
  const requests: { method: string; resolve: (value: unknown) => void }[] = [];
  resetRpcForTests({
    call: (method: string) => new Promise((resolve) => requests.push({ method, resolve })),
  } as unknown as RpcClient);
  appState.setActiveSessionId(session_id);
  const settle = () => new Promise((resolve) => setImmediate(resolve));
  try {
    reviewState.openAgentFile("a");
    requests[0].resolve({ files: [{ path: "a" }] });
    await settle();
    assert.equal(requests[1].method, "viewer.agent_diff");
    reviewState.setScope("uncommitted");
    requests[2].resolve({ files: [{ path: "b", status: "added" }] });
    await settle();
    requests[3].resolve({ sections: [{ title: "Staged", before: "", after: "new" }] });
    requests[1].resolve({ sections: [{ title: "Agent", before: "old", after: "stale" }] });
    await settle();
    assert.equal(reviewState.buildDisplayModel([]).selectedFile?.lines[0].content, "new");
  } finally {
    reviewState.reset();
    resetRpcForTests();
    appState.setActiveSessionId(null);
  }
});

/** Exercise the same viewer entry point as the extension bridge. VS Code
 * itself is not present in Node tests, so stub only the used host methods.
 */
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { resolve } from "node:path";
import test from "node:test";
import type * as vscode from "vscode";
import { FileViewer, verifiedRanges } from "../src/fileViewer";

function range(start: number, end: number, text: string) {
  return { start, end, sha256: createHash("sha256").update(text).digest("hex") };
}

test("read coordinates are inclusive and tolerate CRLF but reject edited or out-of-file slices", () => {
  const valid = range(2, 3, "one\n二");
  assert.deepEqual(
    verifiedRanges("skip\r\none\r\n二\r\n", [
      range(0, 1, "skip"),
      valid,
      range(2, 2, "old"),
      range(4, 4, ""),
      range(3, 2, ""),
    ]),
    [valid],
  );
});

function harness(result: unknown) {
  const calls: string[] = [];
  const notices: string[] = [];
  const commands: unknown[][] = [];
  let provider!: vscode.TextDocumentContentProvider;
  let close!: (doc: vscode.TextDocument) => void;
  let change!: (event: vscode.TextDocumentChangeEvent) => void;
  let highlights: unknown[] = [];
  let opened: string | undefined;
  const disposable = { dispose() {} };
  const document = { getText: () => "one\nunsaved\nthree", lineAt: () => ({ text: "three" }) };
  const editor = {
    document,
    setDecorations: (_: unknown, values: unknown[]) => (highlights = values),
    revealRange: () => {},
    selection: { active: {} },
  };
  const api = {
    ThemeColor: class {},
    Range: class {
      constructor(
        public start: number,
        public column: number,
        public end: number,
        public last: number,
      ) {}
    },
    Selection: class {},
    TextEditorRevealType: {},
    Uri: {
      from: ({ path }: { path: string }) => ({ toString: () => path }),
      file: (path: string) => path,
    },
    workspace: {
      openTextDocument: (path: string) => {
        opened = path;
        return document;
      },
      registerTextDocumentContentProvider: (_: unknown, value: typeof provider) => {
        provider = value;
        return disposable;
      },
      onDidCloseTextDocument: (callback: typeof close) => {
        close = callback;
        return disposable;
      },
      onDidChangeTextDocument: (callback: typeof change) => {
        change = callback;
        return disposable;
      },
    },
    window: {
      createTextEditorDecorationType: () => disposable,
      showTextDocument: () => editor,
      showInformationMessage: (message: string) => notices.push(message),
      showQuickPick: (items: unknown[]) => items[1],
      visibleTextEditors: [editor],
    },
    commands: { executeCommand: (...args: unknown[]) => commands.push(args) },
  };
  const viewer = new FileViewer(api as unknown as typeof vscode, {
    async sendRaw(raw: string) {
      calls.push(JSON.parse(raw).method);
      return JSON.stringify(result);
    },
  });
  return {
    viewer,
    commands,
    calls,
    notices,
    text: (uri: unknown) =>
      provider.provideTextDocumentContent(uri as vscode.Uri, {} as vscode.CancellationToken),
    close: (uri: unknown) => close({ uri } as vscode.TextDocument),
    change: () =>
      change({ document, contentChanges: [{}] } as unknown as vscode.TextDocumentChangeEvent),
    highlights: () => highlights,
    opened: () => opened,
  };
}

const target = { session_id: "wrk_test", call_id: "read", path: "example.ts" };

test("native editor opens the resolved path and verifies its dirty buffer", async (t) => {
  const disk = resolve("example.ts");
  const host = harness({ result: { absolute_path: disk, text: "one\ntwo\nthree" } });
  t.after(() => host.viewer.dispose());
  await host.viewer.open("shell.open_file", {
    ...target,
    ranges: [range(1, 1, "one"), range(2, 2, "two"), range(3, 3, "three")],
  });
  assert.deepEqual(host.calls, ["viewer.read_file"]);
  assert.equal(host.opened(), disk);
  assert.equal(host.highlights().length, 2);
  assert.equal(host.notices.length, 1);
  host.change();
  assert.equal(host.highlights().length, 0);
});

test("a refused path never reaches the editor", async (t) => {
  const host = harness({ error: { message: "Outside workspace" } });
  t.after(() => host.viewer.dispose());
  await assert.rejects(host.viewer.open("shell.open_file", target), /Outside workspace/);
  assert.equal(host.opened(), undefined);
});

test("native diff receives only the selected consecutive edit group and releases snapshots on close", async (t) => {
  const host = harness({
    result: {
      sections: [
        { title: "first", before: "", after: "first edit" },
        { title: "second", before: "external edit", after: "second edit" },
      ],
    },
  });
  t.after(() => host.viewer.dispose());
  await host.viewer.open("shell.open_diff", target);
  assert.deepEqual(host.calls, ["viewer.agent_diff"]);
  const [method, left, right] = host.commands[0];
  assert.equal(method, "vscode.diff");
  assert.equal(host.text(left), "external edit");
  assert.equal(host.text(right), "second edit");
  host.close(left);
  assert.throws(() => host.text(left), /Reopen/);
});

test("missing local revisions surface an error and never invent a diff", async (t) => {
  const host = harness({ result: { sections: [], notice: "Unavailable here" } });
  t.after(() => host.viewer.dispose());
  await assert.rejects(host.viewer.open("shell.open_diff", target), /Unavailable here/);
  assert.equal(host.commands.length, 0);
});

/** Native VS Code file navigation. The daemon owns path and session checks.
 * Only verified file paths and captured changes may reach the editor.
 */
import { createHash, randomUUID } from "node:crypto";
import { basename, isAbsolute } from "node:path";
import type * as vscode from "vscode";
import type { DaemonClient } from "./daemonClient";

type ReadRange = { start: number; end: number; sha256: string };
type DiffSection = { title: string; before: string; after: string };
const snapshotScheme = "operon-agent-edit";

/** Match Rust's one-based, inclusive slice joined with LF. The document can
 * have unsaved changes, so use its text even when the disk read succeeded.
 */
export function verifiedRanges(text: string, requested: ReadRange[]): ReadRange[] {
  const lines = text.split(/\r?\n/);
  if (text.endsWith("\n") || !text) lines.pop();
  return requested.filter((range) => {
    if (
      !range ||
      !Number.isSafeInteger(range.start) ||
      !Number.isSafeInteger(range.end) ||
      range.start < 1 ||
      range.end < range.start ||
      range.end > lines.length
    )
      return false;
    const slice = lines.slice(range.start - 1, range.end).join("\n");
    return createHash("sha256").update(slice).digest("hex") === range.sha256;
  });
}

export class FileViewer implements vscode.Disposable {
  private readonly snapshots = new Map<string, string>();
  private readonly subscriptions: vscode.Disposable[];
  private readonly highlight: vscode.TextEditorDecorationType;
  private requestSequence = 0;

  constructor(
    private readonly api: typeof vscode,
    private readonly daemon: Pick<DaemonClient, "sendRaw">,
  ) {
    this.highlight = api.window.createTextEditorDecorationType({
      isWholeLine: true,
      backgroundColor: new api.ThemeColor("editor.rangeHighlightBackground"),
    });
    this.subscriptions = [
      this.highlight,
      // Each snapshot URI identifies an immutable revision. VS Code infers
      // syntax highlighting from its filename and treats the text as read-only.
      api.workspace.registerTextDocumentContentProvider(snapshotScheme, {
        provideTextDocumentContent: (uri) => {
          const text = this.snapshots.get(uri.toString());
          if (text === undefined) throw new Error("Reopen this diff from Operon.");
          return text;
        },
      }),
      api.workspace.onDidCloseTextDocument((document) => {
        this.snapshots.delete(document.uri.toString());
      }),
      api.workspace.onDidChangeTextDocument(({ document, contentChanges }) => {
        if (!contentChanges.length) return;
        for (const editor of api.window.visibleTextEditors) {
          if (editor.document === document) editor.setDecorations(this.highlight, []);
        }
      }),
    ];
  }

  private async request<T>(method: string, params: Record<string, unknown>): Promise<T> {
    const response = await this.daemon.sendRaw(
      JSON.stringify({
        jsonrpc: "2.0",
        id: "viewer-" + randomUUID(),
        method,
        params,
      }),
    );
    const reply = JSON.parse(response);
    if (reply.error) throw new Error(reply.error.message);
    return reply.result;
  }

  async open(
    method: "shell.open_file" | "shell.open_diff",
    params: Record<string, unknown>,
  ): Promise<void> {
    const { session_id, path, call_id, ranges } = params;
    if (typeof session_id !== "string" || !session_id || typeof path !== "string" || !path) {
      throw new Error("Open a session and select a file.");
    }
    const request = ++this.requestSequence;
    const target = { session_id, path, call_id };
    const api = this.api;
    if (method === "shell.open_diff") {
      const diff = await this.request<{ sections: DiffSection[]; notice?: string }>(
        "viewer.agent_diff",
        target,
      );
      if (request !== this.requestSequence) return;
      if (!diff.sections.length)
        throw new Error(diff.notice || "No verified agent changes are available.");
      if (diff.notice) void api.window.showInformationMessage(diff.notice);
      const selected =
        diff.sections.length === 1
          ? diff.sections[0]
          : (
              await api.window.showQuickPick(
                diff.sections.map((section, index) => ({
                  label: index + 1 + ". " + section.title,
                  section,
                })),
                { placeHolder: "Choose a group of consecutive agent edits" },
              )
            )?.section;
      if (!selected || request !== this.requestSequence) return;
      await this.openDiff(basename(path), selected);
      return;
    }

    const file = await this.request<{ absolute_path: string }>("viewer.read_file", target);
    if (!isAbsolute(file.absolute_path)) throw new Error("Invalid resolved file path.");
    if (request !== this.requestSequence) return;
    const document = await api.workspace.openTextDocument(api.Uri.file(file.absolute_path));
    if (request !== this.requestSequence) return;
    const editor = await api.window.showTextDocument(document, { preview: false });
    if (request !== this.requestSequence) return;
    const text = document.getText();
    const requested = Array.isArray(ranges)
      ? ranges.filter((range) => text.length || range?.end !== 0)
      : [];
    const matches = verifiedRanges(text, requested).map(
      ({ start, end }) =>
        new api.Range(start - 1, 0, end - 1, document.lineAt(end - 1).text.length),
    );
    editor.setDecorations(this.highlight, matches);
    if (matches.length) {
      editor.selection = new api.Selection(matches[0].start, matches[0].end);
      editor.revealRange(matches[0], api.TextEditorRevealType.InCenterIfOutsideViewport);
    } else if (requested.length) {
      // A previous click may have left a selection in this reused editor.
      editor.selection = new api.Selection(editor.selection.active, editor.selection.active);
    }
    if (matches.length !== requested.length) {
      void api.window.showInformationMessage(
        "Some lines changed. View the original excerpt in Operon.",
      );
    }
  }

  private async openDiff(name: string, section: DiffSection): Promise<void> {
    const revision = randomUUID();
    const createUri = (side: "before" | "after") => {
      const uri = this.api.Uri.from({
        scheme: snapshotScheme,
        path: "/" + revision + "/" + side + "/" + name,
      });
      this.snapshots.set(uri.toString(), section[side]);
      return uri;
    };
    const left = createUri("before");
    const right = createUri("after");
    try {
      await this.api.commands.executeCommand(
        "vscode.diff",
        left,
        right,
        name + " · " + section.title,
      );
    } catch (error) {
      this.snapshots.delete(left.toString());
      this.snapshots.delete(right.toString());
      throw error;
    }
  }

  dispose(): void {
    this.requestSequence++;
    for (const subscription of this.subscriptions) subscription.dispose();
    this.snapshots.clear();
  }
}

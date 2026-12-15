/**
 * Type definitions for the Explorer Editor pane
 * (`apps/ui/src/ts/right-sidebar/main-content/explorer/exp-editor/types.ts`).
 */

/** Resolved preview payload displayed inside the VS Code-style code editor pane. */
export interface ExplorerEditorPreview {
  content: string;
  language: string;
  source: "session" | "workspace";
}

/**
 * Type definitions for the Right Sidebar Artifacts Viewer
 * (`apps/ui/src/ts/right-sidebar/main-content/artifacts/types.ts`).
 */

/** Artifact document kind matching `SummaryArtifactItem`. */
export type ArtifactDocumentKind = "walkthrough" | "plan" | "document";

/** Resolved artifact content and document metadata rendered by `artifacts.ts`. */
export interface ArtifactDocumentModel {
  title: string;
  filePath: string;
  kind: ArtifactDocumentKind;
  markdownContent: string | null;
  lineCount: number;
  wordCount: number;
  headingCount: number;
  hasContent: boolean;
}

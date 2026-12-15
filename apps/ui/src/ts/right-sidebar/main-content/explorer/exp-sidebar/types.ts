/**
 * Type definitions for the Explorer Left Sidebar tree
 * (`apps/ui/src/ts/right-sidebar/main-content/explorer/exp-sidebar/types.ts`).
 */

/** Raw entry returned by `workspace.list_entries`. */
export interface WorkspaceEntryDto {
  path: string;
  kind: "file" | "directory" | string;
}

/** Hierarchical node rendered inside the Explorer left sidebar tree. */
export interface ExplorerTreeNode {
  name: string;
  path: string;
  kind: "directory" | "file";
  children: ExplorerTreeNode[];
}

/** Cached workspace tree state for the active `workspace_dir`. */
export interface ExplorerWorkspaceCache {
  workspaceDir: string | null;
  loading: boolean;
  error: string | null;
  nodes: ExplorerTreeNode[];
}

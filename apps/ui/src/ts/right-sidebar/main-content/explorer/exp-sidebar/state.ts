/**
 * Pure hierarchical Explorer tree builder
 * (`apps/ui/src/ts/right-sidebar/main-content/explorer/exp-sidebar/state.ts`).
 *
 * Kept 100% DOM-free so tree sorting and directory collection can be unit-tested in Node.
 */

import type { ExplorerTreeNode, WorkspaceEntryDto } from "./types.js";

function sortNodesInPlace(nodes: ExplorerTreeNode[]): void {
  nodes.sort((a, b) => {
    if (a.kind !== b.kind) {
      return a.kind === "directory" ? -1 : 1;
    }
    return a.name.localeCompare(b.name, undefined, { sensitivity: "base" });
  });
  for (const node of nodes) {
    if (node.children.length > 0) {
      sortNodesInPlace(node.children);
    }
  }
}

/**
 * Converts flat `workspace.list_entries` paths into a sorted VS Code-style
 * directory-first hierarchical tree (`ExplorerTreeNode[]`).
 */
export function buildExplorerTree(entries: readonly WorkspaceEntryDto[]): ExplorerTreeNode[] {
  const roots: ExplorerTreeNode[] = [];
  const dirIndex = new Map<string, ExplorerTreeNode>();
  const fileIndex = new Set<string>();

  const ensureDirectory = (dirPath: string): ExplorerTreeNode => {
    const clean = dirPath
      .trim()
      .replace(/\\/g, "/")
      .replace(/^\/+|\/+$/g, "");
    const existing = dirIndex.get(clean);
    if (existing) {
      return existing;
    }

    const parts = clean.split("/").filter(Boolean);
    let currentPath = "";
    let parentChildren = roots;
    let currentNode: ExplorerTreeNode | null = null;

    for (const part of parts) {
      currentPath = currentPath ? `${currentPath}/${part}` : part;
      let node = dirIndex.get(currentPath);
      if (!node) {
        node = {
          name: part,
          path: currentPath,
          kind: "directory",
          children: [],
        };
        dirIndex.set(currentPath, node);
        parentChildren.push(node);
      }
      parentChildren = node.children;
      currentNode = node;
    }

    return currentNode!;
  };

  for (const entry of entries) {
    const cleanPath = entry.path
      .trim()
      .replace(/\\/g, "/")
      .replace(/^\/+|\/+$/g, "");
    if (!cleanPath) {
      continue;
    }

    if (entry.kind === "directory") {
      ensureDirectory(cleanPath);
      continue;
    }

    if (fileIndex.has(cleanPath)) {
      continue;
    }
    fileIndex.add(cleanPath);

    const lastSlash = cleanPath.lastIndexOf("/");
    const fileName = lastSlash >= 0 ? cleanPath.slice(lastSlash + 1) : cleanPath;
    const parentDir = lastSlash >= 0 ? cleanPath.slice(0, lastSlash) : "";
    const parentChildren = parentDir ? ensureDirectory(parentDir).children : roots;

    parentChildren.push({
      name: fileName,
      path: cleanPath,
      kind: "file",
      children: [],
    });
  }

  sortNodesInPlace(roots);
  return roots;
}

/** Returns all directory paths in the tree (used for `Collapse All`). */
export function collectAllDirectoryPaths(nodes: readonly ExplorerTreeNode[]): string[] {
  const dirs: string[] = [];
  const walk = (list: readonly ExplorerTreeNode[]) => {
    for (const node of list) {
      if (node.kind === "directory") {
        dirs.push(node.path);
        walk(node.children);
      }
    }
  };
  walk(nodes);
  return dirs;
}

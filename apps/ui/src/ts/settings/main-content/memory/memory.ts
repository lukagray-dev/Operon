/**
 * Memory Settings Panel (`apps/ui/src/ts/settings/main-content/memory/memory.ts`).
 *
 * Manages role-isolated Markdown files under `~/.operon/memory/{owner|guest}/`:
 * - `SOUL.md` & `MEMORY.md` (protected core files; editable, cannot be deleted)
 * - `<topic>.md` files (creatable, searchable, editable, and deletable from item cards)
 * - Icon-only `Preview` (eye) and `Raw` (code) view switcher at top of preview area
 *   with the `Save` button docked at the bottom.
 */

import { renderMarkdownIntoElement } from "../../../main-content/messages/markdown/markdown.js";
import { showConfirmDialog, showPromptDialog } from "../../../shared/dialog.js";
import type { HostKind, SessionRole, SettingsBundle } from "../../../shared/types.js";
import {
  createSegmentedControl,
  createSettingsCard,
  createSettingsHeaderBanner,
  createSettingsRow,
} from "../../dom.js";
import {
  deleteMemoryFileIpc,
  listMemoryFilesIpc,
  readMemoryFileIpc,
  writeMemoryFileIpc,
} from "./ipc.js";
import {
  formatMemoryFileSize,
  normalizeMemoryTopicFilename,
  type MemoryPanelState,
} from "./types.js";

const memState: MemoryPanelState = {
  role: "owner",
  files: [],
  selectedFilename: null,
  loadedContent: "",
  draftContent: "",
  viewMode: "preview",
  searchQuery: "",
  loading: false,
  saving: false,
  statusMessage: "",
};

let activeContainer: HTMLElement | null = null;

/** Reloads the file list (and active file content) for the current role. */
export async function refreshMemoryPanelData(container?: HTMLElement): Promise<void> {
  const target = container ?? activeContainer;
  if (!target) return;

  memState.loading = true;
  renderMemoryView(target);

  try {
    const listRes = await listMemoryFilesIpc(memState.role);
    memState.files = listRes.files;

    const stillExists =
      memState.selectedFilename !== null &&
      memState.files.some((f) => f.filename === memState.selectedFilename);
    const targetFile = stillExists
      ? memState.selectedFilename
      : (memState.files[0]?.filename ?? null);

    if (targetFile) {
      const fileData = await readMemoryFileIpc(memState.role, targetFile);
      memState.selectedFilename = fileData.filename;
      memState.loadedContent = fileData.content;
      memState.draftContent = fileData.content;
    } else {
      memState.selectedFilename = null;
      memState.loadedContent = "";
      memState.draftContent = "";
    }
  } catch (err) {
    memState.statusMessage = `Failed to load memory files: ${err instanceof Error ? err.message : String(err)}`;
  } finally {
    memState.loading = false;
    renderMemoryView(target);
  }
}

async function selectMemoryFile(container: HTMLElement, filename: string): Promise<void> {
  try {
    const fileData = await readMemoryFileIpc(memState.role, filename);
    memState.selectedFilename = fileData.filename;
    memState.loadedContent = fileData.content;
    memState.draftContent = fileData.content;
    memState.statusMessage = "";
  } catch (err) {
    memState.statusMessage = `Failed to read ${filename}: ${err instanceof Error ? err.message : String(err)}`;
  }
  renderMemoryView(container);
}

/** Entrypoint called by the Settings coordinator when the Memory tab renders. */
export function renderMemoryPanel(
  container: HTMLElement,
  _bundle: SettingsBundle,
  _host: HostKind,
): void {
  activeContainer = container;
  if (memState.files.length === 0 && !memState.loading) {
    void refreshMemoryPanelData(container);
  } else {
    renderMemoryView(container);
  }
}

function renderMemoryView(container: HTMLElement): void {
  container.replaceChildren();

  container.appendChild(
    createSettingsHeaderBanner({
      iconClass: "icon-settings-memory",
      title: "Persistent Memory",
      description:
        "Inspect and edit role-isolated Markdown files in ~/.operon/memory/{owner|guest}/.",
    }),
  );

  // Role Switcher Card
  const { card: roleCard } = createSettingsCard();
  roleCard.appendChild(
    createSettingsRow({
      title: "Memory Sandbox Role",
      description: "Owner memory is isolated from external Guest channel memory",
      control: createSegmentedControl<SessionRole>({
        ariaLabel: "Memory sandbox role",
        selectedValue: memState.role,
        options: [
          { value: "owner", label: "Owner Memory" },
          { value: "guest", label: "Guest Memory" },
        ],
        onSelect: (nextRole) => {
          memState.role = nextRole;
          memState.selectedFilename = null;
          memState.statusMessage = "";
          void refreshMemoryPanelData(container);
        },
      }),
    }),
  );
  container.appendChild(roleCard);

  // Toolbar (Search, + New Topic File, Refresh)
  const toolbar = document.createElement("div");
  toolbar.className = "mem-toolbar";

  const searchWrap = document.createElement("div");
  searchWrap.className = "mem-search-wrap";
  const searchIcon = document.createElement("span");
  searchIcon.className = "ui-icon icon-settings-search mem-search-icon";
  searchIcon.setAttribute("aria-hidden", "true");

  const searchInput = document.createElement("input");
  searchInput.type = "text";
  searchInput.className = "mem-search-input";
  searchInput.placeholder = "Filter memory files...";
  searchInput.value = memState.searchQuery;
  searchInput.autocomplete = "off";
  searchInput.spellcheck = false;

  searchWrap.appendChild(searchIcon);
  searchWrap.appendChild(searchInput);

  const newFileBtn = document.createElement("button");
  newFileBtn.type = "button";
  newFileBtn.className = "settings-btn-primary";
  const plusIcon = document.createElement("span");
  plusIcon.className = "ui-icon icon-settings-plus";
  plusIcon.setAttribute("aria-hidden", "true");
  const newText = document.createElement("span");
  newText.textContent = "New Topic";
  newFileBtn.appendChild(plusIcon);
  newFileBtn.appendChild(newText);

  newFileBtn.addEventListener("click", () => {
    void showPromptDialog({
      title: "New Memory Topic File",
      message: `Enter a Markdown filename inside memory/${memState.role}/ (e.g., coding-style.md):`,
      placeholder: "topic-notes.md",
      confirmText: "Create",
      icon: "info",
    }).then(async (raw) => {
      if (!raw) return;
      const normalized = normalizeMemoryTopicFilename(raw);
      if (!normalized) {
        memState.statusMessage = "Invalid filename. Avoid '/', '\\', and '..'.";
        renderMemoryView(container);
        return;
      }
      const initialContent = `# ${normalized.replace(/\.md$/i, "")}\n\n`;
      await writeMemoryFileIpc(memState.role, normalized, initialContent);
      memState.selectedFilename = normalized;
      memState.viewMode = "raw";
      memState.statusMessage = `Created ${normalized}.`;
      await refreshMemoryPanelData(container);
    });
  });

  const refreshBtn = document.createElement("button");
  refreshBtn.type = "button";
  refreshBtn.className = "settings-btn-secondary";
  refreshBtn.title = "Reload memory files";
  refreshBtn.setAttribute("aria-label", "Reload memory files");
  refreshBtn.disabled = memState.loading;
  const refIcon = document.createElement("span");
  refIcon.className = "ui-icon icon-settings-refresh";
  refIcon.setAttribute("aria-hidden", "true");
  refreshBtn.appendChild(refIcon);
  refreshBtn.addEventListener("click", () => {
    void refreshMemoryPanelData(container);
  });

  toolbar.appendChild(searchWrap);
  toolbar.appendChild(newFileBtn);
  toolbar.appendChild(refreshBtn);
  container.appendChild(toolbar);

  // Split File List + Markdown Preview/Raw Editor
  const workspace = document.createElement("div");
  workspace.className = "mem-workspace-grid";

  const fileListCol = document.createElement("div");
  fileListCol.className = "mem-file-list";

  const renderFileItems = () => {
    fileListCol.replaceChildren();
    const q = memState.searchQuery.trim().toLowerCase();
    const visible = memState.files.filter((f) => !q || f.filename.toLowerCase().includes(q));

    if (memState.loading) {
      const loadingRow = document.createElement("div");
      loadingRow.className = "mem-empty-hint";
      loadingRow.textContent = "Loading memory files...";
      fileListCol.appendChild(loadingRow);
      return;
    }

    if (visible.length === 0) {
      const emptyRow = document.createElement("div");
      emptyRow.className = "mem-empty-hint";
      emptyRow.textContent = q ? `No files matching "${memState.searchQuery}".` : "No memory files.";
      fileListCol.appendChild(emptyRow);
      return;
    }

    for (const file of visible) {
      const card = document.createElement("div");
      const isSelected = file.filename === memState.selectedFilename;
      card.className = `mem-file-item ${isSelected ? "is-selected" : ""}`;
      card.setAttribute("role", "button");
      card.tabIndex = 0;

      const infoCol = document.createElement("div");
      infoCol.className = "mem-file-info-col";

      const top = document.createElement("div");
      top.className = "mem-file-item-top";

      const fileIcon = document.createElement("span");
      fileIcon.className = "ui-icon icon-settings-file mem-file-icon";
      fileIcon.setAttribute("aria-hidden", "true");

      const nameSpan = document.createElement("span");
      nameSpan.className = "mem-file-name";
      nameSpan.textContent = file.filename;

      top.appendChild(fileIcon);
      top.appendChild(nameSpan);

      const meta = document.createElement("div");
      meta.className = "mem-file-meta";
      meta.textContent = formatMemoryFileSize(file.size_bytes);

      infoCol.appendChild(top);
      infoCol.appendChild(meta);
      card.appendChild(infoCol);

      if (file.protected) {
        const lockIcon = document.createElement("span");
        lockIcon.className = "ui-icon icon-settings-lock mem-file-lock";
        lockIcon.title = "Core memory file (protected from deletion)";
        lockIcon.setAttribute("aria-hidden", "true");
        card.appendChild(lockIcon);
      } else {
        const delBtn = document.createElement("button");
        delBtn.type = "button";
        delBtn.className = "settings-icon-danger-btn mem-file-delete-btn";
        delBtn.title = `Delete ${file.filename}`;
        delBtn.setAttribute("aria-label", `Delete ${file.filename}`);

        const delIcon = document.createElement("span");
        delIcon.className = "ui-icon icon-settings-delete";
        delIcon.setAttribute("aria-hidden", "true");
        delBtn.appendChild(delIcon);

        delBtn.addEventListener("click", (event) => {
          event.stopPropagation();
          void showConfirmDialog({
            title: "Delete Memory File",
            message: `Delete "memory/${memState.role}/${file.filename}" permanently?`,
            confirmText: "Delete",
            cancelText: "Cancel",
            isDanger: true,
            icon: "trash",
          }).then(async (confirmed) => {
            if (!confirmed) return;
            await deleteMemoryFileIpc(memState.role, file.filename);
            if (memState.selectedFilename === file.filename) {
              memState.selectedFilename = null;
            }
            memState.statusMessage = `Deleted ${file.filename}.`;
            await refreshMemoryPanelData(container);
          });
        });

        card.appendChild(delBtn);
      }

      card.addEventListener("click", () => {
        void selectMemoryFile(container, file.filename);
      });
      card.addEventListener("keydown", (event: KeyboardEvent) => {
        if (event.key === "Enter" || event.key === " ") {
          event.preventDefault();
          void selectMemoryFile(container, file.filename);
        }
      });

      fileListCol.appendChild(card);
    }
  };
  renderFileItems();

  searchInput.addEventListener("input", () => {
    memState.searchQuery = searchInput.value;
    renderFileItems();
  });

  // Right Preview / Raw Editor Card
  const editorCol = document.createElement("div");
  editorCol.className = "settings-card mem-editor-card";

  const activeEntry = memState.files.find((f) => f.filename === memState.selectedFilename) ?? null;

  if (!activeEntry) {
    const empty = document.createElement("div");
    empty.className = "mem-empty-hint";
    empty.textContent = "Select a Markdown memory file to inspect or edit.";
    editorCol.appendChild(empty);
  } else {
    // Top bar: ONLY icon-only Preview (eye) and Raw (code) switches (no file location text)
    const editorHeader = document.createElement("div");
    editorHeader.className = "mem-editor-header";

    const modeSwitch = document.createElement("div");
    modeSwitch.className = "mem-view-switcher";
    modeSwitch.setAttribute("role", "tablist");
    modeSwitch.setAttribute("aria-label", "Memory content view mode");

    const previewTabBtn = document.createElement("button");
    previewTabBtn.type = "button";
    previewTabBtn.className = `mem-view-icon-btn ${memState.viewMode === "preview" ? "is-active" : ""}`;
    previewTabBtn.title = "Preview";
    previewTabBtn.setAttribute("aria-label", "Preview Markdown");
    previewTabBtn.setAttribute("role", "tab");
    previewTabBtn.setAttribute("aria-selected", String(memState.viewMode === "preview"));
    const eyeIcon = document.createElement("span");
    eyeIcon.className = "ui-icon icon-settings-eye";
    eyeIcon.setAttribute("aria-hidden", "true");
    previewTabBtn.appendChild(eyeIcon);

    const rawTabBtn = document.createElement("button");
    rawTabBtn.type = "button";
    rawTabBtn.className = `mem-view-icon-btn ${memState.viewMode === "raw" ? "is-active" : ""}`;
    rawTabBtn.title = "Raw";
    rawTabBtn.setAttribute("aria-label", "Raw Markdown");
    rawTabBtn.setAttribute("role", "tab");
    rawTabBtn.setAttribute("aria-selected", String(memState.viewMode === "raw"));
    const codeIcon = document.createElement("span");
    codeIcon.className = "ui-icon icon-settings-code";
    codeIcon.setAttribute("aria-hidden", "true");
    rawTabBtn.appendChild(codeIcon);

    previewTabBtn.addEventListener("click", () => {
      if (memState.viewMode !== "preview") {
        memState.viewMode = "preview";
        renderMemoryView(container);
      }
    });

    rawTabBtn.addEventListener("click", () => {
      if (memState.viewMode !== "raw") {
        memState.viewMode = "raw";
        renderMemoryView(container);
      }
    });

    modeSwitch.appendChild(previewTabBtn);
    modeSwitch.appendChild(rawTabBtn);
    editorHeader.appendChild(modeSwitch);
    editorCol.appendChild(editorHeader);

    // Body: either rendered Markdown preview OR raw editable textarea
    const saveBtn = document.createElement("button");
    saveBtn.type = "button";
    saveBtn.className = "settings-btn-primary";
    saveBtn.textContent = memState.saving ? "Saving..." : "Save";
    saveBtn.disabled =
      memState.saving || memState.draftContent === memState.loadedContent;

    if (memState.viewMode === "preview") {
      const previewBox = document.createElement("div");
      previewBox.className = "mem-preview-body markdown-body";
      if (!memState.draftContent.trim()) {
        const emptyPreview = document.createElement("div");
        emptyPreview.className = "mem-empty-hint";
        emptyPreview.textContent = "This memory file is empty. Switch to Raw view to edit.";
        previewBox.appendChild(emptyPreview);
      } else {
        renderMarkdownIntoElement(previewBox, memState.draftContent, {
          enhanceCodeBlocks: true,
          highlightSyntax: true,
          showLineNumbers: false,
          renderMath: true,
          interceptLinks: true,
        });
      }
      editorCol.appendChild(previewBox);
    } else {
      const textarea = document.createElement("textarea");
      textarea.className = "mem-editor-textarea";
      textarea.value = memState.draftContent;
      textarea.spellcheck = false;
      textarea.setAttribute("aria-label", `Raw Markdown content for ${activeEntry.filename}`);

      textarea.addEventListener("input", () => {
        memState.draftContent = textarea.value;
        saveBtn.disabled =
          memState.saving || memState.draftContent === memState.loadedContent;
      });
      editorCol.appendChild(textarea);
    }

    // Bottom footer: status note (left) + Save button (bottom right)
    const editorFooter = document.createElement("div");
    editorFooter.className = "mem-editor-footer";

    const noteEl = document.createElement("div");
    noteEl.className = "settings-status-note";
    noteEl.textContent = memState.statusMessage;

    saveBtn.addEventListener("click", () => {
      memState.saving = true;
      saveBtn.disabled = true;
      saveBtn.textContent = "Saving...";
      void writeMemoryFileIpc(memState.role, activeEntry.filename, memState.draftContent)
        .then(() => {
          memState.loadedContent = memState.draftContent;
          memState.statusMessage = `Saved ${activeEntry.filename}.`;
          return refreshMemoryPanelData(container);
        })
        .catch((err) => {
          memState.statusMessage = `Save failed: ${err instanceof Error ? err.message : String(err)}`;
        })
        .finally(() => {
          memState.saving = false;
          renderMemoryView(container);
        });
    });

    editorFooter.appendChild(noteEl);
    editorFooter.appendChild(saveBtn);
    editorCol.appendChild(editorFooter);
  }

  workspace.appendChild(fileListCol);
  workspace.appendChild(editorCol);
  container.appendChild(workspace);
}

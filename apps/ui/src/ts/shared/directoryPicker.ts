/**
 * Shared native OS folder picker helper (`apps/ui/src/ts/shared/directoryPicker.ts`).
 *
 * Invokes `shell.pick_directory` on Desktop/VS Code and falls back to the browser's
 * native directory picker (`showDirectoryPicker` or `<input type="file" webkitdirectory>`)
 * without any custom text-entry popup.
 */

import { getRpc } from "./rpc.js";

interface DirectoryPickerWindow extends Window {
  showDirectoryPicker?: (options?: { mode?: "read" | "readwrite" }) => Promise<{ name?: string }>;
}

function pickDirectoryViaFileInput(): Promise<string | null> {
  if (typeof document === "undefined" || !document.body) {
    return Promise.resolve(null);
  }

  return new Promise<string | null>((resolve) => {
    const input = document.createElement("input") as HTMLInputElement & {
      webkitdirectory?: boolean;
    };
    input.type = "file";
    input.webkitdirectory = true;
    input.setAttribute("webkitdirectory", "");
    input.style.display = "none";

    let settled = false;
    const finish = (value: string | null) => {
      if (settled) return;
      settled = true;
      input.remove();
      resolve(value);
    };

    input.addEventListener("change", () => {
      const files = input.files;
      if (!files || files.length === 0) {
        finish(null);
        return;
      }
      const firstRel =
        (files[0] as File & { webkitRelativePath?: string }).webkitRelativePath || "";
      const rootFolder = firstRel.split("/")[0]?.trim() || files[0]?.name?.trim() || null;
      finish(rootFolder);
    });

    input.addEventListener("cancel", () => finish(null));
    document.body.appendChild(input);
    input.click();
  });
}

/**
 * Invokes the native OS folder picker via `shell.pick_directory` on Desktop and VS Code,
 * falling back to the browser's native OS directory picker (`showDirectoryPicker` or
 * `<input type="file" webkitdirectory>`) with zero custom popups.
 */
export async function pickDirectoryWithFallback(opts: {
  title: string;
  defaultPath?: string;
}): Promise<string | null> {
  try {
    const res = await getRpc().call<{ supported?: boolean; path?: string | null }>(
      "shell.pick_directory",
      {
        title: opts.title,
        default_path: opts.defaultPath ?? "",
      },
    );
    if (res.supported) {
      return res.path && res.path.trim() ? res.path.trim() : null;
    }
  } catch {
    // Host transport omitted `shell.pick_directory`; continue to browser native picker.
  }

  const win = typeof window !== "undefined" ? (window as DirectoryPickerWindow) : null;
  if (win && typeof win.showDirectoryPicker === "function") {
    try {
      const handle = await win.showDirectoryPicker({ mode: "read" });
      return handle?.name && handle.name.trim() ? handle.name.trim() : null;
    } catch (error) {
      if (error instanceof DOMException && error.name === "AbortError") {
        return null;
      }
    }
  }

  return pickDirectoryViaFileInput();
}

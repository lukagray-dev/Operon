/**
 * Grounded AI Research Sources Strip & Citation Preview
 * (`apps/ui/src/ts/main-content/messages/asistant/sources-strip.ts`).
 *
 * Displays cited source chips at the footer of Research assistant turns and
 * opens a Liquid Glass preview card when clicking inline `[[n]]` citation pills.
 */

import { getRpc } from "../../../shared/rpc.js";
import type { SourceEntry } from "../../../shared/types.js";

function openSourceUrl(url: string): void {
  void getRpc()
    .call("shell.open_external", { url })
    .catch(() => {
      window.open(url, "_blank", "noopener,noreferrer");
    });
}

/**
 * Renders the collapsible/compact Sources strip for an AI Research assistant turn
 * listing the `SourceEntry` items referenced by `citedIndices` (or all session sources).
 */
export function createSourcesStripElement(
  citedIndices: number[],
  sourcesByIndex: ReadonlyMap<number, SourceEntry>,
): HTMLElement | null {
  const entries: SourceEntry[] = [];
  const seen = new Set<number>();

  const indicesToRender =
    citedIndices.length > 0 ? citedIndices : Array.from(sourcesByIndex.keys());

  for (const idx of indicesToRender) {
    if (seen.has(idx)) continue;
    const entry = sourcesByIndex.get(idx);
    if (entry) {
      seen.add(idx);
      entries.push(entry);
    }
  }

  if (entries.length === 0) {
    return null;
  }

  const strip = document.createElement("div");
  strip.className = "assistant-sources-strip";

  const label = document.createElement("div");
  label.className = "sources-strip-label";

  const globeIcon = document.createElement("span");
  globeIcon.className = "ui-icon icon-sources-globe";
  globeIcon.setAttribute("aria-hidden", "true");
  label.appendChild(globeIcon);

  const labelText = document.createElement("span");
  labelText.textContent = `Sources (${entries.length})`;
  label.appendChild(labelText);
  strip.appendChild(label);

  const list = document.createElement("div");
  list.className = "sources-strip-cards";

  for (const src of entries) {
    const card = document.createElement("button");
    card.type = "button";
    card.className = "source-card-chip";
    card.setAttribute("data-source-index", String(src.index));
    card.setAttribute("data-tooltip", src.snippet || src.url);

    const idxBadge = document.createElement("span");
    idxBadge.className = "source-card-index";
    idxBadge.textContent = String(src.index);
    card.appendChild(idxBadge);

    const meta = document.createElement("span");
    meta.className = "source-card-meta";

    const title = document.createElement("span");
    title.className = "source-card-title";
    title.textContent = src.title;
    meta.appendChild(title);

    const domain = document.createElement("span");
    domain.className = "source-card-domain";
    domain.textContent = src.domain ?? src.url;
    meta.appendChild(domain);

    card.appendChild(meta);

    const extIcon = document.createElement("span");
    extIcon.className = "ui-icon icon-sources-external";
    extIcon.setAttribute("aria-hidden", "true");
    card.appendChild(extIcon);

    card.addEventListener("click", (e) => {
      e.stopPropagation();
      openSourceUrl(src.url);
    });
    list.appendChild(card);
  }

  strip.appendChild(list);
  return strip;
}

/** Highlights and scrolls cleanly to the cited source card or opens a floating preview. */
export function highlightOrPreviewCitation(
  rowEl: HTMLElement,
  sourceIndex: number,
  sourcesByIndex: ReadonlyMap<number, SourceEntry>,
): void {
  const chip = rowEl.querySelector<HTMLElement>(
    `.source-card-chip[data-source-index="${sourceIndex}"]`,
  );
  if (chip) {
    chip.scrollIntoView({ block: "nearest", behavior: "smooth" });
    chip.classList.add("is-highlighted");
    window.setTimeout(() => {
      chip.classList.remove("is-highlighted");
    }, 1400);
    return;
  }

  const entry = sourcesByIndex.get(sourceIndex);
  if (entry) {
    openSourceUrl(entry.url);
  }
}

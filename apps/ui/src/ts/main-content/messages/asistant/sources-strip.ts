/** Resolve grounded citation numbers against the active conversation's source table. */
import { openAppLink } from "../../../shared/links.js";
import type { SourceEntry } from "../../../shared/types.js";

export function openCitation(
  sourceIndex: number,
  sourcesByIndex: ReadonlyMap<number, SourceEntry>,
): void {
  const source = sourcesByIndex.get(sourceIndex);
  if (source) openAppLink(source.url);
}

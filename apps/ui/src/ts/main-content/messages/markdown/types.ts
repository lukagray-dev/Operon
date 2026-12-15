/**
 * Type definitions for Operon's UI-side Markdown compiler, live streaming
 * DOM updater, and post-processing hooks (`apps/ui/src/ts/main-content/messages/markdown/`).
 */

import type { SourceEntry } from "../../../shared/types.js";

/** Options controlling DOM post-processing after Markdown HTML compilation. */
export interface RenderMarkdownOptions {
  /** Wrap `<pre>` blocks in header cards with language label, line numbers, and copy button. */
  enhanceCodeBlocks?: boolean;
  /** Run Highlight.js syntax highlighting over `<pre><code>` elements. */
  highlightSyntax?: boolean;
  /** Show line numbers gutter beside fenced code blocks. */
  showLineNumbers?: boolean;
  /** Render `.math.math-inline` and `.math.math-display` spans via bundled KaTeX. */
  renderMath?: boolean;
  /** Intercept external hyperlinks to open via `shell.open_external`. */
  interceptLinks?: boolean;
  /** Optional Research mode source lookup map for `[[n]]` citation pills. */
  sourcesByIndex?: ReadonlyMap<number, SourceEntry>;
  /** Optional click callback invoked when the user clicks a `[[n]]` citation pill. */
  onCitationClick?: (sourceIndex: number, anchorElement: HTMLElement) => void;
  /** Optional click callback invoked when the user clicks a local/file hyperlink. */
  onLocalLinkClick?: (href: string) => void;
}

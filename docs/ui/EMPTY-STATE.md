# Operon Main Content Empty State Specification (`docs/ui/EMPTY-STATE.md`)

This document defines the layout, typography, quote database structure, strict-CSP runtime bundling, and visibility rules for Operon's shared **Empty State** (`apps/ui/src/ts/main-content/empty-state/`).

---

## 1. Visual Design & Positioning

Rendered inside `#main-messages-area` above the bottom-docked `#main-input-region` across all four surfaces (`desktop`, `mobile`, `vscode`, `chrome`):

* **Vertical & Horizontal Alignment:**
  * Vertically centered (`justify-content: center`) inside `#main-messages-area`.
  * Horizontally spans up to the exact `max-width: 780px` width of the input panel (`#main-input-region`), left-aligned for clean editorial legibility.
* **Typography & Color Tokens (`docs/UI-PREFERANCES.md`):**
  * **Font Family:** Strictly `var(--assistant-font)` (`Operon Literata` by default, tracking `data-assistant-font` overrides `Lora` and `Merriweather`).
  * **Title (`#empty-state-title`):** `var(--text-secondary)` (`#979797`), weight `600`, `clamp(19px, 2.2vw, 24px)`.
  * **Body (`#empty-state-body`):** `var(--text-muted)` (`#555555`), weight `400`, `clamp(14.5px, 1.55vw, 16px)`, `line-height: 1.72`.
* **Tone & Content (`quote.json`):**
  * Stores longer, raw, inversely motivational / bittersweet reflections (`{ id, title, body }`) with zero emojis.
  * Selects one random quote on app launch via `pickRandomQuote` (using `crypto.getRandomValues` when available) so each launch surfaces a fresh quote without flickering during mode or sidebar interactions.

---

## 2. File Layout & Strict-CSP Data Bundling

| Layer | File | Responsibility |
| :--- | :--- | :--- |
| **Quotes Database** | [apps/ui/src/ts/main-content/empty-state/quote.json](../../apps/ui/src/ts/main-content/empty-state/quote.json) | Canonical JSON array of `{ id, title, body }` quotes |
| **Generated ES Module** | `quoteData.js` (generated in `dist/js/...` and `.test-dist/...` by [build-assets.mjs](../../apps/ui/scripts/build-assets.mjs)) + [quoteData.d.ts](../../apps/ui/src/ts/main-content/empty-state/quoteData.d.ts) | Wraps `quote.json` as a standard ES module export so VS Code (`default-src 'none'; script-src ...` without `connect-src`) and mobile WebViews load quotes without `fetch()` or JSON import assertions |
| **Types** | [apps/ui/src/ts/main-content/empty-state/types.ts](../../apps/ui/src/ts/main-content/empty-state/types.ts) | `EmptyStateQuote`, `EmptyStateDisplayModel` |
| **Pure State** | [apps/ui/src/ts/main-content/empty-state/state.ts](../../apps/ui/src/ts/main-content/empty-state/state.ts) | `pickRandomQuote`, `shouldShowEmptyState`, `buildEmptyStateDisplayModel` |
| **Controller** | [apps/ui/src/ts/main-content/empty-state/emptyState.ts](../../apps/ui/src/ts/main-content/empty-state/emptyState.ts) | `initEmptyState(host)` mounted in [app.ts](../../apps/ui/src/ts/app.ts) |
| **CSS** | [apps/ui/src/css/main-content/empty-state/empty-state.css](../../apps/ui/src/css/main-content/empty-state/empty-state.css) | Centered container, `--assistant-font`, color tokens, reveal animation |

---

## 3. Visibility Rules (`shouldShowEmptyState`)

* **Shown (`visible: true`):** When `activeSessionId === null` (no session opened), or when an opened session has `message_count === 0` and is not currently streaming.
* **Hidden (`visible: false`):** Immediately when the user submits the first prompt (`activeStreamingSessionId === activeSessionId`) or selects an existing session with `message_count > 0`.

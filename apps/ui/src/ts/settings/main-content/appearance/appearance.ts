/**
 * Appearance Settings Panel (`apps/ui/src/ts/settings/main-content/appearance/appearance.ts`).
 *
 * Manages bundled typography (`--ui-font`, `--assistant-font`, `--mono-font`),
 * Code Block & Table themes, and live 60fps Thinking Orb previews powered by
 * `ThinkingOrbRenderer`.
 */

import { ThinkingOrbRenderer } from "../../../main-content/messages/asistant/thinking-orbs/orb-renderer.js";
import { appState } from "../../../shared/state.js";
import type { HostKind, SettingsBundle } from "../../../shared/types.js";
import {
  createSegmentedControl,
  createSettingsCard,
  createSettingsPageHeading,
  createSettingsRow,
  createToggleSwitch,
} from "../../dom.js";
import { settingsState } from "../../state.js";
import { persistAppearanceConfigIpc } from "./ipc.js";
import {
  ASSISTANT_FONT_OPTIONS,
  CODE_THEME_OPTIONS,
  MONO_FONT_OPTIONS,
  ORB_SPEED_OPTIONS,
  ORB_STYLE_OPTIONS,
  TABLE_THEME_OPTIONS,
  UI_FONT_OPTIONS,
  type FontOption,
} from "./types.js";

let pendingAppearanceSave = Promise.resolve();
/** Prevents config watcher reads from replacing appearance changes still being saved. */
export async function waitForAppearanceSaves(): Promise<void> {
  let pending: Promise<void>;
  do {
    pending = pendingAppearanceSave;
    await pending;
  } while (pending !== pendingAppearanceSave);
}

let activeOrbRenderers: ThinkingOrbRenderer[] = [];

/** Stops any running 60fps orb preview animations when leaving Appearance or closing Settings. */
export function cleanupAppearanceOrbs(): void {
  for (const renderer of activeOrbRenderers) {
    renderer.destroy();
  }
  activeOrbRenderers = [];
}

function buildFontPreviewGrid<T extends string>(opts: {
  options: ReadonlyArray<FontOption<T>>;
  selected: T;
  onSelect: (name: T) => void;
}): HTMLDivElement {
  const grid = document.createElement("div");
  grid.className = "theme-grid font-preview-grid";

  const cards: HTMLDivElement[] = [];

  for (const font of opts.options) {
    const card = document.createElement("button");
    card.type = "button";
    card.className = `theme-preview-card font-preview-card ${font.name === opts.selected ? "is-selected" : ""}`;

    const header = document.createElement("div");
    header.className = "theme-card-header";
    const title = document.createElement("span");
    title.className = "theme-card-title";
    title.textContent = font.name;
    const dot = document.createElement("span");
    dot.className = "theme-card-badge";
    header.appendChild(title);
    header.appendChild(dot);

    const sample = document.createElement("div");
    sample.className = "font-card-sample";
    sample.style.fontFamily = font.fontFamily;

    const headline = document.createElement("div");
    headline.className = "font-sample-headline";
    headline.textContent = font.sampleHeadline;

    const desc = document.createElement("div");
    desc.className = "font-sample-desc";
    desc.textContent = font.sampleDesc;

    sample.appendChild(headline);
    sample.appendChild(desc);

    card.appendChild(header);
    card.appendChild(sample);

    card.addEventListener("click", () => {
      for (const other of cards) {
        other.classList.remove("is-selected");
      }
      card.classList.add("is-selected");
      opts.onSelect(font.name);
    });

    cards.push(card as unknown as HTMLDivElement);
    grid.appendChild(card);
  }

  return grid;
}

/** Renders the Appearance Settings panel and starts live orb canvas previews. */
export function renderAppearancePanel(
  container: HTMLElement,
  bundle: SettingsBundle,
  _host: HostKind,
): void {
  cleanupAppearanceOrbs();
  container.replaceChildren();

  const app = structuredClone(bundle.app);

  const persistUi = () => {
    const ui = { ...app.ui };
    appState.setUiPreferences(ui);
    const current = settingsState.getBundle();
    if (current) settingsState.setBundle({ ...current, app: { ...current.app, ui } });

    // Serialize rapid changes so disk writes cannot restore an older selection.
    pendingAppearanceSave = pendingAppearanceSave.then(async () => {
      try {
        await persistAppearanceConfigIpc({ ...(settingsState.getBundle()?.app ?? app), ui });
      } catch (err) {
        console.warn("[AppearanceSettings] Failed to save config.json:", err);
      }
    });
  };

  // Header Banner
  container.append(createSettingsPageHeading("Appearance"));

  // ── Section 1: Code Blocks & Tables ────────────────────────────────────────
  const { card: codeCard, appendDivider: appendCodeDiv } = createSettingsCard(
    "Code Block & Table Appearance",
  );

  const codeThemeGrid = document.createElement("div");
  codeThemeGrid.className = "theme-grid";
  const codeCards: HTMLElement[] = [];

  for (const theme of CODE_THEME_OPTIONS) {
    const card = document.createElement("button");
    card.type = "button";
    card.className = `theme-preview-card ${theme.id === app.ui.code_block_theme ? "is-selected" : ""}`;

    const header = document.createElement("div");
    header.className = "theme-card-header";
    const title = document.createElement("span");
    title.className = "theme-card-title";
    title.textContent = theme.label;
    const badge = document.createElement("span");
    badge.className = "theme-card-badge";
    header.appendChild(title);
    header.appendChild(badge);

    const preview = document.createElement("div");
    preview.className = `theme-code-preview is-${theme.id}`;
    for (const line of theme.sampleLines) {
      const lineDiv = document.createElement("div");
      lineDiv.textContent = line;
      preview.appendChild(lineDiv);
    }

    card.appendChild(header);
    card.appendChild(preview);

    card.addEventListener("click", () => {
      for (const other of codeCards) {
        other.classList.remove("is-selected");
      }
      card.classList.add("is-selected");
      app.ui.code_block_theme = theme.id;
      void persistUi();
    });

    codeCards.push(card);
    codeThemeGrid.appendChild(card);
  }
  codeCard.appendChild(codeThemeGrid);

  appendCodeDiv();
  codeCard.appendChild(
    createSettingsRow({
      title: "Show Line Numbers in Code",
      description: "Display a non-selectable line-number gutter inside fenced code blocks",
      control: createToggleSwitch({
        id: "toggle-app-line-numbers",
        checked: app.ui.show_line_numbers,
        ariaLabel: "Show line numbers in code",
        onChange: (checked) => {
          app.ui.show_line_numbers = checked;
          void persistUi();
        },
      }),
    }),
  );

  appendCodeDiv();
  codeCard.appendChild(
    createSettingsRow({
      title: "Highlight Inline Code",
      description: "Render inline code spans with tinted pill framing",
      control: createToggleSwitch({
        id: "toggle-app-inline-code",
        checked: app.ui.highlight_inline_code,
        ariaLabel: "Highlight inline code",
        onChange: (checked) => {
          app.ui.highlight_inline_code = checked;
          void persistUi();
        },
      }),
    }),
  );

  appendCodeDiv();
  const tableTitle = document.createElement("div");
  tableTitle.className = "settings-subsection-title";
  tableTitle.textContent = "Tables Appearance";
  codeCard.appendChild(tableTitle);

  const tableGrid = document.createElement("div");
  tableGrid.className = "theme-grid";
  const tableCards: HTMLElement[] = [];

  for (const tbl of TABLE_THEME_OPTIONS) {
    const card = document.createElement("button");
    card.type = "button";
    card.className = `theme-preview-card ${tbl.id === app.ui.table_theme ? "is-selected" : ""}`;

    const header = document.createElement("div");
    header.className = "theme-card-header";
    const title = document.createElement("span");
    title.className = "theme-card-title";
    title.textContent = tbl.label;
    const badge = document.createElement("span");
    badge.className = "theme-card-badge";
    header.appendChild(title);
    header.appendChild(badge);

    const preview = document.createElement("div");
    preview.className = `theme-table-preview is-${tbl.id}`;

    const row1 = document.createElement("div");
    row1.className = "theme-table-row";
    const h1 = document.createElement("span");
    h1.className = "theme-table-cell is-head";
    h1.textContent = "Key";
    const h2 = document.createElement("span");
    h2.className = "theme-table-cell is-head";
    h2.textContent = "Type";
    row1.appendChild(h1);
    row1.appendChild(h2);

    const row2 = document.createElement("div");
    row2.className = "theme-table-row";
    const c1 = document.createElement("span");
    c1.className = "theme-table-cell";
    c1.textContent = "id";
    const c2 = document.createElement("span");
    c2.className = "theme-table-cell";
    c2.textContent = "string";
    row2.appendChild(c1);
    row2.appendChild(c2);

    preview.appendChild(row1);
    preview.appendChild(row2);
    card.appendChild(header);
    card.appendChild(preview);

    card.addEventListener("click", () => {
      for (const other of tableCards) {
        other.classList.remove("is-selected");
      }
      card.classList.add("is-selected");
      app.ui.table_theme = tbl.id;
      void persistUi();
    });

    tableCards.push(card);
    tableGrid.appendChild(card);
  }
  codeCard.appendChild(tableGrid);
  container.appendChild(codeCard);

  // ── Section 2: Thinking & Reasoning Orb ────────────────────────────────────
  const { card: orbCard, appendDivider: appendOrbDiv } = createSettingsCard(
    "Thinking & Reasoning Orb",
  );

  const orbDesc = document.createElement("div");
  orbDesc.className = "settings-row-desc";
  orbDesc.textContent =
    "Choose the 60fps monochrome particle animation displayed while the agent reasons.";
  orbCard.appendChild(orbDesc);

  const orbGrid = document.createElement("div");
  orbGrid.className = "orb-grid";
  const orbCards: HTMLElement[] = [];

  for (const orbOpt of ORB_STYLE_OPTIONS) {
    const card = document.createElement("button");
    card.type = "button";
    card.className = `orb-selection-card ${orbOpt.id === app.ui.thinking_orb_style ? "is-selected" : ""}`;

    const canvas = document.createElement("canvas");
    canvas.className = "orb-preview-canvas";
    canvas.width = 64;
    canvas.height = 64;

    const title = document.createElement("div");
    title.className = "orb-card-title";
    title.textContent = orbOpt.title;

    const sub = document.createElement("div");
    sub.className = "orb-card-subtitle";
    sub.textContent = orbOpt.subtitle;

    card.appendChild(canvas);
    card.appendChild(title);
    card.appendChild(sub);

    try {
      const renderer = new ThinkingOrbRenderer(canvas, {
        state: orbOpt.id,
        size: 64,
        speed: app.ui.orb_speed_multiplier,
        dark: true,
      });
      renderer.start();
      activeOrbRenderers.push(renderer);
    } catch (err) {
      console.warn(`[AppearanceSettings] Orb preview init failed for ${orbOpt.id}:`, err);
    }

    card.addEventListener("click", () => {
      for (const other of orbCards) {
        other.classList.remove("is-selected");
      }
      card.classList.add("is-selected");
      app.ui.thinking_orb_style = orbOpt.id;
      void persistUi();
    });

    orbCards.push(card);
    orbGrid.appendChild(card);
  }
  orbCard.appendChild(orbGrid);

  appendOrbDiv();
  orbCard.appendChild(
    createSettingsRow({
      title: "Orb Animation Speed",
      description: "Tune particle velocity and orbital rotation speed",
      control: createSegmentedControl({
        ariaLabel: "Orb animation speed",
        selectedValue: String(app.ui.orb_speed_multiplier),
        options: ORB_SPEED_OPTIONS.map((o) => ({
          value: String(o.value),
          label: o.label,
        })),
        onSelect: (val) => {
          const speed = Number.parseFloat(val) || 3.0;
          app.ui.orb_speed_multiplier = speed;
          for (const renderer of activeOrbRenderers) {
            renderer.setSpeed(speed);
          }
          void persistUi();
        },
      }),
    }),
  );

  appendOrbDiv();
  orbCard.appendChild(
    createSettingsRow({
      title: "Show Live Orb in Workgroups",
      description: "Display active 60fps particle animation during reasoning and tool calls",
      control: createToggleSwitch({
        id: "toggle-app-live-orb",
        checked: app.ui.show_live_orb,
        ariaLabel: "Show live orb in workgroups",
        onChange: (checked) => {
          app.ui.show_live_orb = checked;
          void persistUi();
        },
      }),
    }),
  );
  container.appendChild(orbCard);

  // ── Section 3: Bundled Typography (`config.ui`) ────────────────────────────
  const { card: fontCard, appendDivider: appendFontDiv } = createSettingsCard(
    "Bundled Typography (Zero System Fonts)",
  );

  const uiTitle = document.createElement("div");
  uiTitle.className = "settings-subsection-title";
  uiTitle.textContent = "Primary Interface Font (--ui-font)";
  fontCard.appendChild(uiTitle);
  fontCard.appendChild(
    buildFontPreviewGrid({
      options: UI_FONT_OPTIONS,
      selected: app.ui.ui_font,
      onSelect: (name) => {
        app.ui.ui_font = name;
        void persistUi();
      },
    }),
  );

  appendFontDiv();
  const astTitle = document.createElement("div");
  astTitle.className = "settings-subsection-title";
  astTitle.textContent = "Assistant Response Font (--assistant-font)";
  fontCard.appendChild(astTitle);
  fontCard.appendChild(
    buildFontPreviewGrid({
      options: ASSISTANT_FONT_OPTIONS,
      selected: app.ui.assistant_font,
      onSelect: (name) => {
        app.ui.assistant_font = name;
        void persistUi();
      },
    }),
  );

  appendFontDiv();
  const monoTitle = document.createElement("div");
  monoTitle.className = "settings-subsection-title";
  monoTitle.textContent = "Monospace Code & Path Font (--mono-font)";
  fontCard.appendChild(monoTitle);
  fontCard.appendChild(
    buildFontPreviewGrid({
      options: MONO_FONT_OPTIONS,
      selected: app.ui.mono_font,
      onSelect: (name) => {
        app.ui.mono_font = name;
        void persistUi();
      },
    }),
  );

  container.appendChild(fontCard);
}

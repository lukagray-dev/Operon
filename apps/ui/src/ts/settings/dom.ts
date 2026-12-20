/**
 * Shared XSS-safe DOM builder primitives for Settings panels
 * (`apps/ui/src/ts/settings/dom.ts`).
 *
 * Every element is constructed with `document.createElement` and `textContent`
 * (zero `innerHTML` string interpolation) so strict CSP and security guarantees
 * hold across all 4 surfaces.
 */

/** Titles share the same hierarchy across the modal and standalone Settings. */
export function createSettingsPageHeading(title: string): HTMLHeadingElement {
  const heading = document.createElement("h1");
  heading.className = "settings-page-heading";
  heading.textContent = title;
  return heading;
}

/** A compact search pill with an accessible name and room for adjacent actions. */
export function createSettingsSearch(label: string, value: string) {
  const wrapper = document.createElement("div");
  wrapper.className = "settings-search";
  const icon = document.createElement("span");
  icon.className = "ui-icon icon-settings-search";
  icon.setAttribute("aria-hidden", "true");
  const input = document.createElement("input");
  input.type = "search";
  input.className = "settings-input";
  input.placeholder = label;
  input.setAttribute("aria-label", label);
  input.autocomplete = "off";
  input.spellcheck = false;
  input.value = value;
  wrapper.append(icon, input);
  return { wrapper, input };
}

/** Creates a subtle monochrome `"Desktop only"` pill badge for unsupported surfaces. */
export function createDesktopOnlyBadge(label = "Desktop only"): HTMLSpanElement {
  const badge = document.createElement("span");
  badge.className = "settings-surface-badge";
  badge.textContent = label;
  return badge;
}

/** Creates a Crimson Red danger/warning banner (`--danger-glass` + `--danger-border`). */
export function createDangerNoticeBanner(title: string, message: string): HTMLElement {
  const banner = document.createElement("div");
  banner.className = "settings-danger-banner";
  banner.setAttribute("role", "alert");

  const icon = document.createElement("span");
  icon.className = "ui-icon icon-settings-warning settings-danger-icon";
  icon.setAttribute("aria-hidden", "true");
  banner.appendChild(icon);

  const textWrap = document.createElement("div");
  textWrap.className = "settings-danger-text";

  const titleEl = document.createElement("div");
  titleEl.className = "settings-danger-title";
  titleEl.textContent = title;

  const msgEl = document.createElement("div");
  msgEl.className = "settings-danger-desc";
  msgEl.textContent = message;

  textWrap.appendChild(titleEl);
  textWrap.appendChild(msgEl);
  banner.appendChild(textWrap);
  return banner;
}

/** Creates a Liquid Glass card container with optional header title & divider. */
export function createSettingsCard(
  headerTitle?: string,
  badgeText?: string | null,
): { card: HTMLDivElement; appendDivider: () => void } {
  const card = document.createElement("div");
  card.className = "settings-card";

  const appendDivider = () => {
    const div = document.createElement("div");
    div.className = "settings-card-divider";
    card.appendChild(div);
  };

  if (headerTitle) {
    const header = document.createElement("div");
    header.className = "settings-card-header";

    const label = document.createElement("h2");
    label.className = "settings-card-title";
    label.textContent = headerTitle;
    header.appendChild(label);

    if (badgeText) {
      header.appendChild(createDesktopOnlyBadge(badgeText));
    }

    card.appendChild(header);
    appendDivider();
  }

  return { card, appendDivider };
}

/** Creates a standard horizontal setting row (`title` + `description` on left, `control` on right). */
export function createSettingsRow(opts: {
  title: string;
  description: string;
  control: HTMLElement;
  alignStart?: boolean;
  badgeText?: string | null;
}): HTMLDivElement {
  const row = document.createElement("div");
  row.className = `settings-row ${opts.alignStart ? "is-align-start" : ""}`;

  const textWrap = document.createElement("div");
  textWrap.className = "settings-row-text";

  const titleRow = document.createElement("div");
  titleRow.className = "settings-row-title-row";

  const titleEl = document.createElement("div");
  titleEl.className = "settings-row-title";
  titleEl.textContent = opts.title;
  titleRow.appendChild(titleEl);

  if (opts.badgeText) {
    titleRow.appendChild(createDesktopOnlyBadge(opts.badgeText));
  }

  const descEl = document.createElement("div");
  descEl.className = "settings-row-desc";
  descEl.textContent = opts.description;

  textWrap.appendChild(titleRow);
  textWrap.appendChild(descEl);

  row.appendChild(textWrap);
  row.appendChild(opts.control);
  return row;
}

/** Creates an accessible pill toggle switch (`role="switch"`). */
export function createToggleSwitch(opts: {
  id?: string;
  checked: boolean;
  disabled?: boolean;
  ariaLabel: string;
  onChange: (nextChecked: boolean) => void;
}): HTMLButtonElement {
  const btn = document.createElement("button");
  btn.type = "button";
  if (opts.id) {
    btn.id = opts.id;
  }
  btn.className = `settings-toggle ${opts.checked ? "is-checked" : ""}`;
  btn.setAttribute("role", "switch");
  btn.setAttribute("aria-checked", String(opts.checked));
  btn.setAttribute("aria-label", opts.ariaLabel);
  btn.disabled = Boolean(opts.disabled);

  let current = opts.checked;
  btn.addEventListener("click", () => {
    if (btn.disabled) {
      return;
    }
    current = !current;
    btn.classList.toggle("is-checked", current);
    btn.setAttribute("aria-checked", String(current));
    opts.onChange(current);
  });

  return btn;
}

/** Creates a monochrome segmented pill selector (`radiogroup`). */
export function createSegmentedControl<T extends string>(opts: {
  options: Array<{ value: T; label: string; disabled?: boolean }>;
  selectedValue: T;
  ariaLabel: string;
  onSelect: (value: T) => void;
}): HTMLDivElement {
  const group = document.createElement("div");
  group.className = "settings-segmented";
  group.setAttribute("role", "radiogroup");
  group.setAttribute("aria-label", opts.ariaLabel);

  const buttons: HTMLButtonElement[] = [];

  for (const option of opts.options) {
    const btn = document.createElement("button");
    btn.type = "button";
    const isActive = option.value === opts.selectedValue;
    btn.className = `settings-segmented-btn ${isActive ? "is-active" : ""}`;
    btn.setAttribute("role", "radio");
    btn.setAttribute("aria-checked", String(isActive));
    btn.textContent = option.label;
    btn.disabled = Boolean(option.disabled);

    btn.addEventListener("click", () => {
      if (btn.disabled) {
        return;
      }
      for (const other of buttons) {
        const match = other === btn;
        other.classList.toggle("is-active", match);
        other.setAttribute("aria-checked", String(match));
      }
      opts.onSelect(option.value);
    });

    buttons.push(btn);
    group.appendChild(btn);
  }

  return group;
}

/** Creates a text or secret input field (with optional `eye`/`eye-off` visibility button). */
export function createTextField(opts: {
  id?: string;
  value: string;
  placeholder?: string;
  secret?: boolean;
  mono?: boolean;
  ariaLabel?: string;
  onInput?: (val: string) => void;
  onBlur?: (val: string) => void;
}): { wrapper: HTMLElement; input: HTMLInputElement } {
  const wrapper = document.createElement("div");
  wrapper.className = "settings-input-wrap";

  const input = document.createElement("input");
  if (opts.id) {
    input.id = opts.id;
  }
  input.type = opts.secret ? "password" : "text";
  input.className = `settings-input ${opts.mono ? "is-mono" : ""}`;
  input.value = opts.value;
  input.placeholder = opts.placeholder ?? "";
  input.autocomplete = "off";
  input.spellcheck = false;
  if (opts.ariaLabel) {
    input.setAttribute("aria-label", opts.ariaLabel);
  }

  input.addEventListener("input", () => opts.onInput?.(input.value));
  input.addEventListener("blur", () => opts.onBlur?.(input.value));
  wrapper.appendChild(input);

  if (opts.secret) {
    const revealBtn = document.createElement("button");
    revealBtn.type = "button";
    revealBtn.className = "settings-input-reveal-btn";
    revealBtn.title = "Show or hide secret";
    revealBtn.setAttribute("aria-label", "Toggle secret visibility");

    const eyeIcon = document.createElement("span");
    eyeIcon.className = "ui-icon icon-settings-eye";
    eyeIcon.setAttribute("aria-hidden", "true");
    revealBtn.appendChild(eyeIcon);

    revealBtn.addEventListener("click", () => {
      const showing = input.type === "text";
      input.type = showing ? "password" : "text";
      eyeIcon.classList.toggle("icon-settings-eye", showing);
      eyeIcon.classList.toggle("icon-settings-eye-off", !showing);
    });

    wrapper.appendChild(revealBtn);
  }

  return { wrapper, input };
}

/** Creates a monochrome range slider with a live tabular value readout. */
export function createRangeSlider(opts: {
  id: string;
  min: number;
  max: number;
  step: number;
  value: number;
  formatValue: (value: number) => string;
  ariaLabel: string;
  onInput?: (value: number) => void;
  onChange: (value: number) => void;
}): { wrapper: HTMLElement; input: HTMLInputElement; output: HTMLOutputElement } {
  const wrapper = document.createElement("div");
  wrapper.className = "settings-slider-wrap";

  const input = document.createElement("input");
  input.id = opts.id;
  input.type = "range";
  input.className = "settings-slider";
  input.min = String(opts.min);
  input.max = String(opts.max);
  input.step = String(opts.step);
  input.value = String(opts.value);
  input.setAttribute("aria-label", opts.ariaLabel);

  const output = document.createElement("output");
  output.className = "settings-slider-value";
  output.htmlFor = opts.id;
  output.textContent = opts.formatValue(opts.value);

  input.addEventListener("input", () => {
    const val = Number(input.value);
    output.textContent = opts.formatValue(val);
    opts.onInput?.(val);
  });

  input.addEventListener("change", () => {
    const val = Number(input.value);
    output.textContent = opts.formatValue(val);
    opts.onChange(val);
  });

  wrapper.appendChild(input);
  wrapper.appendChild(output);
  return { wrapper, input, output };
}

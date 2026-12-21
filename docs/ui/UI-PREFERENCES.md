# UI Preferences & Design System

**Aesthetic Philosophy:** Pure Monochrome (Black & White tonal scale) + Crimson Red for critical/sensitive actions, crafted with **Apple's Liquid Glass** material depth, implemented in zero-framework, static CSS & TypeScript.

## **Color System (Strict Monochrome + Semantic Red)**

Operon’s interface and the icons we create use monochrome. Visual hierarchy comes from **luminance, opacity, blur, and specular edge highlights**, with **Red** reserved for destructive, sensitive, or high-risk agent operations.

Third-party artwork keeps its original colors. Show publisher-provided connector and provider icons as supplied. Use an Operon monochrome icon when no artwork is available.

### Dark Mode Palette (Always)

* **Canvas Base (`--bg-canvas`):** #000000 (Pure OLED Black)
* **Elevated Surfaces (`--bg-surface-1`):** #0a0a0a
* **Secondary Panels (`--bg-surface-2`):** #141414
* **Interactive Hover / Active Fill (`--bg-hover`):** #191919c2
* **Primary Text (`--text-primary`):** #FFFFFF (Pure White)
* **Secondary Text (`--text-secondary`):** #979797
* **Muted / Metadata Text (`--text-muted`):** #555555
* **Primary Accent / CTA Fill (`--accent-mono-bg` / `--accent-mono-fg`):** `#FFFFFF` background (`--accent-mono-bg`) with `#000000` text (`--accent-mono-fg`)

### Danger & Sensitive Action Palette (Strict Red)

Used **only** for destructive actions (delete session, revoke keys, clear memory, etc):

* **Danger Primary (`--danger-base`):** #D70015
* **Danger Glass Tint (`--danger-glass`):** rgba(255, 59, 48, 0.14)
* **Danger Specular Border (`--danger-border`):** rgba(255, 59, 48, 0.45)

## **Typography & Bundled Fonts (Zero System Fonts)**

Operon bundles every font inside `apps/ui/src/assets/fonts/` and never falls back to or depends on OS/system fonts. All fonts are imported via `@font-face` in [apps/ui/src/css/shared/tokens.css](file:///d:/Operon/apps/ui/src/css/shared/tokens.css) and switched via lowercase kebab-case `<html>` attributes (`data-mono-font`, `data-assistant-font`, `data-ui-font` — mapped from the display names stored in `config/config.json`, e.g., `"JetBrains Mono"` $\rightarrow$ `data-mono-font="jetbrains-mono"`).

| Token | Usage Scope | Default | User-Selectable Options | Font Assets Directory |
| :--- | :--- | :--- | :--- | :--- |
| `--mono-font` | All monospace text everywhere in the UI (code blocks, inline code, terminal, IDs, paths) | **KodeMono** | `KodeMono`, `JetBrains Mono`, `Fira Code` | `apps/ui/src/assets/fonts/{KodeMono,JetBrains_Mono,Fira_Code}` |
| `--assistant-font` | Assistant responses only | **Literata** | `Literata`, `Lora`, `Merriweather` | `apps/ui/src/assets/fonts/{Literata,Lora,Merriweather}` |
| `--ui-font` | All remaining UI chrome, labels, inputs, navigation, and settings | **OpenSans** | `OpenSans`, `Roboto`, `Inter` | `apps/ui/src/assets/fonts/{OpenSans,Roboto,Inter}` |

### Font Rules

1. **No External or System Fonts:** Never reference `-apple-system`, `Segoe UI`, `system-ui`, `sans-serif`, `serif`, `monospace`, or external CDNs in CSS.
2. **Strict Role Separation:** `--assistant-font` applies exclusively to assistant message bodies; `--mono-font` applies everywhere monospace rendering is needed; `--ui-font` governs all other interface elements.

## **Apple Liquid Glass Material System**

Operon translates Apple's **Liquid Glass** aesthetic into pure, lightweight CSS without runtime shaders or heavy libraries—relying on multi-layered translucency, high-radius squircle geometry, backdrop saturation/blur, and crisp 1px specular rim lighting.

### Core Glass Tokens (CSS Variables)

```css
:root {
  /* Dark Mode Liquid Glass */
  --glass-bg: rgba(22, 22, 22, 0.62);
  --glass-bg-elevated: rgba(14, 14, 14, 0.86);
  --glass-blur: blur(28px) saturate(140%);
  --glass-border: 1px solid rgba(59, 59, 59, 0.14);
  --glass-specular-top: inset 0 1px 0 0 rgba(255, 255, 255, 0.24);
  --glass-shadow: 0 12px 40px rgba(0, 0, 0, 0.65);

  /* Liquid Geometry */
  --radius-pill: 9999px;
  --radius-card: 20px;
  --radius-panel: 24px;
  --radius-badge: 10px;
}
```

### Liquid Glass Rules

1. **Specular Rim Highlights:** Every glass container carries a subtle `1px` translucent border plus an inner top highlight (`--glass-specular-top`) to mimic light refracting off curved glass edges.
2. **Organic Pill & Squircle Shapes:** Primary research/prompt inputs, floating mode pills, and action buttons use generous rounded corners (`20px–24px` for cards/drawers, `9999px` for pills and input bars).
3. **Fluid Spring Motion:** Transitions (drawer slides, pill toggles, card expansions) use crisp cubic-bezier physics (`transition: transform 280ms cubic-bezier(0.22, 1, 0.36, 1), opacity 200ms ease;`).

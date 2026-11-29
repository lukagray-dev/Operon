# UI Preferences & Design System

**Aesthetic Philosophy:** Pure Monochrome (Black & White tonal scale) + Crimson Red for critical/sensitive actions, crafted with **Apple's Liquid Glass** material depth, implemented in zero-framework, static CSS & TypeScript.

## **Color System (Strict Monochrome + Semantic Red)**

Operon strictly avoids decorative colors (no blues, purples, greens, or gradients of hue). Visual hierarchy is achieved solely through **luminance, opacity, blur, and specular edge highlights**, reserving **Red** exclusively for destructive, sensitive, or high-risk agent operations.

### Dark Mode Palette (Always)

* **Canvas Base (`--bg-canvas`):** #000000 (Pure OLED Black)
* **Elevated Surfaces (`--bg-surface-1`):** #0a0a0a
* **Secondary Panels (`--bg-surface-2`):** #141414
* **Interactive Hover / Active Fill (`--bg-hover`):** #191919c2
* **Primary Text (`--text-primary`):** #FFFFFF (Pure White)
* **Secondary Text (`--text-secondary`):** #979797
* **Muted / Metadata Text (`--text-muted`):** #555555
* **Primary Accent / CTA Fill (`--accent-mono`):** #FFFFFF background with #000000 text

### Danger & Sensitive Action Palette (Strict Red)

Used **only** for destructive actions (delete session, revoke keys, clear memory, etc):

* **Danger Primary (`--danger-base`):** #D70015
* **Danger Glass Tint (`--danger-glass`):** rgba(255, 59, 48, 0.14)
* **Danger Specular Border (`--danger-border`):** rgba(255, 59, 48, 0.45)

## **Apple Liquid Glass Material System**

Operon translates Apple's **Liquid Glass** aesthetic into pure, lightweight CSS without runtime shaders or heavy libraries—relying on multi-layered translucency, high-radius squircle geometry, backdrop saturation/blur, and crisp 1px specular rim lighting.

### Core Glass Tokens (CSS Variables)

```css
:root {
  /* Dark Mode Liquid Glass */
  --glass-bg: rgba(22, 22, 22, 0.62);
  --glass-bg-elevated: rgba(34, 34, 34, 0.72);
  --glass-blur: blur(28px) saturate(140%);
  --glass-border: 1px solid rgba(255, 255, 255, 0.14);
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
2. **Organic Pill & Squircle Shapes:** Primary search inputs, floating mode pills, and action buttons use generous rounded corners (`20px–24px` for cards/drawers, `9999px` for pills and search bars).
3. **Fluid Spring Motion:** Transitions (drawer slides, pill toggles, card expansions) use crisp cubic-bezier physics (`transition: transform 280ms cubic-bezier(0.22, 1, 0.36, 1), opacity 200ms ease;`).

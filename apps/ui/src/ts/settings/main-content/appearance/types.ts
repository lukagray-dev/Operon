/**
 * Metadata descriptors for Appearance Settings (`appearance/types.ts`).
 */

import type {
  AssistantFontName,
  CodeBlockThemeId,
  MonoFontName,
  TableThemeId,
  ThinkingOrbStyleId,
  UiFontName,
} from "../../../shared/types.js";

export interface CodeThemeOption {
  id: CodeBlockThemeId;
  label: string;
  sampleLines: string[];
}

export interface TableThemeOption {
  id: TableThemeId;
  label: string;
}

export interface OrbStyleOption {
  id: ThinkingOrbStyleId;
  title: string;
  subtitle: string;
}

export interface FontOption<T extends string> {
  name: T;
  fontFamily: string;
  sampleHeadline: string;
  sampleDesc: string;
}

export const CODE_THEME_OPTIONS: readonly CodeThemeOption[] = [
  {
    id: "github-dark",
    label: "GitHub Dark",
    sampleLines: ["fn main() {", '  println!("Operon");', "}"],
  },
  {
    id: "midnight-oled",
    label: "Midnight OLED",
    sampleLines: ["let s = Engine::new();", "await s.run();", "return Ok(());"],
  },
  {
    id: "tokyo-night",
    label: "Tokyo Night",
    sampleLines: ["import { app }", "app.listen();", "done();"],
  },
  {
    id: "monokai-matrix",
    label: "Monokai Matrix",
    sampleLines: ["const c = load();", "c.start();", "export { c };"],
  },
];

export const TABLE_THEME_OPTIONS: readonly TableThemeOption[] = [
  { id: "github-dark", label: "GitHub Dark" },
  { id: "modern-minimal", label: "Modern Minimal" },
  { id: "zebra-striped", label: "Zebra Striped" },
  { id: "boxed-grid", label: "Boxed Grid" },
];

export const ORB_STYLE_OPTIONS: readonly OrbStyleOption[] = [
  { id: "composing", title: "Composing", subtitle: "Undulating Ribbon" },
  { id: "shaping", title: "Shaping", subtitle: "Morphing Geometry" },
  { id: "working", title: "Working", subtitle: "Planetary Orbits" },
  { id: "connecting", title: "Connecting", subtitle: "Neural Web" },
];

export const ORB_SPEED_OPTIONS: ReadonlyArray<{ value: number; label: string }> = [
  { value: 1.5, label: "1.5x Normal" },
  { value: 3.0, label: "3.0x Fast" },
  { value: 4.5, label: "4.5x Rapid" },
];

export const UI_FONT_OPTIONS: ReadonlyArray<FontOption<UiFontName>> = [
  {
    name: "OpenSans",
    fontFamily: '"Operon OpenSans"',
    sampleHeadline: "Aa Bb 123",
    sampleDesc: "Default Interface Sans",
  },
  {
    name: "Inter",
    fontFamily: '"Operon Inter"',
    sampleHeadline: "Aa Bb 123",
    sampleDesc: "Modern UI Sans",
  },
  {
    name: "Roboto",
    fontFamily: '"Operon Roboto"',
    sampleHeadline: "Aa Bb 123",
    sampleDesc: "Geometric Clean Sans",
  },
];

export const ASSISTANT_FONT_OPTIONS: ReadonlyArray<FontOption<AssistantFontName>> = [
  {
    name: "Literata",
    fontFamily: '"Operon Literata"',
    sampleHeadline: "Aa Bb 123",
    sampleDesc: "Editorial Assistant Prose",
  },
  {
    name: "Lora",
    fontFamily: '"Operon Lora"',
    sampleHeadline: "Aa Bb 123",
    sampleDesc: "Contemporary Reading Serif",
  },
  {
    name: "Merriweather",
    fontFamily: '"Operon Merriweather"',
    sampleHeadline: "Aa Bb 123",
    sampleDesc: "Screen-Optimized Serif",
  },
];

export const MONO_FONT_OPTIONS: ReadonlyArray<FontOption<MonoFontName>> = [
  {
    name: "KodeMono",
    fontFamily: '"Operon KodeMono"',
    sampleHeadline: "0x7F fn()",
    sampleDesc: "Default Monospace",
  },
  {
    name: "JetBrains Mono",
    fontFamily: '"Operon JetBrains Mono"',
    sampleHeadline: "0x7F fn()",
    sampleDesc: "Developer Monospace",
  },
  {
    name: "Fira Code",
    fontFamily: '"Operon Fira Code"',
    sampleHeadline: "0x7F fn()",
    sampleDesc: "Geometric Monospace",
  },
];

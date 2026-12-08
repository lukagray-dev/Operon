/**
 * Type definitions for Operon's 60fps grayscale particle Thinking Orbs.
 */

export interface Dot {
  x: number;
  y: number;
  z: number;
  r: number;
  /** Ink value in [0, 1] (0 = darkest ink on light, mirrored on dark themes). */
  white: number;
  a?: number;
}

export interface Line {
  x1: number;
  y1: number;
  x2: number;
  y2: number;
  /** Ink value, matching `Dot.white`. */
  white: number;
  a?: number;
  w: number;
}

export interface OrbFrame {
  dots: Dot[];
  lines: Line[];
}

export interface ModeOpts {
  [key: string]: number | undefined;
}

export type ModeFrame = (size: number, t: number, opts: ModeOpts) => OrbFrame;

export type OrbState = "composing" | "shaping" | "working" | "connecting";
export type OrbSize = 64 | 20;

export interface ThinkingOrbOptions {
  state?: OrbState;
  size?: number;
  speed?: number;
  dark?: boolean;
}

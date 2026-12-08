/**
 * Ambient TypeScript declarations for `purify.es.mjs` copied into `vendor/`
 * by `scripts/build-assets.mjs`.
 */
import type { Config } from "../../../../../../node_modules/@types/dompurify/index.js";

export interface DOMPurifyStatic {
  readonly isSupported: boolean;
  sanitize(source: string | Node, config?: Config): string;
}

declare const DOMPurify: DOMPurifyStatic;
export default DOMPurify;

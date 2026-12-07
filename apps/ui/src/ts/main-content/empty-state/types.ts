/**
 * TypeScript interfaces and generated-module declaration for the Empty State
 * (`apps/ui/src/ts/main-content/empty-state/types.ts`).
 */

/** Single quote record loaded from `quote.json`. */
export interface EmptyStateQuote {
  id: string;
  title: string;
  body: string;
}

/** Pure view-model governing Empty State visibility and displayed quote copy. */
export interface EmptyStateDisplayModel {
  visible: boolean;
  quote: EmptyStateQuote;
}

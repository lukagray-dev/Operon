/**
 * Shared Google OAuth error formatting & credential payload helpers (`apps/ui/src/ts/shared/authError.ts`).
 *
 * Keeps RPC error parsing, missing-Client-ID detection, and optional per-call
 * `auth.signin` override construction pure and reusable across Left Sidebar,
 * General Settings, and Mobile Remote Cockpit.
 */

/** Optional per-call OAuth Client overrides sent to `auth.signin`. */
export interface GoogleSignInOverrides {
  client_id?: string;
  client_secret?: string;
}

const RPC_PREFIX_RE = /^(?:Error:\s*)?RPC\s+-?\d+:\s*(?:[a-z_ ]+:\s*)?/i;

/** Strips noisy JSON-RPC prefixes (`Error: RPC -32602: validation error:`) for clean UI display. */
export function formatRpcErrorMessage(err: unknown): string {
  const raw = (err instanceof Error ? err.message : String(err ?? "")).trim();
  if (!raw) {
    return "An unexpected error occurred.";
  }
  const stripped = raw.replace(RPC_PREFIX_RE, "").trim();
  return stripped || raw;
}

/** Returns `true` when `err` indicates that no Google OAuth Client ID has been configured yet. */
export function isMissingGoogleClientIdError(err: unknown): boolean {
  const raw = (err instanceof Error ? err.message : String(err ?? "")).toLowerCase();
  return raw.includes("google oauth client id") && raw.includes("not configured");
}

/** Builds clean trimmed `auth.signin` JSON-RPC params without empty keys. */
export function buildGoogleSignInParams(
  overrides?: GoogleSignInOverrides,
): Record<string, string> {
  const params: Record<string, string> = {};
  const clientId = overrides?.client_id?.trim() ?? "";
  const clientSecret = overrides?.client_secret?.trim() ?? "";
  if (clientId) {
    params.client_id = clientId;
  }
  if (clientSecret) {
    params.client_secret = clientSecret;
  }
  return params;
}

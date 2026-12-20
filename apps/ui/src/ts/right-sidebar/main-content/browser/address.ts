import type { AppBrowserConfig } from "../../../shared/types.js";

/** Builds a search URL for a non-URL omnibox query using the configured search engine. */
export function buildSearchQueryUrl(
  query: string,
  browser?: Pick<AppBrowserConfig, "search_engine" | "custom_search_url">,
): string {
  const engine = browser?.search_engine ?? "google";
  if (engine === "duckduckgo") {
    const search = new URL("https://duckduckgo.com/");
    search.searchParams.set("q", query);
    return search.href;
  }
  if (engine === "bing") {
    const search = new URL("https://www.bing.com/search");
    search.searchParams.set("q", query);
    return search.href;
  }
  if (engine === "custom" && browser?.custom_search_url?.includes("{query}")) {
    const raw = browser.custom_search_url.replace("{query}", encodeURIComponent(query));
    const parsed = new URL(raw);
    if (["http:", "https:"].includes(parsed.protocol) && !parsed.username && !parsed.password) {
      return parsed.href;
    }
  }
  const search = new URL("https://www.google.com/search");
  search.searchParams.set("q", query);
  return search.href;
}

/** Apply the same address rules in the empty state and the Browser toolbar. */
export function resolveBrowserAddress(
  input: string,
  browser?: Pick<AppBrowserConfig, "search_engine" | "custom_search_url">,
): string | null {
  const value = input.trim();
  if (!value) return null;

  const local = /^(?:localhost|127\.\d+\.\d+\.\d+|\[::1\])(?=[:/?#]|$)/i;
  const domain = /^(?:[\p{L}\d-]+\.)+[\p{L}\d-]+(?=[:/?#]|$)/iu;
  const looksLikeHost = local.test(value) || domain.test(value);
  if (/^https?:/i.test(value) || (looksLikeHost && !/\s/.test(value))) {
    const parsed = new URL(
      /^https?:/i.test(value) ? value : `${local.test(value) ? "http" : "https"}://${value}`,
    );
    if (!["http:", "https:"].includes(parsed.protocol) || parsed.username || parsed.password) {
      throw new Error("Enter an HTTP or HTTPS address without credentials.");
    }
    return parsed.href;
  }

  if (/^[a-z][\w+.-]*:/i.test(value)) {
    throw new Error("Only HTTP and HTTPS addresses are supported.");
  }

  return buildSearchQueryUrl(value, browser);
}

/** Apply the same address rules in the empty state and the Browser toolbar. */
export function resolveBrowserAddress(input: string): string | null {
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

  const search = new URL("https://www.google.com/search");
  search.searchParams.set("q", value);
  return search.href;
}

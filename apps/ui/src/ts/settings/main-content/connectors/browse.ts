/** Lazy loading and rendering for the public MCP Registry. */

import type { McpConfig, McpMarketplaceSource, McpServerConfig } from "../../../shared/types.js";
import {
  browseMcpCatalogIpc,
  browseMcpMarketplaceIpc,
  type McpCatalogPage,
  type McpCatalogPackage,
  type McpCatalogRemote,
  type McpCatalogServer,
} from "./ipc.js";
import { isRetiredMcpEndpoint, normalizeConnectorId } from "./types.js";

/** Import a concrete public HTTPS endpoint. Leave other listings discoverable. */
export function isImportableRemote(remote: McpCatalogRemote): boolean {
  if (remote.type !== "streamable-http" || /[{}]|%7[bd]/i.test(remote.url)
    || isRetiredMcpEndpoint(remote.url)) return false;
  try {
    const url = new URL(remote.url);
    return url.protocol === "https:" && !url.username && !url.password && !url.hash;
  } catch {
    return false;
  }
}

/** Reopen existing endpoints. Use the full Registry name to avoid publisher collisions. */
export function catalogConnector(
  mcp: McpConfig,
  listing: McpCatalogServer,
  remote: McpCatalogRemote,
): { id: string; config?: McpServerConfig } {
  const existing = Object.entries(mcp.servers).find(([, server]) => server.url === remote.url);
  if (existing) return { id: existing[0] };
  const base = normalizeConnectorId(listing.name.replaceAll("/", "_")) || "registry_connector";
  let id = base;
  for (let suffix = 2; Object.hasOwn(mcp.servers, id); suffix++) id = `${base}_${suffix}`;
  // Use blank placeholders for required headers. The user supplies the values
  // and enables the connector after reviewing its settings.
  const headers = Object.fromEntries(
    remote.headers.filter(({ required }) => required).map(({ name }) => [name, ""]),
  );
  return { id, config: { enabled: false, transport: "http", url: remote.url, headers } };
}

export function renderMcpCatalog(
  container: HTMLElement,
  installed: McpConfig,
  onAdd: (listing: McpCatalogServer, remote: McpCatalogRemote) => Promise<void>,
  marketplace?: McpMarketplaceSource,
  onInstall?: (listing: McpCatalogServer, pkg: McpCatalogPackage) => Promise<void>,
): () => void {
  const view = document.createElement("section");
  view.className = "connector-catalog";
  view.setAttribute("aria-label", marketplace?.source ?? "Official MCP Registry");
  const search = document.createElement("input");
  search.type = "search";
  search.className = "settings-input connector-catalog-search";
  search.placeholder = marketplace ? "Search this marketplace" : "Search the MCP Registry";
  search.setAttribute("aria-label", search.placeholder);
  search.maxLength = 128;

  const list = document.createElement("div");
  list.className = "connector-catalog-list";
  const status = document.createElement("p");
  status.className = "settings-empty-inline";
  status.setAttribute("role", "status");
  const more = document.createElement("button");
  more.type = "button";
  more.className = "settings-btn-secondary connector-catalog-more";
  more.textContent = "Load more";
  more.hidden = true;
  view.append(search, list, status, more);
  container.appendChild(view);

  let generation = 0;
  let cursor: string | undefined;
  let loading = false;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let disposed = false;
  let marketplacePage: Promise<McpCatalogPage> | undefined;
  const names = new Set<string>();
  const seenCursors = new Set<string>();
  const observer =
    typeof IntersectionObserver === "undefined"
      ? null
      : new IntersectionObserver(
          (entries) => {
            if (!view.isConnected) {
              dispose();
            } else if (entries.some((entry) => entry.isIntersecting) && !more.hidden) {
              void load();
            }
          },
          { rootMargin: "160px" },
        );

  function dispose(): void {
    disposed = true;
    clearTimeout(timer);
    observer?.disconnect();
  }

  async function load(): Promise<void> {
    const query = search.value.trim();
    if (
      disposed ||
      loading ||
      !view.isConnected ||
      (!marketplace && query && [...query].length < 3)
    )
      return;
    const requestGeneration = generation;
    loading = true;
    observer?.unobserve(more);
    more.hidden = true;
    status.textContent = "Loading connectors…";
    try {
      let page: McpCatalogPage;
      if (marketplace) {
        // Searches in a Git or local marketplace reuse the loaded snapshot.
        marketplacePage ??= browseMcpMarketplaceIpc(marketplace).catch((error) => {
          marketplacePage = undefined;
          throw error;
        });
        const snapshot = await marketplacePage;
        const needle = query.toLowerCase();
        page = {
          servers: snapshot.servers.filter((entry) =>
            [entry.name, entry.title, entry.description].some((text) =>
              text?.toLowerCase().includes(needle),
            ),
          ),
          next_cursor: null,
        };
      } else {
        page = await browseMcpCatalogIpc(query, cursor);
      }
      if (disposed || generation !== requestGeneration || !view.isConnected) return;
      for (const server of page.servers) {
        if (names.has(server.name)) continue;
        names.add(server.name);
        list.appendChild(createListing(server, installed, onAdd, marketplace, onInstall));
      }
      cursor = page.next_cursor ?? undefined;
      if (cursor && seenCursors.has(cursor)) {
        cursor = undefined;
        status.textContent = "The registry stopped returning new pages.";
        return;
      }
      if (cursor) seenCursors.add(cursor);
      status.textContent = names.size || cursor ? "" : "No connectors found.";
      more.textContent = "Load more";
      more.hidden = !cursor;
      if (cursor) observer?.observe(more);
    } catch (error) {
      if (disposed || generation !== requestGeneration || !view.isConnected) return;
      status.textContent = marketplace
        ? error instanceof Error
          ? error.message
          : "Couldn’t load this marketplace."
        : "Couldn’t load the MCP Registry.";
      more.textContent = "Retry";
      more.hidden = false;
    } finally {
      if (generation === requestGeneration) loading = false;
    }
  }

  more.onclick = () => {
    void load();
  };
  search.oninput = () => {
    generation++;
    clearTimeout(timer);
    observer?.unobserve(more);
    cursor = undefined;
    loading = false;
    names.clear();
    seenCursors.clear();
    more.hidden = true;
    list.replaceChildren();
    const query = search.value.trim();
    if (!marketplace && query && [...query].length < 3) {
      status.textContent = "Type at least 3 characters to search.";
      return;
    }
    status.textContent = "";
    timer = setTimeout(() => {
      void load();
    }, 280);
  };
  void load();
  return dispose;
}

function createListing(
  listing: McpCatalogServer,
  installed: McpConfig,
  onAdd: (listing: McpCatalogServer, remote: McpCatalogRemote) => Promise<void>,
  marketplace?: McpMarketplaceSource,
  onInstall?: (listing: McpCatalogServer, pkg: McpCatalogPackage) => Promise<void>,
): HTMLElement {
  const card = document.createElement("article");
  card.className = "connector-catalog-card";
  const title = document.createElement("h3");
  title.textContent = listing.title || listing.name;
  const id = document.createElement("p");
  id.className = "connector-catalog-id";
  id.textContent = listing.name;
  const description = document.createElement("p");
  description.textContent = listing.description;
  card.append(title, id, description);

  const remotes = listing.remotes.filter(isImportableRemote);
  const hasRetiredEndpoint = listing.remotes.some((remote) => isRetiredMcpEndpoint(remote.url));
  if (hasRetiredEndpoint) {
    // Keep the listing and its package options visible. Live alternatives
    // can still be selected even when another endpoint has been retired.
    const retiredNote = document.createElement("p");
    retiredNote.className = "connector-catalog-id";
    retiredNote.textContent = remotes.length
      ? "A Smithery endpoint for this connector has been retired."
      : "This Smithery endpoint has been retired.";
    card.append(retiredNote);
  }
  const setup = document.createElement("p");
  setup.className = "connector-catalog-id";
  card.append(setup);
  const git = listing.external_git;
  if (marketplace && git) {
    setup.textContent = git;
    const inspect = document.createElement("button");
    inspect.type = "button";
    inspect.className = "settings-btn-secondary";
    inspect.textContent = "Find connectors";
    inspect.onclick = async () => {
      inspect.disabled = true;
      inspect.textContent = "Loading…";
      try {
        const { servers } = await browseMcpMarketplaceIpc(marketplace, { name: listing.name, url: git });
        const resolved = servers[0];
        if (!resolved) throw new Error("This plugin is no longer available.");
        const replacement = createListing(resolved, installed, onAdd);
        card.replaceWith(replacement);
        replacement.querySelector("button")?.focus();
      } catch (error) {
        setup.textContent = error instanceof Error ? error.message : "Couldn’t read the plugin repository.";
        inspect.disabled = false;
        inspect.textContent = "Retry";
      }
    };
    card.append(inspect);
    return card;
  }
  if (onInstall) {
    for (const pkg of listing.packages.filter((pkg) => pkg.installable && pkg.version)) {
      const install = document.createElement("button");
      install.type = "button";
      install.className = "settings-btn-secondary";
      const label = `Install ${pkg.identifier}@${pkg.version}`;
      install.textContent = label;
      install.onclick = async () => {
        install.disabled = true;
        install.textContent = "Installing…";
        try {
          await onInstall(listing, pkg);
        } catch (error) {
          setup.textContent = error instanceof Error ? error.message : "Couldn’t install this package.";
        } finally {
          install.textContent = label;
          install.disabled = false;
        }
      };
      card.append(install);
    }
  }
  if (!remotes.length) {
    setup.textContent = listing.packages.length
      ? `Local package: ${listing.packages.map((pkg) => pkg.identifier).join(", ")}`
      : (listing.setup ?? (hasRetiredEndpoint ? "" : "Manual setup required"));
    return card;
  }

  const action = document.createElement("button");
  action.type = "button";
  action.className = "settings-btn-secondary";
  let selected = remotes[0]!;
  function updateAction(): void {
    const headers = selected.headers.filter(({ required }) => required).map(({ name }) => name);
    setup.textContent = headers.length
      ? `Required headers: ${headers.join(", ")}`
      : "Streamable HTTP";
    action.textContent = catalogConnector(installed, listing, selected).config
      ? "Add"
      : "Configure";
  }
  if (remotes.length > 1) {
    const endpoints = document.createElement("select");
    endpoints.className = "settings-input connector-catalog-endpoints";
    endpoints.setAttribute("aria-label", `Endpoint for ${listing.title || listing.name}`);
    remotes.forEach((remote, index) => endpoints.add(new Option(remote.url, String(index))));
    endpoints.onchange = () => {
      selected = remotes[endpoints.selectedIndex]!;
      updateAction();
    };
    card.appendChild(endpoints);
  }
  updateAction();
  action.onclick = async () => {
    action.disabled = true;
    try {
      await onAdd(listing, selected);
    } catch {
      setup.textContent = "Couldn’t save this connector. Try again.";
      action.disabled = false;
    }
  };
  card.appendChild(action);
  return card;
}

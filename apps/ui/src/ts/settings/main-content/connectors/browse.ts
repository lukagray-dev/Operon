/** Lazy loading and rendering for the public MCP Registry. */

import type {
  McpConfig,
  McpMarketplaceSource,
  McpPresentation,
  McpServerConfig,
} from "../../../shared/types.js";
import {
  browseMcpCatalogIpc,
  browseMcpMarketplaceIpc,
  type McpCatalogPage,
  type McpCatalogPackage,
  type McpCatalogRemote,
  type McpCatalogServer,
} from "./ipc.js";
import { isRetiredMcpEndpoint, normalizeConnectorId } from "./types.js";
import { connectorStatus, connectorTitle, createConnectorRow } from "./overview.js";

/** Built-in O-Hub filtered Registry v0.1 manifest hosted on GitHub Pages. */
export const OHUB_REGISTRY_URL = "https://lukagray-dev.github.io/O-Hub/v0.1/meta.json";

/** Built-in O-Hub Git marketplace used to resolve/install skill & plugin repos. */
export const OHUB_MARKETPLACE_SOURCE: McpMarketplaceSource = {
  source: "lukagray-dev/O-Hub",
  kind: "git",
};

/** Built-in upstream Official MCP Registry v0.1 API endpoint. */
export const OFFICIAL_REGISTRY_URL = "https://registry.modelcontextprotocol.io/v0.1/servers";

export function isStaticRegistryUrl(raw?: string): boolean {
  if (!raw) return false;
  try {
    const path = new URL(raw).pathname;
    return path.endsWith("/meta.json") || path === "/meta.json";
  } catch {
    return false;
  }
}

export function registrySourceLabel(registryUrl?: string): string {
  const trimmed = registryUrl?.trim();
  if (!trimmed || trimmed === OHUB_REGISTRY_URL) return "O-Hub";
  if (trimmed === OFFICIAL_REGISTRY_URL) return "Official MCP Registry";
  try {
    return new URL(trimmed).host;
  } catch {
    return "Custom Registry";
  }
}

export function catalogPresentation(
  listing: McpCatalogServer,
  sourceLabel?: string,
): McpPresentation {
  return {
    title: connectorTitle(listing.name, { title: listing.title ?? undefined }),
    description: listing.description,
    source: listing.marketplace ?? sourceLabel ?? "O-Hub",
    version: listing.version,
    website: listing.website,
    repository: listing.repository?.url,
    icon: listing.icon,
  };
}

/** Import a concrete public HTTPS endpoint. Leave other listings discoverable. */
export function isImportableRemote(remote: McpCatalogRemote): boolean {
  if (
    remote.type !== "streamable-http" ||
    /[{}]|%7[bd]/i.test(remote.url) ||
    isRetiredMcpEndpoint(remote.url)
  )
    return false;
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
  sourceLabel?: string,
): { id: string; config?: McpServerConfig } {
  const existing = Object.entries(mcp.servers).find(([, server]) => server.url === remote.url);
  if (existing) {
    const [id, config] = existing;
    // Fill in metadata for connectors installed before the overview existed.
    if (config.presentation) {
      if (!config.presentation.icon && listing.icon) {
        return {
          id,
          config: { ...config, presentation: { ...config.presentation, icon: listing.icon } },
        };
      }
      return { id };
    }
    return {
      id,
      config: { ...config, presentation: catalogPresentation(listing, sourceLabel) },
    };
  }
  const base = normalizeConnectorId(listing.name.replaceAll("/", "_")) || "registry_connector";
  let id = base;
  for (let suffix = 2; Object.hasOwn(mcp.servers, id); suffix++) id = `${base}_${suffix}`;
  // Use blank placeholders for required headers. The user supplies the values
  // and enables the connector after reviewing its settings.
  const headers = Object.fromEntries(
    remote.headers.filter(({ required }) => required).map(({ name }) => [name, ""]),
  );
  return {
    id,
    config: {
      enabled: false,
      transport: "http",
      url: remote.url,
      headers,
      presentation: catalogPresentation(listing, sourceLabel),
    },
  };
}

export function renderMcpCatalog(
  container: HTMLElement,
  search: HTMLInputElement,
  installed: McpConfig,
  onOpen: (listing: McpCatalogServer, trigger: HTMLButtonElement) => void,
  marketplace?: McpMarketplaceSource,
  registryUrl?: string,
): () => void {
  const activeRegistry = marketplace ? undefined : (registryUrl ?? OHUB_REGISTRY_URL);
  const label = marketplace?.source ?? registrySourceLabel(activeRegistry);
  const requiresThreeChars = !marketplace && !isStaticRegistryUrl(activeRegistry);
  const view = document.createElement("section");
  view.className = "connector-catalog";
  view.setAttribute("aria-label", label);
  const list = document.createElement("div");
  list.className = "settings-directory";
  const status = document.createElement("p");
  status.className = "settings-empty-inline";
  status.setAttribute("role", "status");
  const more = document.createElement("button");
  more.type = "button";
  more.className = "settings-btn-secondary connector-catalog-more";
  more.textContent = "Load more";
  more.hidden = true;
  view.append(list, status, more);
  container.appendChild(view);

  let generation = 0;
  let cursor: string | undefined;
  let loading = false;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let disposed = false;
  let marketplacePage: Promise<McpCatalogPage> | undefined;
  const names = new Set<string>();
  const seenCursors = new Set<string>();
  const installedUrls = new Set(Object.values(installed.servers).map((server) => server.url));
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
    search.oninput = null;
    observer?.disconnect();
  }

  async function load(): Promise<void> {
    const query = search.value.trim();
    if (
      disposed ||
      loading ||
      !view.isConnected ||
      (requiresThreeChars && query && [...query].length < 3)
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
        page = await browseMcpCatalogIpc(query, cursor, activeRegistry);
      }
      if (disposed || generation !== requestGeneration || !view.isConnected) return;
      for (const server of page.servers) {
        if (names.has(server.name)) continue;
        names.add(server.name);
        const title = catalogPresentation(server, label).title ?? server.name;
        const alreadyInstalled = server.remotes.some((remote) => installedUrls.has(remote.url));
        const retired =
          server.remotes.some((remote) => isRetiredMcpEndpoint(remote.url)) &&
          !server.remotes.some(isImportableRemote);
        const healthBadge =
          server.health === "skills"
            ? "Skills"
            : server.health === "healthy"
              ? "Verified"
              : server.health === "auth_required"
                ? "Sign-in required"
                : "";
        const badge = retired ? "Retired endpoint" : alreadyInstalled ? "Installed" : healthBadge;
        const subtitle = server.description.trim() || server.setup || server.name;
        list.append(
          createConnectorRow(
            title,
            subtitle,
            (trigger) => onOpen(server, trigger),
            badge ? [connectorStatus(badge)] : [],
            server.icon,
          ),
        );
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
        : `Couldn’t load ${label}.`;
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
    if (requiresThreeChars && query && [...query].length < 3) {
      status.textContent = "Type at least 3 characters to search.";
      return;
    }
    status.textContent = "";
    timer = setTimeout(() => {
      void load();
    }, 280);
  };
  if (requiresThreeChars && search.value.trim() && [...search.value.trim()].length < 3) {
    status.textContent = "Type at least 3 characters to search.";
  } else {
    void load();
  }
  return dispose;
}

export function renderCatalogSetup(
  listing: McpCatalogServer,
  installed: McpConfig,
  onAdd: (listing: McpCatalogServer, remote: McpCatalogRemote) => Promise<void>,
  marketplace?: McpMarketplaceSource,
  onInstall?: (listing: McpCatalogServer, pkg: McpCatalogPackage) => Promise<void>,
  onResolved?: (listing: McpCatalogServer) => void,
  onInstallMarketplace?: (listing: McpCatalogServer) => Promise<void>,
): HTMLElement {
  const card = document.createElement("section");
  card.className = "connector-catalog-setup settings-card";
  const title = document.createElement("h3");
  title.textContent = "Setup";
  card.append(title);

  if (listing.skills?.length) {
    const skillsHeading = document.createElement("p");
    skillsHeading.className = "connector-catalog-id";
    skillsHeading.textContent = `Includes ${listing.skills.length} skill${listing.skills.length === 1 ? "" : "s"}: ${listing.skills.map((skill) => skill.name).join(", ")}`;
    card.append(skillsHeading);
  }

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
  if (marketplace && git && onResolved) {
    setup.textContent = git;
    const inspect = document.createElement("button");
    inspect.type = "button";
    inspect.className = "settings-btn-secondary";
    inspect.textContent = "Find connectors";
    inspect.onclick = async () => {
      inspect.disabled = true;
      inspect.textContent = "Loading…";
      try {
        const { servers } = await browseMcpMarketplaceIpc(marketplace, {
          name: listing.name,
          url: git,
        });
        const resolved = servers[0];
        if (!resolved) throw new Error("This plugin is no longer available.");
        if (card.isConnected) onResolved(resolved);
      } catch (error) {
        setup.textContent =
          error instanceof Error ? error.message : "Couldn’t read the plugin repository.";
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
          setup.textContent =
            error instanceof Error ? error.message : "Couldn’t install this package.";
        } finally {
          install.textContent = label;
          install.disabled = false;
        }
      };
      card.append(install);
    }
  }
  if (!remotes.length) {
    if (marketplace && listing.skills?.length && onInstallMarketplace) {
      setup.textContent = "Skills-only plugin";
      const installBtn = document.createElement("button");
      installBtn.type = "button";
      installBtn.className = "settings-btn-secondary";
      installBtn.textContent = "Install Skills";
      installBtn.onclick = async () => {
        installBtn.disabled = true;
        installBtn.textContent = "Installing…";
        try {
          await onInstallMarketplace(listing);
        } catch (error) {
          setup.textContent =
            error instanceof Error ? error.message : "Couldn’t install plugin skills.";
          installBtn.disabled = false;
          installBtn.textContent = "Install Skills";
        }
      };
      card.append(installBtn);
      return card;
    }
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
    action.textContent = !Object.values(installed.servers).some(
      (server) => server.url === selected.url,
    )
      ? "Add Connector"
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
      if (marketplace && listing.skills?.length && onInstallMarketplace) {
        await onInstallMarketplace(listing);
      } else {
        await onAdd(listing, selected);
      }
    } catch (error) {
      setup.textContent =
        error instanceof Error ? error.message : "Couldn’t save this connector. Try again.";
      action.disabled = false;
    }
  };
  card.appendChild(action);
  return card;
}

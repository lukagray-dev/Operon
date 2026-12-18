/**
 * Models & Providers Settings Panel (`apps/ui/src/ts/settings/main-content/models/models.ts`).
 *
 * Manages:
 * - Mode Default Provider/Model selection (`profile.defaults`: Research vs Work)
 * - BYOK Providers list view (13 providers with bundled SVG icons & status badges)
 * - Provider Setup view (API Base URL, masked API key with reveal toggle, live
 *   `provider.discover`, capability tags, and `settings.save_profile`).
 */

import { appState } from "../../../shared/state.js";
import type {
  HostKind,
  ModelCatalogEntry,
  ProfileConfig,
  ProviderInfo,
  SettingsBundle,
} from "../../../shared/types.js";
import {
  createSettingsCard,
  createSettingsPageHeading,
  createSettingsRow,
  createSettingsSearch,
  createTextField,
  createToggleSwitch,
} from "../../dom.js";
import { settingsState } from "../../state.js";
import {
  discoverProviderModelsIpc,
  fetchModelMetadataIpc,
  listProvidersIpc,
  persistModelsProfileIpc,
} from "./ipc.js";
import { SUPPORTED_PROVIDERS, type ProviderMetadata } from "./types.js";

let editingProviderId: string | null = null;
let discoveredModelsCache: ModelCatalogEntry[] = [];
let discoveryInFlight = false;
let modelFilterQuery = "";
let autoDiscoverTimer: ReturnType<typeof setTimeout> | null = null;

function formatContextWindow(tokens: number): string {
  if (tokens >= 1000000) {
    return `${(tokens / 1000000).toFixed(tokens % 1000000 === 0 ? 0 : 1)}M`;
  }
  return `${Math.round(tokens / 1000)}K`;
}

function getProviderMeta(providerId: string): ProviderMetadata {
  return (
    SUPPORTED_PROVIDERS.find((p) => p.id === providerId) ?? {
      id: providerId,
      label: providerId,
      iconClass: "icon-provider-custom",
      defaultBaseUrl: "",
      requiresKey: true,
    }
  );
}

/** Returns whether the provider setup subview is currently open. */
export function isModelsSubViewOpen(): boolean {
  return editingProviderId !== null;
}

/** Resets sub-view navigation back to the providers list when leaving the tab. */
export function resetModelsSubView(): void {
  editingProviderId = null;
  modelFilterQuery = "";
  if (autoDiscoverTimer) {
    clearTimeout(autoDiscoverTimer);
    autoDiscoverTimer = null;
  }
}

/** Renders the Models & Providers panel into `container`. */
export function renderModelsPanel(
  container: HTMLElement,
  bundle: SettingsBundle,
  host: HostKind,
): void {
  container.replaceChildren();

  const profile: ProfileConfig = structuredClone(bundle.profile_redacted);

  const saveProfileAndSync = async () => {
    try {
      const res = await persistModelsProfileIpc(profile);
      const current = settingsState.getBundle();
      if (current) {
        settingsState.setBundle({ ...current, profile_redacted: res.profile_redacted });
      }
      const catalogRes = await listProvidersIpc();
      syncAppStateDefaults(profile, catalogRes.providers);
    } catch (err) {
      console.warn("[ModelsSettings] Failed to save profile.json:", err);
    }
  };

  if (editingProviderId !== null) {
    renderProviderSetupView(container, profile, editingProviderId, host, saveProfileAndSync);
    return;
  }

  container.append(createSettingsPageHeading("Models"));
  // ── Mode Default Selections (`profile.defaults`) ───────────────────────────
  const { card: defaultsCard, appendDivider: appendDefDiv } = createSettingsCard("Mode Defaults");

  const buildDefaultSelectorRow = (mode: "research" | "work", title: string, desc: string) => {
    const select = document.createElement("select");
    select.className = "settings-select";
    select.setAttribute("aria-label", title);

    const currentProvider =
      mode === "research" ? profile.defaults.research_provider : profile.defaults.work_provider;
    const currentModel =
      mode === "research" ? profile.defaults.research_model : profile.defaults.work_model;
    const currentComposite = `${currentProvider}::${currentModel}`;

    for (const meta of SUPPORTED_PROVIDERS) {
      const cfg = profile.providers[meta.id];
      const isEnabled = cfg?.enabled ?? false;
      const models =
        discoveredModelsCache.length > 0 && editingProviderId === meta.id
          ? discoveredModelsCache
          : [];
      void models;
      if (!isEnabled && meta.id !== currentProvider) {
        continue;
      }
      const optGroup = document.createElement("optgroup");
      optGroup.label = meta.label;
      // Populate with known default model or current configured selection; live refresh below updates full catalog.
      const fallbackId = meta.id === currentProvider ? currentModel : `${meta.id}-default`;
      const opt = document.createElement("option");
      opt.value = `${meta.id}::${fallbackId}`;
      opt.textContent = fallbackId;
      optGroup.appendChild(opt);
      select.appendChild(optGroup);
    }

    select.value = currentComposite;

    // Hydrate complete catalog from `provider.list` asynchronously so all enabled models appear cleanly.
    void listProvidersIpc()
      .then((res) => {
        select.replaceChildren();
        for (const prov of res.providers) {
          if (!prov.configured && prov.id !== currentProvider) {
            continue;
          }
          const group = document.createElement("optgroup");
          group.label = prov.label;
          for (const m of prov.models) {
            const opt = document.createElement("option");
            opt.value = `${prov.id}::${m.id}`;
            opt.textContent = `${m.label} (${formatContextWindow(m.context_window)})`;
            group.appendChild(opt);
          }
          select.appendChild(group);
        }
        select.value = currentComposite;
      })
      .catch(() => {});

    select.addEventListener("change", () => {
      const [provId, modelId] = select.value.split("::");
      if (!provId || !modelId) {
        return;
      }
      if (mode === "research") {
        profile.defaults.research_provider = provId;
        profile.defaults.research_model = modelId;
      } else {
        profile.defaults.work_provider = provId;
        profile.defaults.work_model = modelId;
      }
      void saveProfileAndSync();
    });

    return createSettingsRow({ title, description: desc, control: select });
  };

  defaultsCard.appendChild(
    buildDefaultSelectorRow(
      "research",
      "AI Research Default",
      "Default provider and model used for grounded web research threads",
    ),
  );
  appendDefDiv();
  defaultsCard.appendChild(
    buildDefaultSelectorRow(
      "work",
      "Operon Work Default",
      "Default provider and model used for autonomous Work sessions",
    ),
  );
  container.appendChild(defaultsCard);

  // ── Providers List ─────────────────────────────────────────────────────────
  const listWrap = document.createElement("div");
  listWrap.className = "settings-directory";
  const providersHeading = document.createElement("h2");
  providersHeading.className = "settings-section-heading";
  providersHeading.textContent = "Providers";
  container.append(providersHeading);

  for (const meta of SUPPORTED_PROVIDERS) {
    const entry = profile.providers[meta.id] ?? {
      api_key: "",
      base_url: meta.defaultBaseUrl,
      enabled: false,
    };
    const isConfigured = entry.enabled && (!meta.requiresKey || entry.api_key.trim().length > 0);
    const isResearchDefault = profile.defaults.research_provider === meta.id;
    const isWorkDefault = profile.defaults.work_provider === meta.id;

    const card = document.createElement("button");
    card.type = "button";
    card.className = "settings-directory-row";

    const iconWrap = document.createElement("div");
    iconWrap.className = "settings-directory-identity";
    const iconEl = document.createElement("span");
    iconEl.className = `provider-icon ${meta.iconClass}`;
    iconEl.setAttribute("aria-hidden", "true");
    iconWrap.appendChild(iconEl);

    const info = document.createElement("div");
    info.className = "settings-directory-text";

    const label = document.createElement("div");
    label.className = "settings-directory-title";
    label.textContent = meta.label;

    const sub = document.createElement("div");
    sub.className = "provider-subinfo";

    const status = document.createElement("span");
    status.className = `provider-status ${isConfigured ? "is-configured" : ""}`;
    status.textContent = isConfigured
      ? "Enabled"
      : entry.api_key.trim()
        ? "Disabled"
        : "Not configured";
    sub.appendChild(status);

    if (isResearchDefault || isWorkDefault) {
      const dot = document.createElement("span");
      dot.className = "provider-dot";
      dot.setAttribute("aria-hidden", "true");
      sub.appendChild(dot);

      const roleText = document.createElement("span");
      roleText.className = "provider-default-roles";
      const labels: string[] = [];
      if (isResearchDefault) labels.push("Research");
      if (isWorkDefault) labels.push("Work");
      roleText.textContent = labels.join(" • ");
      roleText.setAttribute("aria-label", `Default for ${labels.join(" and ")}`);
      sub.appendChild(roleText);
    }

    info.appendChild(label);
    info.appendChild(sub);

    const action = document.createElement("div");
    action.className = "settings-directory-trailing";
    const chev = document.createElement("span");
    chev.className = "ui-icon icon-settings-chevron-right settings-directory-chevron";
    chev.setAttribute("aria-hidden", "true");
    action.appendChild(chev);

    card.appendChild(iconWrap);
    card.appendChild(info);
    card.appendChild(action);

    card.addEventListener("click", () => {
      editingProviderId = meta.id;
      discoveredModelsCache = [];
      modelFilterQuery = "";
      renderModelsPanel(container, settingsState.getBundle() ?? bundle, host);
    });

    listWrap.appendChild(card);
  }

  container.appendChild(listWrap);
}

function renderProviderSetupView(
  container: HTMLElement,
  profile: ProfileConfig,
  providerId: string,
  host: HostKind,
  saveProfileAndSync: () => Promise<void>,
): void {
  const meta = getProviderMeta(providerId);
  if (!profile.providers[providerId]) {
    profile.providers[providerId] = {
      api_key: "",
      base_url: meta.defaultBaseUrl,
      enabled: false,
    };
  }
  const entry = profile.providers[providerId];

  // The overview identifies the provider before the editable setup.
  const navBar = document.createElement("div");
  navBar.className = "settings-subview-nav";

  const backBtn = document.createElement("button");
  backBtn.type = "button";
  backBtn.className = "settings-back-btn";
  const backIcon = document.createElement("span");
  backIcon.className = "ui-icon icon-settings-chevron-left";
  backIcon.setAttribute("aria-hidden", "true");
  const backLabel = document.createElement("span");
  backLabel.textContent = "Models";
  backBtn.appendChild(backIcon);
  backBtn.appendChild(backLabel);
  backBtn.addEventListener("click", () => {
    editingProviderId = null;
    const latest = settingsState.getBundle();
    if (latest) {
      renderModelsPanel(container, latest, host);
    }
  });

  const overview = document.createElement("section");
  overview.className = "settings-overview";
  const titleWrap = document.createElement("div");
  titleWrap.className = "settings-overview-header";
  const iconTile = document.createElement("span");
  iconTile.className = "settings-directory-identity";
  const provIcon = document.createElement("span");
  provIcon.className = `provider-icon ${meta.iconClass}`;
  provIcon.setAttribute("aria-hidden", "true");
  const titleEl = document.createElement("h1");
  titleEl.textContent = meta.label;
  const title = document.createElement("div");
  title.className = "settings-overview-identity";
  title.append(titleEl);
  iconTile.append(provIcon);
  const enable = document.createElement("div");
  enable.className = "provider-enable";
  const enableText = document.createElement("span");
  enableText.textContent = "Enable Provider";
  const enableToggle = createToggleSwitch({
    checked: entry.enabled,
    ariaLabel: `Enable ${meta.label}`,
    onChange: (checked) => {
      entry.enabled = checked;
    },
  });
  enableText.addEventListener("click", () => enableToggle.click());
  enable.append(enableText, enableToggle);
  titleWrap.append(iconTile, title, enable);
  overview.append(titleWrap);

  navBar.appendChild(backBtn);
  container.append(navBar, overview);

  const { card, appendDivider } = createSettingsCard("Setup");

  const baseUrlField = createTextField({
    value: entry.base_url || meta.defaultBaseUrl,
    placeholder: meta.defaultBaseUrl || "https://api.example.com/v1",
    mono: true,
    ariaLabel: "API Base URL",
    onInput: (val) => {
      entry.base_url = val.trim();
    },
  });
  card.appendChild(
    createSettingsRow({
      title: "API Base URL",
      description: "Endpoint URL for the provider REST API",
      control: baseUrlField.wrapper,
    }),
  );

  appendDivider();
  const apiKeyField = createTextField({
    value: entry.api_key,
    placeholder: meta.requiresKey ? "Paste API key..." : "Optional for local endpoint",
    secret: true,
    mono: true,
    ariaLabel: "API Key",
    onInput: (val) => {
      entry.api_key = val.trim();
      scheduleAutoDiscovery();
    },
  });
  card.appendChild(
    createSettingsRow({
      title: "API Key",
      description: "Stored in ~/.operon/config/profile.json and synced via Drive appDataFolder",
      control: apiKeyField.wrapper,
    }),
  );

  appendDivider();

  // Discovered Models Section
  const modelsBoxWrap = document.createElement("div");
  modelsBoxWrap.className = "models-discovery-column";

  const { wrapper: filterSearch, input: filterInput } = createSettingsSearch(
    "Search discovered models",
    modelFilterQuery,
  );

  const listContainer = document.createElement("div");
  listContainer.className = "models-discovered-box";

  const renderModelEntries = () => {
    listContainer.replaceChildren();
    const q = modelFilterQuery.trim().toLowerCase();
    const filtered = discoveredModelsCache.filter(
      (m) => !q || m.label.toLowerCase().includes(q) || m.id.toLowerCase().includes(q),
    );

    if (discoveryInFlight) {
      const loading = document.createElement("div");
      loading.className = "models-empty-box";
      loading.textContent = "Discovering models from provider endpoint...";
      listContainer.appendChild(loading);
      return;
    }

    if (filtered.length === 0) {
      const empty = document.createElement("div");
      empty.className = "models-empty-box";
      empty.textContent =
        discoveredModelsCache.length === 0
          ? 'Click "Discover Models" to inspect available models and capabilities.'
          : `No models matching "${modelFilterQuery}".`;
      listContainer.appendChild(empty);
      return;
    }

    for (const m of filtered) {
      const row = document.createElement("div");
      row.className = "model-discovered-row";

      const metaLeft = document.createElement("div");
      metaLeft.className = "model-discovered-meta";
      const nameEl = document.createElement("div");
      nameEl.className = "model-discovered-name";
      nameEl.textContent = m.label;
      const idEl = document.createElement("div");
      idEl.className = "model-discovered-id";
      idEl.textContent = `${m.id} · ${formatContextWindow(m.context_window)} ctx`;
      metaLeft.appendChild(nameEl);
      metaLeft.appendChild(idEl);

      const badges = document.createElement("div");
      badges.className = "model-discovered-badges";

      if (m.supports_vision) {
        const b = document.createElement("span");
        b.className = "model-cap-badge";
        b.textContent = "Vision";
        badges.appendChild(b);
      }
      if (m.supports_reasoning) {
        const b = document.createElement("span");
        b.className = "model-cap-badge";
        b.textContent = "Reasoning";
        badges.appendChild(b);
      }

      const setResBtn = document.createElement("button");
      setResBtn.type = "button";
      const isRes =
        profile.defaults.research_provider === providerId &&
        profile.defaults.research_model === m.id;
      setResBtn.className = `model-default-btn ${isRes ? "is-active" : ""}`;
      if (isRes) {
        const checkIcon = document.createElement("span");
        checkIcon.className = "ui-icon icon-model-check";
        checkIcon.setAttribute("aria-hidden", "true");
        const label = document.createElement("span");
        label.textContent = "Research";
        setResBtn.appendChild(checkIcon);
        setResBtn.appendChild(label);
      } else {
        setResBtn.textContent = "Set Research";
      }
      setResBtn.addEventListener("click", () => {
        profile.defaults.research_provider = providerId;
        profile.defaults.research_model = m.id;
        renderModelEntries();
        void refreshSelectedModelMetadata("research", m);
      });

      const setWorkBtn = document.createElement("button");
      setWorkBtn.type = "button";
      const isWork =
        profile.defaults.work_provider === providerId && profile.defaults.work_model === m.id;
      setWorkBtn.className = `model-default-btn ${isWork ? "is-active" : ""}`;
      if (isWork) {
        const checkIcon = document.createElement("span");
        checkIcon.className = "ui-icon icon-model-check";
        checkIcon.setAttribute("aria-hidden", "true");
        const label = document.createElement("span");
        label.textContent = "Work";
        setWorkBtn.appendChild(checkIcon);
        setWorkBtn.appendChild(label);
      } else {
        setWorkBtn.textContent = "Set Work";
      }
      setWorkBtn.addEventListener("click", () => {
        profile.defaults.work_provider = providerId;
        profile.defaults.work_model = m.id;
        renderModelEntries();
        void refreshSelectedModelMetadata("work", m);
      });

      badges.appendChild(setResBtn);
      badges.appendChild(setWorkBtn);

      row.appendChild(metaLeft);
      row.appendChild(badges);
      listContainer.appendChild(row);
    }
  };

  filterInput.addEventListener("input", () => {
    modelFilterQuery = filterInput.value;
    renderModelEntries();
  });

  modelsBoxWrap.appendChild(filterSearch);
  modelsBoxWrap.appendChild(listContainer);

  card.appendChild(
    createSettingsRow({
      title: "Available Models",
      description: "Live catalog discovered via /models endpoint",
      control: modelsBoxWrap,
      alignStart: true,
    }),
  );

  appendDivider();

  // Actions Row
  const actionsRow = document.createElement("div");
  actionsRow.className = "settings-form-actions";

  const discoverBtn = document.createElement("button");
  discoverBtn.type = "button";
  discoverBtn.className = "settings-btn-secondary";
  const refreshIcon = document.createElement("span");
  refreshIcon.className = "ui-icon icon-settings-refresh";
  refreshIcon.setAttribute("aria-hidden", "true");
  const discoverLabel = document.createElement("span");
  discoverLabel.textContent = "Discover Models";
  discoverBtn.appendChild(refreshIcon);
  discoverBtn.appendChild(discoverLabel);

  const runDiscovery = async () => {
    discoveryInFlight = true;
    discoverBtn.disabled = true;
    renderModelEntries();
    try {
      const res = await discoverProviderModelsIpc(providerId, entry.base_url, entry.api_key);
      discoveredModelsCache = res.models;
    } catch (err) {
      console.warn("[ModelsSettings] provider.discover failed:", err);
      discoveredModelsCache = [];
    } finally {
      discoveryInFlight = false;
      discoverBtn.disabled = false;
      renderModelEntries();
    }
  };

  function scheduleAutoDiscovery(): void {
    if (autoDiscoverTimer) {
      clearTimeout(autoDiscoverTimer);
      autoDiscoverTimer = null;
    }
    const rawKey = entry.api_key.trim();
    if (meta.requiresKey && (rawKey.length < 4 || rawKey.includes("••••"))) {
      return;
    }
    autoDiscoverTimer = setTimeout(() => {
      autoDiscoverTimer = null;
      if (editingProviderId === providerId) {
        void runDiscovery();
      }
    }, 400);
  }

  async function refreshSelectedModelMetadata(
    mode: "research" | "work",
    modelEntry: ModelCatalogEntry,
  ): Promise<void> {
    try {
      const metaRes = await fetchModelMetadataIpc(
        providerId,
        modelEntry.id,
        entry.base_url,
        entry.api_key,
      );
      modelEntry.context_window = metaRes.context_window;
      modelEntry.supports_vision = metaRes.supports_vision;
      modelEntry.supports_reasoning = metaRes.supports_reasoning;
      appState.setSelectedModel(mode, {
        provider: providerId,
        model: modelEntry.id,
        modelLabel: modelEntry.label,
        reasoning: appState.getSelectedModel(mode).reasoning,
        contextWindowLimit: metaRes.context_window,
      });
      if (editingProviderId === providerId) {
        renderModelEntries();
      }
    } catch (err) {
      console.warn("[ModelsSettings] provider.model_metadata failed:", err);
    }
  }

  discoverBtn.addEventListener("click", () => {
    void runDiscovery();
  });

  const saveBtn = document.createElement("button");
  saveBtn.type = "button";
  saveBtn.className = "settings-btn-primary";
  saveBtn.textContent = "Save Provider";
  saveBtn.addEventListener("click", () => {
    void saveProfileAndSync().then(() => {
      editingProviderId = null;
      const latest = settingsState.getBundle();
      if (latest) {
        renderModelsPanel(container, latest, host);
      }
    });
  });

  actionsRow.appendChild(discoverBtn);
  actionsRow.appendChild(saveBtn);
  card.appendChild(actionsRow);
  container.appendChild(card);

  // Auto-run discovery once when opening a provider setup view
  if (entry.api_key.trim().length >= 4 || !meta.requiresKey) {
    void runDiscovery();
  } else {
    renderModelEntries();
  }
}

function syncAppStateDefaults(profile: ProfileConfig, providers: ProviderInfo[]): void {
  const applyModeDefault = (
    mode: "research" | "work",
    providerId: string,
    modelId: string,
  ): void => {
    const provider = providers.find((p) => p.id === providerId);
    const modelInfo = provider?.models.find((m) => m.id === modelId);
    const hasIds = providerId.trim().length > 0 && modelId.trim().length > 0;
    appState.setSelectedModel(mode, {
      provider: hasIds ? providerId : "",
      model: hasIds ? modelId : "",
      modelLabel: hasIds ? (modelInfo?.label ?? modelId) : "",
      reasoning: appState.getSelectedModel(mode).reasoning,
      // Keep 0 when unknown rather than inventing a hardcoded context limit.
      contextWindowLimit: hasIds ? (modelInfo?.context_window ?? 0) : 0,
    });
  };

  applyModeDefault("research", profile.defaults.research_provider, profile.defaults.research_model);
  applyModeDefault("work", profile.defaults.work_provider, profile.defaults.work_model);
}

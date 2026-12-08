/**
 * Permissions Settings Panel (`apps/ui/src/ts/settings/main-content/permissions/permissions.ts`).
 *
 * Strictly implements `docs/PERMISSION-and-TOOLS.md`:
 * - Profile Switcher (`Owner` | `External Guests`) + Master `tools_enabled` Kill Switch.
 * - Crimson Red (`--danger-base`) high-risk warnings for Guest tool access or `"allow"` on
 *   `run_command`, `write_file`, `edit_file`, `browser_click`, `browser_fill`,
 *   `browser_navigate`, and destructive MCP tools.
 * - Canonical `allowed_directories` manager preserving cross-OS paths verbatim.
 * - Expandable tool groups (`fs_tools`, `global_tools`, `browser_tools`, `mcp_tools.servers`)
 *   with 3-state segmented controls (`Allow` | `Ask` | `Deny`) and `custom` mode transition.
 */

import type {
  HostKind,
  PermissionPolicyDecision,
  PermissionsConfig,
  RolePermissionsProfile,
  SessionRole,
  SettingsBundle,
  ToolGroupPolicy,
} from "../../../shared/types.js";
import {
  createDangerNoticeBanner,
  createSegmentedControl,
  createSettingsCard,
  createSettingsHeaderBanner,
  createSettingsRow,
  createToggleSwitch,
} from "../../dom.js";
import { pickDirectoryWithFallback } from "../../ipc.js";
import { settingsState } from "../../state.js";
import { persistPermissionsConfigIpc } from "./ipc.js";
import {
  BROWSER_TOOL_DESCRIPTORS,
  FS_TOOL_DESCRIPTORS,
  formatFriendlyToolName,
  GLOBAL_TOOL_DESCRIPTORS,
  groupModeToTriState,
  resolveEffectiveToolDecision,
  type ToolDescriptor,
} from "./types.js";

let activeRole: SessionRole = "owner";
// Keep all permission categories collapsed by default until explicitly expanded.
const expandedGroups = new Set<string>();

const HIGH_RISK_TOOL_KEYS = new Set([
  "run_command",
  "write_file",
  "edit_file",
  "browser_click",
  "browser_fill",
  "browser_navigate",
]);

function isDestructiveMcpTool(toolName: string): boolean {
  const lower = toolName.toLowerCase();
  return (
    lower.includes("delete") ||
    lower.includes("remove") ||
    lower.includes("drop") ||
    lower.includes("destroy")
  );
}

/**
 * Pure helper evaluating whether `profile` for `role` has high-risk exposures
 * requiring Crimson Red guardrail banners (`docs/PERMISSION-and-TOOLS.md`).
 */
export function collectHighRiskPermissionWarnings(
  profile: RolePermissionsProfile,
  role: SessionRole,
): string[] {
  const warnings: string[] = [];

  if (role === "guest" && profile.tools_enabled) {
    warnings.push(
      "External Guest tool execution is ENABLED. Remote messaging contacts may trigger permitted tools within guest allowlists.",
    );
  }

  if (!profile.tools_enabled) {
    return warnings;
  }

  const exposedTools: string[] = [];
  const checkGroup = (group: ToolGroupPolicy | undefined, descriptors?: readonly ToolDescriptor[]) => {
    if (!group) return;
    if (descriptors) {
      for (const d of descriptors) {
        if (d.highRisk && resolveEffectiveToolDecision(group, d.key) === "allow") {
          exposedTools.push(d.key);
        }
      }
      return;
    }
    for (const key of Object.keys(group)) {
      if (key === "mode") continue;
      if (isDestructiveMcpTool(key) && resolveEffectiveToolDecision(group, key) === "allow") {
        exposedTools.push(key);
      }
    }
  };

  checkGroup(profile.fs_tools, FS_TOOL_DESCRIPTORS);
  checkGroup(profile.global_tools, GLOBAL_TOOL_DESCRIPTORS);
  if (role === "owner" && profile.browser_tools) {
    checkGroup(profile.browser_tools, BROWSER_TOOL_DESCRIPTORS);
  }
  for (const serverPolicy of Object.values(profile.mcp_tools.servers)) {
    checkGroup(serverPolicy);
  }

  if (exposedTools.length > 0) {
    warnings.push(
      `High-risk tools set to Allow without confirmation: ${exposedTools.join(", ")}.`,
    );
  }

  return warnings;
}

function createTriStateControl(opts: {
  selected: PermissionPolicyDecision | null;
  ariaLabel: string;
  onSelect: (decision: PermissionPolicyDecision) => void;
}): HTMLDivElement {
  const wrap = document.createElement("div");
  wrap.className = "perm-segmented-mode";
  wrap.setAttribute("role", "radiogroup");
  wrap.setAttribute("aria-label", opts.ariaLabel);

  const states: Array<{ value: PermissionPolicyDecision; label: string; icon: string }> = [
    { value: "allow", label: "Allow", icon: "icon-perm-allow" },
    { value: "ask", label: "Ask", icon: "icon-perm-ask" },
    { value: "deny", label: "Deny", icon: "icon-perm-deny" },
  ];

  for (const st of states) {
    const btn = document.createElement("button");
    btn.type = "button";
    const isActive = opts.selected === st.value;
    btn.className = `perm-mode-btn ${isActive ? `is-active is-${st.value}` : ""}`;
    btn.setAttribute("role", "radio");
    btn.setAttribute("aria-checked", String(isActive));
    btn.title = st.label;

    const icon = document.createElement("span");
    icon.className = `ui-icon ${st.icon}`;
    icon.setAttribute("aria-hidden", "true");

    const text = document.createElement("span");
    text.textContent = st.label;

    btn.appendChild(icon);
    btn.appendChild(text);
    btn.addEventListener("click", () => opts.onSelect(st.value));
    wrap.appendChild(btn);
  }

  return wrap;
}

/** Renders the Permissions panel into `container`. */
export function renderPermissionsPanel(
  container: HTMLElement,
  bundle: SettingsBundle,
  host: HostKind,
): void {
  container.replaceChildren();

  const permissions: PermissionsConfig = structuredClone(bundle.permissions);
  const profile = permissions.profiles[activeRole];

  const persistPermissions = async (rerender = true) => {
    try {
      const res = await persistPermissionsConfigIpc(permissions);
      const current = settingsState.getBundle();
      if (current) {
        settingsState.setBundle({ ...current, permissions: res.permissions });
      }
      if (rerender) {
        renderPermissionsPanel(container, settingsState.getBundle() ?? bundle, host);
      }
    } catch (err) {
      console.warn("[PermissionsSettings] Failed to save permissions.json:", err);
    }
  };

  container.appendChild(
    createSettingsHeaderBanner({
      iconClass: "icon-settings-permissions",
      title: "Permissions & Guardrails",
      description:
        "Configure Owner and External Guest tool kill switches, directory allowlists, and 3-state execution rules.",
    }),
  );

  // ── Profile Switcher (`Owner` | `External Guests`) + Master Kill Switch ─────
  const { card: profileCard, appendDivider: appendProfDiv } = createSettingsCard();

  profileCard.appendChild(
    createSettingsRow({
      title: "Security Profile",
      description: "Switch between local Owner policies and external messaging Guest sandboxes",
      control: createSegmentedControl<SessionRole>({
        ariaLabel: "Security Profile",
        selectedValue: activeRole,
        options: [
          { value: "owner", label: "Owner" },
          { value: "guest", label: "External Guests" },
        ],
        onSelect: (nextRole) => {
          activeRole = nextRole;
          renderPermissionsPanel(container, bundle, host);
        },
      }),
    }),
  );

  appendProfDiv();
  profileCard.appendChild(
    createSettingsRow({
      title: activeRole === "owner" ? "Owner Tools Enabled" : "Guest Tools Enabled",
      description:
        activeRole === "owner"
          ? "Master kill switch for agentic tools during Owner sessions (ask_question remains exempt)"
          : "Locked off by default so external WhatsApp/Telegram contacts stay strictly text-only",
      control: createToggleSwitch({
        id: "toggle-perm-master-tools",
        checked: profile.tools_enabled,
        ariaLabel: "Master tools enabled toggle",
        onChange: (checked) => {
          profile.tools_enabled = checked;
          void persistPermissions(true);
        },
      }),
    }),
  );
  container.appendChild(profileCard);

  // ── High-Risk Crimson Red Warning Banner ────────────────────────────────────
  const warnings = collectHighRiskPermissionWarnings(profile, activeRole);
  for (const warningText of warnings) {
    container.appendChild(
      createDangerNoticeBanner("High-Risk Permission Policy Active", warningText),
    );
  }

  // ── Allowed Directories Manager ─────────────────────────────────────────────
  const dirBadge = host === "mobile" ? "Desktop only" : null;
  const { card: dirCard, appendDivider: appendDirDiv } = createSettingsCard(
    "Allowed Directories",
    dirBadge,
  );

  const dirList = document.createElement("div");
  dirList.className = "perm-directories-list";

  if (profile.allowed_directories.length === 0) {
    const empty = document.createElement("div");
    empty.className = "perm-empty-row";
    empty.textContent =
      activeRole === "guest"
        ? "No directories permitted for Guests (fs_tools fail closed)."
        : "No allowed directories configured.";
    dirList.appendChild(empty);
  } else {
    for (const dirPath of profile.allowed_directories) {
      const row = document.createElement("div");
      row.className = "perm-dir-row";

      const left = document.createElement("div");
      left.className = "perm-dir-left";

      const icon = document.createElement("span");
      icon.className = "ui-icon icon-perm-directory";
      icon.setAttribute("aria-hidden", "true");

      const pathEl = document.createElement("span");
      pathEl.className = "perm-dir-path";
      pathEl.textContent = dirPath;
      pathEl.title = dirPath;

      left.appendChild(icon);
      left.appendChild(pathEl);

      if (dirPath === bundle.app.workspace.owner_default_dir) {
        const badge = document.createElement("span");
        badge.className = "perm-dir-workspace-badge";
        badge.textContent = "Default Workspace";
        left.appendChild(badge);
      }

      const removeBtn = document.createElement("button");
      removeBtn.type = "button";
      removeBtn.className = "settings-icon-danger-btn";
      removeBtn.title = `Remove ${dirPath}`;
      removeBtn.setAttribute("aria-label", `Remove ${dirPath}`);
      const rmIcon = document.createElement("span");
      rmIcon.className = "ui-icon icon-settings-delete";
      rmIcon.setAttribute("aria-hidden", "true");
      removeBtn.appendChild(rmIcon);
      removeBtn.addEventListener("click", () => {
        profile.allowed_directories = profile.allowed_directories.filter((d) => d !== dirPath);
        void persistPermissions(true);
      });

      row.appendChild(left);
      row.appendChild(removeBtn);
      dirList.appendChild(row);
    }
  }
  dirCard.appendChild(dirList);

  appendDirDiv();
  const addDirRow = document.createElement("div");
  addDirRow.className = "perm-add-dir-row";

  const addInput = document.createElement("input");
  addInput.id = "input-perm-new-dir";
  addInput.type = "text";
  addInput.className = "settings-input is-mono";
  addInput.placeholder = "Add folder path (e.g. D:\\Projects\\app or ~/projects)...";
  addInput.autocomplete = "off";
  addInput.spellcheck = false;

  const browseBtn = document.createElement("button");
  browseBtn.id = "btn-perm-browse-dir";
  browseBtn.type = "button";
  browseBtn.className = "settings-browse-icon-btn";
  browseBtn.title = "Browse folder";
  browseBtn.setAttribute("aria-label", "Browse folder");
  const browseIcon = document.createElement("span");
  browseIcon.className = "ui-icon icon-perm-directory";
  browseIcon.setAttribute("aria-hidden", "true");
  browseBtn.appendChild(browseIcon);

  browseBtn.addEventListener("click", () => {
    void pickDirectoryWithFallback({
      title: "Select Allowed Directory",
      defaultPath: addInput.value.trim() || bundle.app.workspace.owner_default_dir,
    }).then((picked) => {
      if (!picked) return;
      addInput.value = picked;
      if (!profile.allowed_directories.includes(picked)) {
        profile.allowed_directories.push(picked);
        void persistPermissions(true);
      }
    });
  });

  const addBtn = document.createElement("button");
  addBtn.id = "btn-perm-add-dir";
  addBtn.type = "button";
  addBtn.className = "settings-btn-primary";
  addBtn.textContent = "+ Add Directory";

  const submitAddDir = () => {
    const val = addInput.value.trim();
    if (!val) return;
    if (!profile.allowed_directories.includes(val)) {
      profile.allowed_directories.push(val);
      void persistPermissions(true);
    }
    addInput.value = "";
  };

  addBtn.addEventListener("click", submitAddDir);
  addInput.addEventListener("keydown", (event: KeyboardEvent) => {
    if (event.key === "Enter") {
      event.preventDefault();
      submitAddDir();
    }
  });

  addDirRow.appendChild(addInput);
  addDirRow.appendChild(browseBtn);
  addDirRow.appendChild(addBtn);
  dirCard.appendChild(addDirRow);
  container.appendChild(dirCard);

  // ── Tool Group Rules (`fs_tools`, `global_tools`, `browser_tools`, `mcp_tools`) ──
  const { card: groupsCard, appendDivider: appendGroupsDiv } = createSettingsCard(
    "Tool Execution Policies",
  );

  const renderGroupSection = (opts: {
    groupKey: string;
    title: string;
    subtitle: string;
    policy: ToolGroupPolicy;
    tools: readonly ToolDescriptor[];
    badgeText?: string | null;
  }) => {
    const isExpanded = expandedGroups.has(opts.groupKey);

    const groupRow = document.createElement("div");
    groupRow.className = "perm-item-row perm-group-row";

    const left = document.createElement("div");
    left.className = "perm-item-left";

    const expandBtn = document.createElement("button");
    expandBtn.type = "button";
    expandBtn.className = "perm-group-expand-btn";
    expandBtn.title = isExpanded ? "Collapse tools" : "Expand tools";
    expandBtn.setAttribute("aria-expanded", String(isExpanded));
    const chev = document.createElement("span");
    chev.className = `ui-icon ${isExpanded ? "icon-settings-chevron-down" : "icon-settings-chevron-right"}`;
    chev.setAttribute("aria-hidden", "true");
    expandBtn.appendChild(chev);
    expandBtn.addEventListener("click", () => {
      if (expandedGroups.has(opts.groupKey)) {
        expandedGroups.delete(opts.groupKey);
      } else {
        expandedGroups.add(opts.groupKey);
      }
      renderPermissionsPanel(container, settingsState.getBundle() ?? bundle, host);
    });

    const info = document.createElement("div");
    info.className = "perm-item-info";
    const titleRow = document.createElement("div");
    titleRow.className = "settings-row-title-row";
    const titleEl = document.createElement("span");
    titleEl.className = "perm-item-label";
    titleEl.textContent = opts.title;
    titleRow.appendChild(titleEl);

    if (opts.policy.mode === "custom") {
      const customPill = document.createElement("span");
      customPill.className = "perm-custom-pill";
      customPill.textContent = "Custom";
      titleRow.appendChild(customPill);
    }
    if (opts.badgeText) {
      const b = document.createElement("span");
      b.className = "settings-surface-badge";
      b.textContent = opts.badgeText;
      titleRow.appendChild(b);
    }

    const subEl = document.createElement("div");
    subEl.className = "perm-item-subtitle";
    subEl.textContent = opts.subtitle;

    info.appendChild(titleRow);
    info.appendChild(subEl);
    left.appendChild(expandBtn);
    left.appendChild(info);

    const control = createTriStateControl({
      selected: groupModeToTriState(opts.policy.mode),
      ariaLabel: `${opts.title} group mode`,
      onSelect: (decision) => {
        opts.policy.mode =
          decision === "allow" ? "allow_all" : decision === "ask" ? "ask_all" : "deny_all";
        void persistPermissions(true);
      },
    });

    groupRow.appendChild(left);
    groupRow.appendChild(control);
    groupsCard.appendChild(groupRow);

    if (isExpanded) {
      for (const tool of opts.tools) {
        const toolRow = document.createElement("div");
        toolRow.className = "perm-item-row perm-tool-row";

        const tLeft = document.createElement("div");
        tLeft.className = "perm-item-left is-indented";
        const tInfo = document.createElement("div");
        tInfo.className = "perm-item-info";

        const tLabelRow = document.createElement("div");
        tLabelRow.className = "settings-row-title-row";
        const tLabel = document.createElement("span");
        tLabel.className = "perm-item-label";
        tLabel.textContent = tool.label;
        tLabelRow.appendChild(tLabel);

        if (tool.highRisk) {
          const risk = document.createElement("span");
          risk.className = "perm-risk-badge";
          risk.textContent = "Sensitive";
          tLabelRow.appendChild(risk);
        }

        const tSub = document.createElement("div");
        tSub.className = "perm-item-subtitle";
        tSub.textContent = tool.description;
        tInfo.appendChild(tLabelRow);
        tInfo.appendChild(tSub);
        tLeft.appendChild(tInfo);

        const effective = resolveEffectiveToolDecision(opts.policy, tool.key);
        const tControl = createTriStateControl({
          selected: effective,
          ariaLabel: `${tool.label} policy`,
          onSelect: (decision) => {
            // Preserve sibling tool effective values before switching group from preset to "custom"
            if (opts.policy.mode !== "custom") {
              for (const sibling of opts.tools) {
                opts.policy[sibling.key] = resolveEffectiveToolDecision(opts.policy, sibling.key);
              }
              opts.policy.mode = "custom";
            }
            opts.policy[tool.key] = decision;
            void persistPermissions(true);
          },
        });

        toolRow.appendChild(tLeft);
        toolRow.appendChild(tControl);
        groupsCard.appendChild(toolRow);
      }
    }
  };

  renderGroupSection({
    groupKey: "fs_tools",
    title: "Filesystem Tools (fs_tools)",
    subtitle: "Path-dependent tools scoped to allowed_directories",
    policy: profile.fs_tools,
    tools: FS_TOOL_DESCRIPTORS,
  });

  appendGroupsDiv();
  renderGroupSection({
    groupKey: "global_tools",
    title: "Global Tools (global_tools)",
    subtitle: "Web search/fetch, shell commands, subagents, and role-isolated memory",
    policy: profile.global_tools,
    tools: GLOBAL_TOOL_DESCRIPTORS,
  });

  if (activeRole === "owner" && profile.browser_tools) {
    appendGroupsDiv();
    renderGroupSection({
      groupKey: "browser_tools",
      title: "Browser Automation Tools (browser_tools)",
      subtitle: "Owner-only tab, navigation, DOM snapshot, and form-filling tools",
      policy: profile.browser_tools,
      tools: BROWSER_TOOL_DESCRIPTORS,
      badgeText: host === "mobile" ? "Desktop only" : null,
    });
  }

  for (const [serverId, serverPolicy] of Object.entries(profile.mcp_tools.servers)) {
    appendGroupsDiv();
    const mcpTools: ToolDescriptor[] = Object.keys(serverPolicy)
      .filter((k) => k !== "mode")
      .map((toolName) => ({
        key: toolName,
        label: formatFriendlyToolName(toolName),
        description: `MCP tool exposed by ${serverId}`,
        highRisk: HIGH_RISK_TOOL_KEYS.has(toolName) || isDestructiveMcpTool(toolName),
      }));

    renderGroupSection({
      groupKey: `mcp:${serverId}`,
      title: `MCP Server: ${serverId}`,
      subtitle: "Discovered Model Context Protocol server tool policies",
      policy: serverPolicy,
      tools: mcpTools,
      badgeText: host === "mobile" ? "Desktop only" : null,
    });
  }

  container.appendChild(groupsCard);
}

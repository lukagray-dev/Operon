/**
 * General Settings Panel (`apps/ui/src/ts/settings/main-content/general/general.ts`).
 *
 * Manages:
 * 1. Google Account & Cloud Drive Sync (`auth.*`, `sync.now`, `config.sync`).
 * 2. Default Workspace (`config.workspace.default_dir`).
 * 3. Browser & Form Autofill (`profile.autofill` + custom fields for `browser_fill`).
 * 4. System & Window Behavior (Desktop-only badge on Mobile/VS Code/Chrome).
 * 5. Session & Chat Defaults (`global_auto_approve_default`, `auto_scroll_stream`, etc.).
 */

import { formatRpcErrorMessage } from "../../../shared/authError.js";
import { resolveSafeAvatarUrl } from "../../../shared/avatar.js";
import { resolveAssetUrl } from "../../../shared/host.js";
import { showPromptDialog } from "../../../shared/dialog.js";
import { appState } from "../../../shared/state.js";
import type { HostKind, SettingsBundle } from "../../../shared/types.js";
import {
  createSegmentedControl,
  createSettingsCard,
  createSettingsHeaderBanner,
  createSettingsRow,
  createTextField,
  createToggleSwitch,
} from "../../dom.js";
import { pickDirectoryWithFallback } from "../../ipc.js";
import { settingsState } from "../../state.js";
import {
  persistGeneralAppConfigIpc,
  persistGeneralProfileIpc,
  signInGoogleIpc,
  signOutGoogleIpc,
  syncNowIpc,
} from "./ipc.js";
import { MEDIA_SYNC_SIZE_OPTIONS } from "./types.js";

let syncStatusMessage = "";
let syncStatusIsError = false;
let syncInFlight = false;
let signInInFlight = false;

function formatBytesLimit(bytes: number): string {
  const match = MEDIA_SYNC_SIZE_OPTIONS.find((opt) => opt.bytes === bytes);
  return match ? match.label : `${Math.round(bytes / (1024 * 1024))} MB`;
}

/** Renders the complete General Settings view into `container`. */
export function renderGeneralPanel(
  container: HTMLElement,
  bundle: SettingsBundle,
  host: HostKind,
): void {
  container.replaceChildren();

  const app = structuredClone(bundle.app);
  const profile = structuredClone(bundle.profile_redacted);
  const nonDesktopBadge = host !== "desktop" ? "Desktop only" : null;
  const mobileOnlyBadge = host === "mobile" ? "Desktop only" : null;

  const persistApp = async (): Promise<boolean> => {
    try {
      const res = await persistGeneralAppConfigIpc(app);
      const current = settingsState.getBundle();
      if (current) {
        settingsState.setBundle({ ...current, app: res.app });
      }
      appState.setAutoApprove(app.behavior.global_auto_approve_default);
      appState.setBehaviorPreferences({
        globalAutoApproveDefault: app.behavior.global_auto_approve_default,
        autoScrollStream: app.behavior.auto_scroll_stream,
        autoCollapseReasoningTools: app.behavior.auto_collapse_reasoning_tools,
        notifyOnPermissionRequest: app.behavior.notify_on_permission_request,
        notifyOnResponseComplete: app.behavior.notify_on_response_complete,
        autoUpdateChecks: app.behavior.auto_update_checks,
      });
      return true;
    } catch (err) {
      console.warn("[GeneralSettings] Failed to save config.json:", err);
      return false;
    }
  };

  const persistProfile = async () => {
    try {
      const res = await persistGeneralProfileIpc(profile);
      const current = settingsState.getBundle();
      if (current) {
        settingsState.setBundle({ ...current, profile_redacted: res.profile_redacted });
      }
    } catch (err) {
      console.warn("[GeneralSettings] Failed to save profile.json:", err);
    }
  };

  // Header Banner
  container.appendChild(
    createSettingsHeaderBanner({
      iconClass: "icon-settings-general",
      title: "General Settings",
      description:
        "Manage Google Drive sync, default workspaces, autofill profile, and session defaults.",
    }),
  );

  // ── Section 1: Google Account & Cloud Sync ─────────────────────────────────
  const { card: syncCard, appendDivider: appendSyncDiv } = createSettingsCard(
    "Google Account & Drive Sync",
  );

  const accountRow = document.createElement("div");
  accountRow.className = "settings-account-card";

  const account = appState.getAuthAccount() ?? profile.google_account;
  if (account) {
    const identity = document.createElement("div");
    identity.className = "settings-account-identity";

    const fallbackAvatar = resolveAssetUrl("./assets/icons/settings/user.svg");
    const avatar = document.createElement("img");
    avatar.className = "settings-account-avatar";
    avatar.referrerPolicy = "no-referrer";
    avatar.src = fallbackAvatar;
    avatar.alt = account.name;
    void resolveSafeAvatarUrl(account.avatar_url, host, fallbackAvatar).then((resolved) => {
      if (avatar.isConnected) {
        avatar.src = resolved;
      }
    });

    const meta = document.createElement("div");
    meta.className = "settings-account-meta";
    const nameEl = document.createElement("div");
    nameEl.className = "settings-account-name";
    nameEl.textContent = account.name;
    const emailEl = document.createElement("div");
    emailEl.className = "settings-account-email";
    emailEl.textContent = account.email;
    meta.appendChild(nameEl);
    meta.appendChild(emailEl);

    identity.appendChild(avatar);
    identity.appendChild(meta);

    const actions = document.createElement("div");
    actions.className = "settings-account-actions";

    const syncBtn = document.createElement("button");
    syncBtn.type = "button";
    syncBtn.className = "settings-btn-secondary";
    syncBtn.disabled = syncInFlight;
    const syncIcon = document.createElement("span");
    syncIcon.className = "ui-icon icon-settings-cloud";
    syncIcon.setAttribute("aria-hidden", "true");
    const syncText = document.createElement("span");
    syncText.textContent = syncInFlight ? "Syncing..." : "Sync Now";
    syncBtn.appendChild(syncIcon);
    syncBtn.appendChild(syncText);
    syncBtn.addEventListener("click", () => {
      syncInFlight = true;
      syncStatusIsError = false;
      syncStatusMessage = "Syncing with Google Drive appDataFolder...";
      renderGeneralPanel(container, bundle, host);
      void syncNowIpc()
        .then((res) => {
          const timeText = new Date(res.synced_at).toLocaleTimeString();
          const hasStats =
            typeof res.uploaded === "number" ||
            typeof res.downloaded === "number" ||
            typeof res.conflicts === "number";
          syncStatusIsError = false;
          syncStatusMessage = hasStats
            ? `Last synced at ${timeText} (${res.uploaded ?? 0} uploaded, ${res.downloaded ?? 0} downloaded, ${res.conflicts ?? 0} conflicts)`
            : `Last synced at ${timeText}`;
        })
        .catch((err) => {
          syncStatusIsError = true;
          syncStatusMessage = `Sync failed: ${formatRpcErrorMessage(err)}`;
        })
        .finally(() => {
          syncInFlight = false;
          const latest = settingsState.getBundle() ?? bundle;
          renderGeneralPanel(container, latest, host);
        });
    });

    const signOutBtn = document.createElement("button");
    signOutBtn.type = "button";
    signOutBtn.className = "settings-btn-danger-outline";
    signOutBtn.textContent = "Sign Out";
    signOutBtn.addEventListener("click", () => {
      void signOutGoogleIpc()
        .then(() => {
          syncStatusIsError = false;
          syncStatusMessage = "";
          appState.setAuthAccount(null);
          profile.google_account = null;
          const latest = settingsState.getBundle();
          if (latest) {
            settingsState.setBundle({
              ...latest,
              profile_redacted: { ...latest.profile_redacted, google_account: null },
            });
          } else {
            renderGeneralPanel(container, bundle, host);
          }
        })
        .catch((err) => {
          syncStatusIsError = true;
          syncStatusMessage = `Sign-out failed: ${formatRpcErrorMessage(err)}`;
          renderGeneralPanel(container, settingsState.getBundle() ?? bundle, host);
        });
    });

    actions.appendChild(syncBtn);
    actions.appendChild(signOutBtn);
    accountRow.appendChild(identity);
    accountRow.appendChild(actions);
  } else {
    const signedOutText = document.createElement("div");
    signedOutText.className = "settings-row-text";
    const title = document.createElement("div");
    title.className = "settings-row-title";
    title.textContent = "Not Signed In";
    const desc = document.createElement("div");
    desc.className = "settings-row-desc";
    desc.textContent =
      "Sign in with Google to sync BYOK keys, settings, memory, and sessions via Drive appDataFolder.";
    signedOutText.appendChild(title);
    signedOutText.appendChild(desc);

    const signInBtn = document.createElement("button");
    signInBtn.type = "button";
    signInBtn.className = "settings-btn-primary";
    signInBtn.disabled = signInInFlight;
    const gIcon = document.createElement("span");
    gIcon.className = "settings-google-badge-icon";
    gIcon.setAttribute("aria-hidden", "true");
    const label = document.createElement("span");
    label.textContent = signInInFlight ? "Signing in..." : "Sign-In/Up with Google";
    signInBtn.appendChild(gIcon);
    signInBtn.appendChild(label);

    signInBtn.addEventListener("click", () => {
      if (signInInFlight) {
        return;
      }
      signInInFlight = true;
      syncStatusIsError = false;
      syncStatusMessage = "Waiting for Google Sign-In in your browser...";
      renderGeneralPanel(container, settingsState.getBundle() ?? bundle, host);

      void (async () => {
        const res = await signInGoogleIpc();
        syncStatusIsError = false;
        syncStatusMessage = "";
        appState.setAuthAccount(res.signed_in ? res.account : null);
        profile.google_account = res.account;
        const latest = settingsState.getBundle();
        if (latest) {
          settingsState.setBundle({
            ...latest,
            profile_redacted: { ...latest.profile_redacted, google_account: res.account },
          });
        }
      })()
        .catch((err) => {
          syncStatusIsError = true;
          syncStatusMessage = formatRpcErrorMessage(err);
        })
        .finally(() => {
          signInInFlight = false;
          renderGeneralPanel(container, settingsState.getBundle() ?? bundle, host);
        });
    });

    accountRow.appendChild(signedOutText);
    accountRow.appendChild(signInBtn);
  }

  syncCard.appendChild(accountRow);
  if (syncStatusMessage) {
    const statusLine = document.createElement("div");
    statusLine.className = `settings-status-note ${syncStatusIsError ? "is-error" : ""}`.trim();
    if (syncStatusIsError) {
      statusLine.setAttribute("role", "alert");
    }
    statusLine.textContent = syncStatusMessage;
    syncCard.appendChild(statusLine);
  }

  appendSyncDiv();
  syncCard.appendChild(
    createSettingsRow({
      title: "Google Drive Sync",
      description: "Mirror ~/.operon/ configs, memory, and sessions to hidden Drive appDataFolder",
      control: createToggleSwitch({
        id: "toggle-gen-drive-sync",
        checked: app.sync.drive_enabled,
        ariaLabel: "Toggle Google Drive sync",
        onChange: (checked) => {
          app.sync.drive_enabled = checked;
          void persistApp();
        },
      }),
    }),
  );

  appendSyncDiv();
  const currentMaxBytes = String(app.sync.max_media_sync_bytes);
  syncCard.appendChild(
    createSettingsRow({
      title: "Max Synced Attachment Size",
      description: `Skip uploading .media attachments larger than ${formatBytesLimit(app.sync.max_media_sync_bytes)}`,
      control: createSegmentedControl({
        ariaLabel: "Max synced attachment size",
        selectedValue: MEDIA_SYNC_SIZE_OPTIONS.some((o) => String(o.bytes) === currentMaxBytes)
          ? currentMaxBytes
          : String(10 * 1024 * 1024),
        options: MEDIA_SYNC_SIZE_OPTIONS.map((o) => ({
          value: String(o.bytes),
          label: o.label,
        })),
        onSelect: (val) => {
          app.sync.max_media_sync_bytes = Number.parseInt(val, 10);
          void persistApp();
        },
      }),
    }),
  );

  if (host === "desktop" || host === "vscode") {
    appendSyncDiv();
    syncCard.appendChild(
      createSettingsRow({
        title: "Remote Control Host",
        description:
          "Allow paired Operon Mobile devices sharing your Google account to control Work sessions over the relay",
        control: createToggleSwitch({
          id: "toggle-gen-remote-host",
          checked: app.sync.remote_enabled ?? true,
          ariaLabel: "Toggle Remote Control Host",
          onChange: (checked) => {
            app.sync.remote_enabled = checked;
            void persistApp();
          },
        }),
      }),
    );
  }

  appendSyncDiv();
  const relayUrlField = createTextField({
    id: "input-gen-relay-url",
    value: app.sync.remote_relay_url ?? "",
    placeholder: "wss://relay.operon.dev",
    mono: true,
    ariaLabel: "Remote Control Relay URL",
    onInput: (val) => {
      app.sync.remote_relay_url = val.trim();
    },
    onBlur: (val) => {
      app.sync.remote_relay_url = val.trim();
      void persistApp();
    },
  });
  syncCard.appendChild(
    createSettingsRow({
      title: "Remote Relay URL",
      description: "WebSocket URL (wss:// or ws://) of your stateless operon-relay server",
      control: relayUrlField.wrapper,
    }),
  );
  container.appendChild(syncCard);

  // ── Section 2: Default Workspace ───────────────────────────────────────────
  const { card: wsCard } = createSettingsCard("Default Workspace", mobileOnlyBadge);

  const createWorkspacePathControl = (opts: {
    id: string;
    value: string;
    placeholder: string;
    ariaLabel: string;
    browseTitle: string;
    onCommit: (nextVal: string) => void;
  }): HTMLElement => {
    const rowControl = document.createElement("div");
    rowControl.className = "settings-path-control";

    const field = createTextField({
      id: opts.id,
      value: opts.value,
      placeholder: opts.placeholder,
      mono: true,
      ariaLabel: opts.ariaLabel,
      onBlur: (val) => {
        opts.onCommit(val);
      },
    });

    const browseBtn = document.createElement("button");
    browseBtn.type = "button";
    browseBtn.className = "settings-browse-icon-btn";
    browseBtn.title = opts.browseTitle;
    browseBtn.setAttribute("aria-label", opts.browseTitle);
    const browseIcon = document.createElement("span");
    browseIcon.className = "ui-icon icon-perm-directory";
    browseIcon.setAttribute("aria-hidden", "true");
    browseBtn.appendChild(browseIcon);

    browseBtn.addEventListener("click", () => {
      void pickDirectoryWithFallback({
        title: opts.browseTitle,
        defaultPath: field.input.value.trim(),
      }).then((picked) => {
        if (!picked) return;
        field.input.value = picked;
        opts.onCommit(picked);
      });
    });

    rowControl.appendChild(field.wrapper);
    rowControl.appendChild(browseBtn);
    return rowControl;
  };

  wsCard.appendChild(
    createSettingsRow({
      title: "Default Workspace Directory",
      description: "Working folder used for non-project Work sessions",
      control: createWorkspacePathControl({
        id: "input-gen-default-workspace",
        value: app.workspace.default_dir,
        placeholder: "~/.operon/workspace",
        ariaLabel: "Default workspace directory",
        browseTitle: "Browse Default Workspace Directory",
        onCommit: (val) => {
          app.workspace.default_dir = val.trim() || "~/.operon/workspace";
          void persistApp();
        },
      }),
    }),
  );
  container.appendChild(wsCard);

  // ── Section 3: Browser & Form Autofill (`profile.autofill`) ────────────────
  const { card: autofillCard, appendDivider: appendAutoDiv } =
    createSettingsCard("Browser & Form Autofill");

  const autofillFields: Array<{
    title: string;
    desc: string;
    value: string;
    placeholder: string;
    assign: (val: string) => void;
  }> = [
    {
      title: "Full Name",
      desc: "Used by browser_fill for contact and application forms",
      value: profile.autofill.full_name,
      placeholder: "Alex Mercer",
      assign: (v) => {
        profile.autofill.full_name = v;
      },
    },
    {
      title: "Email Address",
      desc: "Primary contact email for form autofill",
      value: profile.autofill.email,
      placeholder: "alex@example.com",
      assign: (v) => {
        profile.autofill.email = v;
      },
    },
    {
      title: "Phone Number",
      desc: "Contact phone number including country code",
      value: profile.autofill.phone,
      placeholder: "+1 415 555 0142",
      assign: (v) => {
        profile.autofill.phone = v;
      },
    },
    {
      title: "Location",
      desc: "City, state/region, or country for autofill",
      value: profile.autofill.location,
      placeholder: "San Francisco, CA",
      assign: (v) => {
        profile.autofill.location = v;
      },
    },
    {
      title: "GitHub URL",
      desc: "Profile link inserted into developer forms",
      value: profile.autofill.links.github,
      placeholder: "https://github.com/username",
      assign: (v) => {
        profile.autofill.links.github = v;
      },
    },
    {
      title: "LinkedIn URL",
      desc: "LinkedIn profile link",
      value: profile.autofill.links.linkedin,
      placeholder: "https://linkedin.com/in/username",
      assign: (v) => {
        profile.autofill.links.linkedin = v;
      },
    },
    {
      title: "Portfolio / Website",
      desc: "Personal website or portfolio URL",
      value: profile.autofill.links.portfolio,
      placeholder: "https://example.dev",
      assign: (v) => {
        profile.autofill.links.portfolio = v;
      },
    },
  ];

  autofillFields.forEach((field, idx) => {
    if (idx > 0) {
      appendAutoDiv();
    }
    const tf = createTextField({
      value: field.value,
      placeholder: field.placeholder,
      ariaLabel: field.title,
      onBlur: (val) => {
        field.assign(val.trim());
        void persistProfile();
      },
    });
    autofillCard.appendChild(
      createSettingsRow({
        title: field.title,
        description: field.desc,
        control: tf.wrapper,
      }),
    );
  });

  // Custom Autofill Fields
  appendAutoDiv();
  const customFieldsWrap = document.createElement("div");
  customFieldsWrap.className = "settings-custom-fields-wrap";

  const customList = document.createElement("div");
  customList.className = "settings-custom-fields-list";

  const renderCustomFields = () => {
    customList.replaceChildren();
    const entries = Object.entries(profile.autofill.custom_fields);
    if (entries.length === 0) {
      const hint = document.createElement("div");
      hint.className = "settings-empty-inline";
      hint.textContent = "No custom autofill fields added.";
      customList.appendChild(hint);
      return;
    }

    for (const [k, v] of entries) {
      const chip = document.createElement("div");
      chip.className = "settings-kv-row";

      const keyLabel = document.createElement("span");
      keyLabel.className = "settings-kv-key";
      keyLabel.textContent = k;

      const valInput = document.createElement("input");
      valInput.type = "text";
      valInput.className = "settings-input settings-kv-input";
      valInput.value = v;
      valInput.setAttribute("aria-label", `Value for ${k}`);
      valInput.addEventListener("blur", () => {
        profile.autofill.custom_fields[k] = valInput.value.trim();
        void persistProfile();
      });

      const delBtn = document.createElement("button");
      delBtn.type = "button";
      delBtn.className = "settings-icon-danger-btn";
      delBtn.title = `Remove ${k}`;
      delBtn.setAttribute("aria-label", `Remove ${k}`);
      const delIcon = document.createElement("span");
      delIcon.className = "ui-icon icon-settings-delete";
      delIcon.setAttribute("aria-hidden", "true");
      delBtn.appendChild(delIcon);
      delBtn.addEventListener("click", () => {
        delete profile.autofill.custom_fields[k];
        renderCustomFields();
        void persistProfile();
      });

      chip.appendChild(keyLabel);
      chip.appendChild(valInput);
      chip.appendChild(delBtn);
      customList.appendChild(chip);
    }
  };
  renderCustomFields();

  const addCustomBtn = document.createElement("button");
  addCustomBtn.type = "button";
  addCustomBtn.className = "settings-btn-secondary";
  addCustomBtn.textContent = "+ Add Custom Field";
  addCustomBtn.addEventListener("click", () => {
    void showPromptDialog({
      title: "Add Autofill Field",
      message: "Enter a field key name (e.g., twitter, resume_url, timezone):",
      placeholder: "field_key",
      confirmText: "Add",
      icon: "info",
    }).then((key) => {
      const cleanKey = key?.trim();
      if (!cleanKey) {
        return;
      }
      if (!(cleanKey in profile.autofill.custom_fields)) {
        profile.autofill.custom_fields[cleanKey] = "";
        renderCustomFields();
        void persistProfile();
      }
    });
  });

  customFieldsWrap.appendChild(customList);
  customFieldsWrap.appendChild(addCustomBtn);
  autofillCard.appendChild(
    createSettingsRow({
      title: "Custom Fields",
      description: "Additional key-value hints available to browser_fill",
      control: customFieldsWrap,
      alignStart: true,
    }),
  );
  container.appendChild(autofillCard);

  // ── Section 4: System & Window Behavior (Desktop-only badge on other hosts) ─
  const { card: sysCard, appendDivider: appendSysDiv } = createSettingsCard(
    "System & Window Behavior",
    nonDesktopBadge,
  );
  const sysDisabled = host !== "desktop";

  sysCard.appendChild(
    createSettingsRow({
      title: "Launch on System Startup",
      description: "Automatically start Operon when signing into your desktop session",
      control: createToggleSwitch({
        id: "toggle-gen-autostart",
        checked: app.behavior.autostart_enabled,
        disabled: sysDisabled,
        ariaLabel: "Launch on system startup",
        onChange: (val) => {
          app.behavior.autostart_enabled = val;
          void persistApp();
        },
      }),
    }),
  );

  appendSysDiv();
  sysCard.appendChild(
    createSettingsRow({
      title: "Minimize to System Tray",
      description: "Keep Operon running in the desktop notification area when minimized",
      control: createToggleSwitch({
        id: "toggle-gen-tray",
        checked: app.behavior.minimize_to_tray_enabled,
        disabled: sysDisabled,
        ariaLabel: "Minimize to system tray",
        onChange: (val) => {
          app.behavior.minimize_to_tray_enabled = val;
          if (!val) {
            app.behavior.start_minimized = false;
            app.behavior.close_button_action = 0;
          }
          void persistApp().then(() => {
            const latest = settingsState.getBundle() ?? bundle;
            renderGeneralPanel(container, latest, host);
          });
        },
      }),
    }),
  );

  appendSysDiv();
  sysCard.appendChild(
    createSettingsRow({
      title: "Start Minimized",
      description: "Launch hidden inside the system tray on startup",
      control: createToggleSwitch({
        id: "toggle-gen-start-min",
        checked: app.behavior.start_minimized,
        disabled: sysDisabled || !app.behavior.minimize_to_tray_enabled,
        ariaLabel: "Start minimized",
        onChange: (val) => {
          app.behavior.start_minimized = val;
          void persistApp();
        },
      }),
    }),
  );

  appendSysDiv();
  sysCard.appendChild(
    createSettingsRow({
      title: "Close Button Action",
      description: "Define behavior when clicking the Desktop window close button",
      control: createSegmentedControl<"0" | "1">({
        ariaLabel: "Close button action",
        selectedValue: String(app.behavior.close_button_action) as "0" | "1",
        options: [
          { value: "0", label: "Exit App", disabled: sysDisabled },
          {
            value: "1",
            label: "Minimize to Tray",
            disabled: sysDisabled || !app.behavior.minimize_to_tray_enabled,
          },
        ],
        onSelect: (val) => {
          app.behavior.close_button_action = val === "1" ? 1 : 0;
          void persistApp();
        },
      }),
    }),
  );
  container.appendChild(sysCard);

  // ── Section 5: Session & Chat Defaults ─────────────────────────────────────
  const { card: chatCard, appendDivider: appendChatDiv } =
    createSettingsCard("Session & Chat Defaults");

  const behaviorSwitches: Array<{
    id: string;
    title: string;
    desc: string;
    get: () => boolean;
    set: (v: boolean) => void;
  }> = [
    {
      id: "toggle-gen-auto-approve",
      title: "Global Auto-Approve by Default",
      desc: "Automatically allow standard tool prompts in Work mode (never bypasses out-of-bounds directory prompts)",
      get: () => appState.getAutoApprove(),
      set: (v) => {
        app.behavior.global_auto_approve_default = v;
        appState.setAutoApprove(v);
      },
    },
    {
      id: "toggle-gen-auto-scroll",
      title: "Auto-Scroll Stream Responses",
      desc: "Follow live tokens and reasoning blocks as responses stream",
      get: () => app.behavior.auto_scroll_stream,
      set: (v) => {
        app.behavior.auto_scroll_stream = v;
      },
    },
    {
      id: "toggle-gen-notify-perm",
      title: "Notification on Permission Request",
      desc: "Alert when an agent tool action requires manual approval",
      get: () => app.behavior.notify_on_permission_request,
      set: (v) => {
        app.behavior.notify_on_permission_request = v;
      },
    },
    {
      id: "toggle-gen-notify-complete",
      title: "Notification on Response Complete",
      desc: "Notify when long-running autonomous turns finish",
      get: () => app.behavior.notify_on_response_complete,
      set: (v) => {
        app.behavior.notify_on_response_complete = v;
      },
    },
    {
      id: "toggle-gen-auto-collapse",
      title: "Auto-Collapse Reasoning & Tool Cards",
      desc: "Collapse completed work-span groups automatically after each turn",
      get: () => app.behavior.auto_collapse_reasoning_tools,
      set: (v) => {
        app.behavior.auto_collapse_reasoning_tools = v;
      },
    },
    {
      id: "toggle-gen-auto-update",
      title: "Automatic Update Checks",
      desc: "Check for new Operon releases on startup",
      get: () => app.behavior.auto_update_checks,
      set: (v) => {
        app.behavior.auto_update_checks = v;
      },
    },
  ];

  behaviorSwitches.forEach((item, idx) => {
    if (idx > 0) {
      appendChatDiv();
    }
    chatCard.appendChild(
      createSettingsRow({
        title: item.title,
        description: item.desc,
        control: createToggleSwitch({
          id: item.id,
          checked: item.get(),
          ariaLabel: item.title,
          onChange: (checked) => {
            item.set(checked);
            void persistApp();
          },
        }),
      }),
    );
  });

  container.appendChild(chatCard);
}

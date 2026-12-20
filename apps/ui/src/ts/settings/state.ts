/**
 * Pure, DOM-free reactive state manager for the Settings Panel
 * (`apps/ui/src/ts/settings/state.ts`).
 *
 * Keeps tab selection, Mobile drill-down navigation (`categories` <-> `detail`),
 * loaded `SettingsBundle`, and surface capability rules testable in Node without a browser DOM.
 */

import type { HostKind, SettingsBundle, SettingsTabId } from "../shared/types.js";
import type { MobileSettingsView, SettingsAvailability, SettingsStateSnapshot } from "./types.js";

type SettingsListener = (snapshot: SettingsStateSnapshot) => void;

/**
 * All categories stay visible. Connectors are managed on Desktop, VS Code,
 * and Chrome, while Schedule is managed only in the Desktop app.
 */
export function getCategoryAvailability(tab: SettingsTabId, host: HostKind): SettingsAvailability {
  if (tab === "connectors" && host === "mobile") {
    return { desktopOnly: true, badgeLabel: "Runs on Work host" };
  }
  if (tab === "browser" && host === "mobile") {
    return { desktopOnly: true, badgeLabel: "Runs on Work host" };
  }
  if (tab === "schedule" && host !== "desktop") {
    return { desktopOnly: true, badgeLabel: "Desktop only" };
  }
  return { desktopOnly: false, badgeLabel: null };
}

/**
 * Pure state store coordinating Settings sidebar navigation and cached config bundle.
 */
export class SettingsStateManager {
  private state: SettingsStateSnapshot = {
    activeTab: "general",
    mobileView: "categories",
    loading: false,
    bundle: null,
    hostKind: "desktop",
  };
  private readonly listeners = new Set<SettingsListener>();

  public getSnapshot(): SettingsStateSnapshot {
    return { ...this.state };
  }

  public setHostKind(hostKind: HostKind): void {
    this.update({ hostKind });
  }

  public getActiveTab(): SettingsTabId {
    return this.state.activeTab;
  }

  public setActiveTab(activeTab: SettingsTabId): void {
    this.update({ activeTab });
  }

  public getMobileView(): MobileSettingsView {
    return this.state.mobileView;
  }

  public setMobileView(mobileView: MobileSettingsView): void {
    this.update({ mobileView });
  }

  public isLoading(): boolean {
    return this.state.loading;
  }

  public setLoading(loading: boolean): void {
    this.update({ loading });
  }

  public getBundle(): SettingsBundle | null {
    return this.state.bundle;
  }

  public setBundle(bundle: SettingsBundle | null): void {
    this.update({ bundle });
  }

  public subscribe(listener: SettingsListener): () => void {
    this.listeners.add(listener);
    return () => {
      this.listeners.delete(listener);
    };
  }

  public resetForTests(): void {
    this.state = {
      activeTab: "general",
      mobileView: "categories",
      loading: false,
      bundle: null,
      hostKind: "desktop",
    };
    this.notify();
  }

  private update(patch: Partial<SettingsStateSnapshot>): void {
    let changed = false;
    for (const key of Object.keys(patch) as Array<keyof SettingsStateSnapshot>) {
      if (this.state[key] !== patch[key]) {
        changed = true;
        break;
      }
    }
    if (!changed) {
      return;
    }
    this.state = { ...this.state, ...patch };
    this.notify();
  }

  private notify(): void {
    const snap = this.getSnapshot();
    for (const listener of this.listeners) {
      listener(snap);
    }
  }
}

export const settingsState = new SettingsStateManager();

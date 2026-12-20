/** Browser entry points share one URL parser and maintain independent sidebar tab IDs. */
import assert from "node:assert/strict";
import test from "node:test";
import {
  buildSearchQueryUrl,
  resolveBrowserAddress,
} from "../src/ts/right-sidebar/main-content/browser/address.js";
import { appState } from "../src/ts/shared/state.js";
import { buildRightSidebarDisplayModel, rightSidebarState } from "../src/ts/right-sidebar/state.js";

test("normalizes developer addresses and sends search text as an encoded query", () => {
  assert.equal(
    resolveBrowserAddress("localhost:5173/dashboard"),
    "http://localhost:5173/dashboard",
  );
  assert.equal(resolveBrowserAddress("127.0.0.1:4000"), "http://127.0.0.1:4000/");
  assert.equal(resolveBrowserAddress("[::1]:8080/demo"), "http://[::1]:8080/demo");
  assert.equal(resolveBrowserAddress("example.org/foo?a=1&b=2"), "https://example.org/foo?a=1&b=2");
  assert.equal(
    new URL(resolveBrowserAddress("webview & native dialogs")!).searchParams.get("q"),
    "webview & native dialogs",
  );
  assert.equal(resolveBrowserAddress("  "), null);
  assert.equal(
    buildSearchQueryUrl("operon rust", { search_engine: "duckduckgo", custom_search_url: "" }),
    "https://duckduckgo.com/?q=operon+rust",
  );
  assert.equal(
    buildSearchQueryUrl("operon rust", { search_engine: "bing", custom_search_url: "" }),
    "https://www.bing.com/search?q=operon+rust",
  );
  assert.equal(
    resolveBrowserAddress("operon rust", {
      search_engine: "custom",
      custom_search_url: "https://kagi.com/search?q={query}",
    }),
    "https://kagi.com/search?q=operon%20rust",
  );
});

test("rejects privileged schemes and URL credentials", () => {
  for (const address of [
    "file:///C:/private.txt",
    "javascript:alert(1)",
    "data:text/plain,hello",
    "https://user:secret@example.org",
  ]) {
    assert.throws(() => resolveBrowserAddress(address), /HTTP|credentials/);
  }
});

test("desktop Browser tabs keep distinct IDs and only the active tab receives its new title", () => {
  appState.initHostDefaults("desktop");
  try {
    const first = rightSidebarState.openTab({ kind: "browser" });
    const second = rightSidebarState.openTab({ kind: "browser", forceNew: true });
    assert.notEqual(first.id, second.id);
    rightSidebarState.updateTabTitle(second.id, "Documentation");
    assert.equal(rightSidebarState.getActiveTab()?.title, "Documentation");
    rightSidebarState.selectTab(first.id);
    assert.equal(rightSidebarState.getActiveTab()?.title, "Browser");
    rightSidebarState.closeTab(first.id);
    assert.equal(rightSidebarState.getActiveTab()?.id, second.id);

    for (const host of ["chrome", "mobile", "vscode"] as const) {
      appState.initHostDefaults(host);
      assert.throws(() => rightSidebarState.openTab({ kind: "browser" }), /Unsupported sidebar/);
      const model = buildRightSidebarDisplayModel(appState.getSnapshot(), [], 1000);
      assert.ok(!model.tabs.some(({ kind }) => kind === "browser"));
      assert.equal(
        model.quickActions.some(({ id }) => id === "browser"),
        host === "vscode",
      );
    }
  } finally {
    rightSidebarState.reset();
    appState.resetForTests();
  }
});

test("browser drawers align to their own controls and stay inside a narrow sidebar", async () => {
  const { panelBounds } =
    await import("../src/ts/right-sidebar/main-content/browser/panelController.js");
  const sidebar = { left: 600, right: 980, bottom: 720 };
  const site = panelBounds(sidebar, { left: 685, right: 711, bottom: 110 }, 205, "left", 1);
  const downloads = panelBounds(sidebar, { left: 854, right: 880, bottom: 110 }, 111, "right", 1);
  assert.equal(site.x, 622);
  assert.equal(downloads.x, 606);
  assert.equal(site.y, downloads.y);
  const narrow = panelBounds(
    { left: 740, right: 980, bottom: 230 },
    { left: 745, right: 770, bottom: 120 },
    205,
    "left",
    1.5,
  );
  assert.deepEqual(narrow, { x: 1119, y: 191, width: 342, height: 146 });
});

import assert from "node:assert/strict";
import http from "node:http";
import { execFile, spawn } from "node:child_process";
import path from "node:path";
import os from "node:os";
import { readFileSync, mkdtempSync, mkdirSync, existsSync, realpathSync, rmSync } from "node:fs";
import { fileURLToPath } from "node:url";

// Run on Windows after building the UI and operon-tauri + operon-bridge:
// node tests/browser/browser-desktop-smoke.mjs [path/to/operon-desktop.exe]
if (process.platform !== "win32") {
  console.log("SKIP: the native folder picker automation requires Windows.");
  process.exit(0);
}
const executable = path.resolve(process.argv[2] ?? "target/debug/operon-desktop.exe");
assert.ok(existsSync(executable), "Build operon-desktop before running this smoke test.");
async function run(scenario) {
  const temporary = mkdtempSync(path.join(os.tmpdir(), "operon-browser-test-"));
  const downloadFolder = path.join(temporary, "downloads");
  mkdirSync(downloadFolder);
  const debugListener = http.createServer();
  await new Promise((resolve) => debugListener.listen(0, "127.0.0.1", resolve));
  const debugPort = debugListener.address().port;
  await new Promise((resolve) => debugListener.close(resolve));

  const server = http.createServer((req, res) => {
    if (req.url === "/download") {
      res.setHeader("Content-Disposition", 'attachment; filename="browser-check.txt"');
      res.setHeader("Content-Type", "application/octet-stream");
      res.end("Browser download test");
      return;
    }
    res.setHeader("Content-Type", "text/html");
    const title = req.url === "/second" ? "Second page" : "Browser fixture";
    res.end(
      `<title>${title}</title><style>body{background:#103b83;color:#fff;margin:20px}button,a{display:block;margin:12px}</style><h1>${title}</h1><button onclick="window.clicked=true">Inspect me</button><a href="/second">Second page</a><a href="/download">Download fixture</a><a href="/second" target="_blank">Open new tab</a>`,
    );
  });
  await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
  const fixture = `http://127.0.0.1:${server.address().port}`;
  const desktop = spawn(executable, [], {
    windowsHide: true,
    stdio: "ignore",
    env: {
      ...process.env,
      OPERON_HOME: path.join(temporary, "operon"),
      WEBVIEW2_USER_DATA_FOLDER: path.join(temporary, "webview"),
      WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${debugPort} --remote-debugging-address=127.0.0.1`,
    },
  });
  const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

  async function until(fn, label) {
    for (let i = 0; i < 70; i++) {
      const result = await fn();
      if (result) return result;
      await sleep(150);
    }
    throw Error("Timed out: " + label);
  }

  async function pages() {
    return fetch(`http://127.0.0.1:${debugPort}/json/list`).then((res) => res.json());
  }
  async function connect(target) {
    const ws = new WebSocket(target.webSocketDebuggerUrl);
    await new Promise((resolve, reject) => {
      ws.addEventListener("open", resolve, { once: true });
      ws.addEventListener("error", reject, { once: true });
    });
    let seq = 0;
    const waiters = new Map();
    ws.addEventListener("message", ({ data }) => {
      const frame = JSON.parse(data);
      const cb = waiters.get(frame.id);
      if (cb) {
        waiters.delete(frame.id);
        cb(frame);
      }
    });
    const call = (method, params) =>
      new Promise((resolve, reject) => {
        const id = ++seq;
        const timer = setTimeout(() => {
          waiters.delete(id);
          reject(Error("Timed out: " + method));
        }, 12000);
        waiters.set(id, (frame) => {
          clearTimeout(timer);
          frame.error ? reject(Error(JSON.stringify(frame.error))) : resolve(frame.result);
        });
        ws.send(JSON.stringify({ method, id, params }));
      });
    const evaluate = async (expression) => {
      const result = await call("Runtime.evaluate", {
        expression,
        returnByValue: true,
        awaitPromise: true,
      });
      if (result.exceptionDetails)
        throw Error(result.result.description ?? JSON.stringify(result.exceptionDetails));
      return result.result.value;
    };
    return { ws, call, evaluate };
  }
  const clients = [];
  try {
    const target = await until(
      async () =>
        (await pages().catch(() => [])).find((page) => page.url.includes("tauri.localhost")),
      "app WebView",
    );
    const app = await connect(target);
    clients.push(app);
    const ev = app.evaluate;
    const rpc = (method, params) =>
      ev(`(async () => {
    const result = JSON.parse(await window.__TAURI_INTERNALS__.invoke('rpc_call', {
      payload: JSON.stringify({jsonrpc:'2.0',id:76,method:${JSON.stringify(method)},params:${JSON.stringify(params)}})
    }));
    if (result.error) throw Error(result.error.message);
    return result.result;
  })()`);
    await until(
      () =>
        ev(`(async () => {
    try {
      const {getRpc} = await import('/js/shared/rpc.js');
      return !!getRpc();
    } catch { return false; }
  })()`),
      "shared UI startup",
    );
    if (scenario === "resize-polish") {
      // Ask Windows which non-client action it resolves at the right frame edge.
      // This exercises native hit testing without moving the user's pointer.
      const script = `
Add-Type @"
using System;
using System.Runtime.InteropServices;
public static class OperonResizeSmoke {
    [StructLayout(LayoutKind.Sequential)]
    public struct Rect { public int Left, Top, Right, Bottom; }
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr hwnd, out Rect rect);
    [DllImport("user32.dll")] public static extern IntPtr SendMessage(IntPtr hwnd, uint msg, IntPtr w, IntPtr l);
}
"@
$window = (Get-Process -Id ${desktop.pid}).MainWindowHandle
$rect = New-Object OperonResizeSmoke+Rect
if ($window -eq 0 -or ![OperonResizeSmoke]::GetWindowRect($window, [ref]$rect)) { throw "Could not locate the test window" }
$x = $rect.Right - 2
$y = [int](($rect.Top + $rect.Bottom) / 2)
$point = ($x -band 65535) -bor (($y -band 65535) -shl 16)
[OperonResizeSmoke]::SendMessage($window, 0x84, [IntPtr]::Zero, [IntPtr]$point).ToInt64()
`;
      const hit = await new Promise((resolve, reject) => {
        execFile("powershell.exe", ["-NoProfile", "-NonInteractive", "-Command", script], { windowsHide: true, timeout: 10000 }, (error, stdout) => {
          if (error) reject(error);
          else resolve(Number(stdout.trim()));
        });
      });
      assert.equal(hit, 11, "Windows should resolve HTRIGHT for native resizing");
      console.log("PASS: Windows recognizes the native resize edge");
      return;
    }

    if (scenario === "share-polish") {
      // Exercise the native share RPC with fixture data. Opening the OS picker does
      // not send anything to an external recipient.
      assert.equal((await rpc("shell.share_file", {
        filename: "smoke-conversation.json",
        title: "Operon Share Smoke Test",
        content: JSON.stringify({ fixture: true }),
      })).supported, true);
      console.log("PASS: Windows opened the native JSON share sheet");
      return;
    }

    if (scenario === "session-polish") {
      // Use the seeded mock transcript for deterministic render and edit checks.
      const mockUrl = new URL(target.url);
      mockUrl.searchParams.set("mock", "1");
      await app.call("Page.navigate", { url: mockUrl.href });
      const waitForWorkspace = () =>
        until(
          () =>
            ev(`(async () => {
        if (!location.search.includes('mock=1')) return false;
        try { return !!(await import('/js/shared/rpc.js')).getRpc(); }
        catch { return false; }
      })()`).catch(() => false),
          "mock workspace ready",
        );
      await waitForWorkspace();
      const quote = () => ev("document.getElementById('empty-state-body')?.textContent");
      const firstQuote = await until(quote, "daily quote");
      const initialNavigation = await ev("performance.timeOrigin");
      await app.call("Page.reload");
      await until(
        () => ev(`performance.timeOrigin !== ${initialNavigation}`).catch(() => false),
        "quote page reloaded",
      );
      await waitForWorkspace();
      assert.equal(await until(quote, "daily quote after reload"), firstQuote);

      // Hold the send RPC open so the real composer must render the prompt from
      // optimistic state. No mocked model event can make the assertion pass.
      await ev(`(async () => {
        const { appState } = await import('/js/shared/state.js');
        const { getRpc } = await import('/js/shared/rpc.js');
        if (appState.getActiveSessionId() !== null) throw Error('Expected fresh workspace');
        const transport = getRpc();
        const original = transport.call.bind(transport);
        transport.call = (method, params) => {
          if (method !== 'session.send') return original(method, params);
          window.operonPolishSendStarted = true;
          return new Promise(() => {});
        };
        const input = document.getElementById('prompt-textarea');
        input.value = 'First prompt after restart';
        input.dispatchEvent(new Event('input', { bubbles: true }));
        document.getElementById('btn-input-send').click();
      })()`);
      await until(() => ev("window.operonPolishSendStarted"), "startup send RPC");
      assert.equal(await ev("document.querySelector('#messages-list .user-message-row')?.textContent.includes('First prompt after restart')"), true);

      for (const [id, kind] of [['terminal', 'terminal'], ['review', 'review'], ['files', 'explorer']]) {
        await ev(`document.getElementById('menu-item-view-${id}').click()`);
        assert.equal(await ev(`import('/js/right-sidebar/state.js').then(({rightSidebarState}) => rightSidebarState.getActiveTab()?.kind)`), kind);
        assert.equal(await ev(`document.getElementById('menu-item-view-${id}').getAttribute('aria-checked')`), "true");
      }
      console.log("PASS: first prompt visible before streaming and View actions opened their panels");
      // Reload to drop the intentionally unresolved mock send before the other checks.
      const polishNavigation = await ev("performance.timeOrigin");
      await app.call("Page.reload");
      await until(() => ev(`performance.timeOrigin !== ${polishNavigation}`).catch(() => false), "polish page reloaded");
      await waitForWorkspace();

      await ev(`import('/js/shared/state.js').then(({ appState }) => appState.openSettings('appearance'))`);
      await until(() => ev("!!document.querySelector('#toggle-app-line-numbers')"), "appearance settings");
      await ev(`(() => {
        const find = (name) => Array.from(document.querySelectorAll('.theme-preview-card'))
          .find((card) => card.querySelector('.theme-card-title')?.textContent === name);
        find('Zebra Striped').click();
        find('Boxed Grid').click();
        find('Inter').click();
      })()`);
      assert.deepEqual(
        await ev("[document.documentElement.dataset.tableTheme, document.documentElement.dataset.uiFont]"),
        ["boxed-grid", "inter"],
      );
      await until(() => ev(`import('/js/shared/rpc.js').then(async ({ getRpc }) => {
        const { app } = await getRpc().call('settings.get', {});
        return app.ui.table_theme === 'boxed-grid' && app.ui.ui_font === 'Inter';
      })`), "persisted appearance preferences after rapid changes");
      await ev(`import('/js/shared/state.js').then(({ appState }) => appState.setSettingsOpen(false))`);
      console.log("PASS: appearance changes apply immediately and persist in order");

      const query = (selector) => `document.querySelector(${JSON.stringify(selector)})`;
      const exists = (selector) => ev(`Boolean(${query(selector)})`);
      const click = (selector) => ev(`${query(selector)}.click()`);
      const labels = (selector) =>
        ev(`Array.from(document.querySelectorAll(
        '${selector} .right-sidebar-action-row, ${selector} .right-sidebar-section-title'
      ), row => row.textContent)`);
      await ev(`(async () => {
        const { appState } = await import('/js/shared/state.js');
        const { getRpc } = await import('/js/shared/rpc.js');
        const { sessions } = await getRpc().call('session.list', { mode: 'research' });
        appState.setActiveMode('research');
        appState.selectSession(sessions[0].id, null);
        appState.setRightSidebarOpen(true);
      })()`);
      await until(
        () => exists('#summary-panel section button[data-tooltip^="http"]'),
        "Research sources",
      );
      assert.equal(await ev("document.getElementById('summary-panel').hidden"), false);
      const research = ["Browser", "Side Chat", "Sources"];
      assert.deepEqual(await labels("#summary-panel"), research);
      assert.deepEqual(await labels("#right-sidebar-main"), research);
      // Inject four source rows into the loaded fixture to exercise the
      // compact cap and independent expansion in both navigation surfaces.
      await ev(`(async () => {
        const { appState } = await import('/js/shared/state.js');
        const { getRpc } = await import('/js/shared/rpc.js');
        const { messagesState } = await import('/js/main-content/messages/shared/state.js');
        const { session } = await getRpc().call('session.get', { session_id: appState.getActiveSessionId() });
        const source = session.sources[0];
        session.sources = Array.from({ length: 4 }, (_, i) => ({
          ...source, index: i + 1, title: 'Fixture source ' + (i + 1),
        }));
        messagesState.loadBundle(session);
      })()`);
      const countSources = (surface) =>
        ev(`document.querySelectorAll('${surface} section button.right-sidebar-item-row').length`);
      for (const surface of ["#summary-panel", "#right-sidebar-main"]) {
        assert.equal(await countSources(surface), 3);
        await click(`${surface} [aria-label="Show more in Sources"]`);
        assert.equal(await countSources(surface), 4);
        await click(`${surface} [aria-label="Show less in Sources"]`);
        assert.equal(await countSources(surface), 3);
      }
      assert.equal(await exists(".assistant-sources-strip"), false);
      await click("#btn-topbar-more");
      assert.equal(
        await ev(`${query(".topbar-more-menu")}.textContent.includes('Open in')`),
        false,
      );

      // Switching sessions resets the visible panels to the Work tools.
      await ev(`(async () => {
        const { appState } = await import('/js/shared/state.js');
        appState.setActiveMode('work');
        appState.selectSession('wrk_01J9X9A1B2C3D4E5F6G7H8J9K0', null);
        appState.setRightSidebarOpen(true);
      })()`);
      const mediaRow = '.session-media-row [aria-label="Preview architecture-wireframe.png"]';
      await until(() => exists(`#summary-panel ${mediaRow}`), "Work media loaded");
      const work = [
        "Open File",
        "Review",
        "Terminal",
        "Browser",
        "Side Question",
        "Artifacts",
        "Media",
        "Modified Files",
      ];
      assert.deepEqual(await labels("#summary-panel"), work);
      assert.deepEqual(await labels("#right-sidebar-main"), work);
      const sidebarGlyph = () =>
        ev(`getComputedStyle(${query("#btn-topbar-right-sidebar .ui-icon")}).maskImage`);
      const openGlyph = await sidebarGlyph();
      assert.equal(
        await ev(`getComputedStyle(${query("#btn-topbar-right-sidebar")}).backgroundColor`),
        "rgba(0, 0, 0, 0)",
      );
      await click("#btn-topbar-right-sidebar");
      assert.notEqual(await sidebarGlyph(), openGlyph);

      // Paste a real PNG into the composer, then inspect and dismiss the modal.
      await ev(`(async () => {
        window.transferTestFile = (selector, file, event) => {
          const data = new DataTransfer();
          data.items.add(file);
          document.querySelector(selector).dispatchEvent(event === 'paste'
            ? new ClipboardEvent('paste', { bubbles: true, cancelable: true, clipboardData: data })
            : new DragEvent('drop', { bubbles: true, cancelable: true, dataTransfer: data }));
        };
        const canvas = document.createElement('canvas');
        const png = await new Promise(resolve => canvas.toBlob(resolve));
        transferTestFile('#prompt-textarea', new File([png], 'draft.png', { type: 'image/png' }), 'paste');
      })()`);
      await until(
        () => ev(`${query("#input-attachments img")}?.naturalWidth`),
        "draft PNG thumbnail",
      );
      assert.deepEqual(
        await ev(`(() => {
        const thumbnail = ${query("#input-attachments .attachment-thumbnail")};
        const { width, height } = thumbnail.getBoundingClientRect();
        return [width, height, thumbnail.parentElement.textContent];
      })()`),
        [60, 60, ""],
      );
      await click("#input-attachments .attachment-thumbnail");
      await until(() => ev(`${query("dialog[open] img")}?.naturalWidth`), "expanded image");
      assert.ok(
        await ev(
          `Math.abs(${query("dialog[open]")}.getBoundingClientRect().width / innerWidth - .85) < .01`,
        ),
      );
      await click("dialog[open] .attachment-preview-close");
      assert.equal(await exists("dialog[open]"), false);
      await click("#input-attachments .attachment-thumbnail");
      await until(() => exists("dialog[open]"), "reopened attachment preview");
      await app.call("Input.dispatchMouseEvent", {
        type: "mousePressed",
        x: 3,
        y: 3,
        button: "left",
        clickCount: 1,
      });
      await app.call("Input.dispatchMouseEvent", {
        type: "mouseReleased",
        x: 3,
        y: 3,
        button: "left",
        clickCount: 1,
      });
      await until(
        async () => !(await exists("dialog[open]")),
        "backdrop closed attachment preview",
      );
      await click("#input-attachments .attachment-tile-remove");

      await ev(`Array.from(document.querySelectorAll('.user-message-row'))
        .find(row => row.textContent.includes('architecture-wireframe.png'))
        .querySelector('[aria-label="Edit & resend prompt"]').click()`);
      await until(
        () => exists('.user-edit-container [aria-label="Preview architecture-wireframe.png"]'),
        "retained edit attachment",
      );
      await ev(
        `transferTestFile('.user-edit-container', new File(['notes'], 'notes.txt', {type:'text/plain'}), 'drop')`,
      );
      await until(
        () => ev("document.querySelectorAll('.user-edit-container .attachment-tile').length === 2"),
        "file dropped on inline editor",
      );
      await click(".user-edit-container .btn-user-edit-save");
      await until(
        () => exists('#summary-panel [aria-label="Delete notes.txt from session"]:enabled'),
        "edited prompt saved",
      );
      await click('#summary-panel [aria-label="Delete architecture-wireframe.png from session"]');
      await until(
        async () => !(await exists(`#summary-panel ${mediaRow}`)),
        "removed media no longer in summary",
      );
      await click("#btn-topbar-right-sidebar");
      assert.equal(await exists(`#right-sidebar-main ${mediaRow}`), false);
      assert.equal(
        await exists('#right-sidebar-main .session-media-row [aria-label="Preview notes.txt"]'),
        true,
      );
      console.log(
        "PASS: Research and Work summary parity, attachment preview/edit/delete, and sidebar state glyph",
      );
      return;
    }
    await rpc("system.ping", {});
    // Navigate through the same Markdown link handler used by assistant replies.
    // Starting with the sidebar closed also checks that in-app links reveal it.
    await ev(`(async () => {
      const {appState} = await import('/js/shared/state.js');
      appState.setRightSidebarOpen(false);
      const {renderMarkdownIntoElement} = await import('/js/main-content/messages/markdown/markdown.js');
      const message = document.createElement('div');
      document.body.append(message);
      renderMarkdownIntoElement(message, '[Browser fixture](${fixture}/)');
      message.querySelector('a').click();
      message.remove();
    })()`);
    await until(
      () =>
        ev(
          `document.querySelector('.browser-address input')?.value.startsWith('${fixture}') && Array.from(document.querySelectorAll('[role=tab]')).some(e=>e.innerText.includes('Browser fixture'))`,
        ),
      "toolbar committed URL and page title",
    );
    const active = await ev(`document.querySelector('.browser-toolbar').dataset.browserTab`);
    const page = await until(
      async () => (await pages()).find((page) => page.url.startsWith(fixture + "/")),
      "child engine target",
    );
    const child = await connect(page);
    clients.push(child);
    await until(async () => {
      const size = await child.evaluate("[innerWidth,innerHeight]");
      return size[0] > 100 && size[1] > 100;
    }, "native bounds");
    if (scenario === "panels") {
      await until(
        () => child.evaluate("document.visibilityState === 'visible'"),
        "fixture tab visible",
      );
      // Check the overlays with the original fixture tab active.
      {
        const size = await child.evaluate("[innerWidth,innerHeight]");
        const popup = async (button) => {
          await ev(
            `document.querySelector(${JSON.stringify('[aria-label="' + button + '"]')}).click()`,
          );
          const item = await until(
            async () => (await pages()).find((page) => page.url.includes("browser-panel.html")),
            button + " native overlay",
          );
          const panel = await connect(item);
          clients.push(panel);
          await until(
            () => panel.evaluate(`!!document.querySelector('#browser-panel h1')`),
            button + " renderer",
          );
          assert.equal(
            await panel.evaluate("getComputedStyle(document.documentElement, '::-webkit-scrollbar').width"),
            "6px",
          );
          assert.deepEqual(await child.evaluate("[innerWidth,innerHeight]"), size);
          assert.equal(await child.evaluate("document.visibilityState"), "visible");
          return panel;
        };
        const closePopup = async (panel) => {
          await panel
            .evaluate(`document.querySelector('[aria-label="Close"]').click(); true`)
            .catch(() => {});
          await until(
            async () => !(await pages()).some((page) => page.url.includes("browser-panel.html")),
            "native overlay dismissed",
          );
        };
        const download = await popup("Downloads");
        await until(
          () =>
            download.evaluate("/Downloads.*No recent downloads/s.test(document.body.innerText)"),
          "download history in overlay",
        );
        await closePopup(download);
        console.log(
          "PASS: Downloads is a separate overlay and the page stays live at its original bounds",
        );
        await child.evaluate(
          `localStorage.setItem('operon-fixture','a'); document.cookie='operon-fixture=a; path=/'; true`,
        );
        const site = await popup("View site information");
        assert.match(
          await site.evaluate("document.body.innerText"),
          /Cookies and site data.*Site permissions/s,
        );
        await site.evaluate(
          `document.querySelector('[aria-label="Site permissions"]').click(); true`,
        );
        await until(
          () => site.evaluate(`document.body.innerText.includes('Location')`),
          "actual site permissions",
        );
        await site.evaluate(`document.querySelector('[aria-label="Back"]').click(); true`);
        await until(
          () => site.evaluate(`!!document.querySelector('[aria-label="Cookies and site data"]')`),
          "site menu restored",
        );
        await site.evaluate(
          `document.querySelector('[aria-label="Cookies and site data"]').click(); true`,
        );
        await until(
          () =>
            site.evaluate(`!!document.querySelector('[aria-label="Clear cookies and site data"]')`),
          "site-data action",
        );
        await site.evaluate(
          `document.querySelector('[aria-label="Clear cookies and site data"]').click(); true`,
        );
        await until(
          () =>
            site.evaluate(`document.body.innerText.includes('data cleared')`).catch(() => false),
          "clear result",
        );
        await until(
          () =>
            child
              .evaluate(
                `!document.cookie.includes('operon-fixture') && localStorage.getItem('operon-fixture') === null`,
              )
              .catch(() => false),
          "site cookie and local storage removed",
        );
        await closePopup(site);
        console.log(
          "PASS: Site information shows permissions and clears the fixture cookie and local storage",
        );
        await ev(`document.querySelector('#btn-right-sidebar-new-tab').click()`);
        assert.equal(await ev(`!!document.querySelector('.browser-toolbar')`), false);
        await ev(`document.querySelector('[data-right-sidebar-action="browser"]').click()`);
        const next = await until(
          () => ev(`document.querySelector('.browser-toolbar')?.dataset.browserTab`),
          "new Browser tab",
        );
        assert.notEqual(next, active);
        await until(
          () =>
            ev(
              `document.querySelector('.browser-address input')?.value.includes('www.google.com')`,
            ),
          "Google homepage URL",
        );
        assert.equal((await rpc("browser.state", { tabId: active })).title, "Browser fixture");
        console.log(
          "PASS: plus opens the chooser and a new Browser starts at Google without replacing the prior tab",
        );
      }
      return;
    }
    assert.equal(await child.evaluate("getComputedStyle(document.documentElement, '::-webkit-scrollbar').width"), "6px");
    assert.equal(await ev("getComputedStyle(document.documentElement, '::-webkit-scrollbar').width"), "6px");
    console.log("PASS: embedded fixture and native viewport dimensions use shared scrollbars");
    assert.equal(
      await child.evaluate(`(async()=> {
    try {
      await window.__TAURI_INTERNALS__.invoke('rpc_call',{payload:'{"jsonrpc":"2.0","method":"system.ping","id":1}'});
      return 'allowed';
    } catch {
      return 'denied';
    }
  })()`),
      "denied",
    );
    console.log("PASS: embedded web content cannot invoke Operon IPC");
    await ev(`document.querySelector('[aria-label="Add screenshot to conversation"]').click()`);
    await until(
      () =>
        ev(
          `document.querySelector('#input-attachments [aria-label="Preview browser-screenshot.png"] img')?.naturalWidth > 0`,
        ),
      "browser screenshot added to composer",
    );
    console.log("PASS: native viewport capture in conversation draft");
    await ev(`document.querySelector('[aria-label="Inspect element to comment"]').click()`);
    await sleep(650);
    const rect = await child.evaluate(`(() => {
    const rect = document.querySelector("button").getBoundingClientRect();
    return {x:rect.x + 5,y:rect.y + 5};
  })()`);
    await child.call("Input.dispatchMouseEvent", {
      type: "mousePressed",
      button: "left",
      clickCount: 1,
      ...rect,
    });
    await child.call("Input.dispatchMouseEvent", {
      type: "mouseReleased",
      button: "left",
      clickCount: 1,
      ...rect,
    });
    await until(
      () => ev(`document.querySelector('#prompt-textarea')?.value.includes('Inspect me')`),
      "element comment",
    );
    assert.equal(await child.evaluate("window.clicked === true"), false);
    console.log("PASS: picker drafts a comment without clicking the page button");
    await child.evaluate(`document.querySelector('a').click(); true`).catch(() => {});
    await until(
      async () => (await rpc("browser.state", { tabId: active })).url.endsWith("/second"),
      "in-page navigation",
    );
    await until(
      () => ev(`document.querySelector('[aria-label="Back"]').disabled === false`),
      "back toolbar enabled",
    );
    await ev(`document.querySelector('[aria-label="Back"]').click()`);
    await until(
      async () => (await rpc("browser.state", { tabId: active })).url === fixture + "/",
      "back history",
    );
    console.log("PASS: page navigation and back history");
    await ev(`(async () => {
    const {openBrowser} = await import('/js/right-sidebar/main-content/browser/browser.js');
    openBrowser('${fixture}/second');
  })()`);
    const next = await ev(`document.querySelector('.browser-toolbar').dataset.browserTab`);
    assert.notEqual(next, active);
    const nextState = await until(async () => {
      const state = await rpc("browser.state", { tabId: next }).catch(() => null);
      return state?.title === "Second page" && state;
    }, "second browser tab");
    assert.equal(nextState.back, false);
    assert.equal((await rpc("browser.state", { tabId: active })).forward, true);
    assert.equal(typeof (await rpc("window.is_maximized", {})).maximized, "boolean");
    console.log("PASS: browser tabs keep independent native history and application window IPC");

    await ev(`(async () => {
    const {rightSidebarState} = await import('/js/right-sidebar/state.js');
    rightSidebarState.selectTab(${JSON.stringify(active)});
  })()`);
    const triggerDownload = async () => {
      const point = await child.evaluate(`(() => {
      const rect = document.querySelector('a[href="/download"]').getBoundingClientRect();
      return { x:rect.x+8,y:rect.y+rect.height/2 };
    })()`);
      await child.call("Input.dispatchMouseEvent", {
        type: "mousePressed",
        button: "left",
        clickCount: 1,
        ...point,
      });
      await child.call("Input.dispatchMouseEvent", {
        type: "mouseReleased",
        button: "left",
        clickCount: 1,
        ...point,
      });
    };
    const pickerCheck = new Promise((resolve, reject) =>
      execFile(
        "powershell.exe",
        [
          "-NoProfile",
          "-NonInteractive",
          "-Command",
          readFileSync(
            path.join(path.dirname(fileURLToPath(import.meta.url)), "browser-cancel-picker.ps1"),
            "utf8",
          ).trimStart(),
        ],
        {
          env: {
            ...process.env,
            OPERON_BROWSER_SMOKE_PID: String(desktop.pid),
            OPERON_BROWSER_TEST_DOWNLOAD_DIR: downloadFolder,
          },
        },
        (error, stdout) => (error ? reject(Error(stdout + error.message)) : resolve(stdout.trim())),
      ),
    );
    pickerCheck.catch(console.error);
    await triggerDownload();
    console.log("DOWNLOAD_PICKER_PENDING");
    assert.match(await pickerCheck, /dismissed native picker/);
    const result = await until(async () => {
      const list = await rpc("browser.downloads", {});
      return list.at(0);
    }, "native download choice");
    assert.equal(result.status, "cancelled");
    console.log("PASS: download record after native folder picker", result.status);
    const choose = new Promise((resolve, reject) =>
      execFile(
        "powershell.exe",
        [
          "-NoProfile",
          "-NonInteractive",
          "-Command",
          readFileSync(
            path.join(path.dirname(fileURLToPath(import.meta.url)), "browser-save-picker.ps1"),
            "utf8",
          ).trimStart(),
        ],
        {
          env: {
            ...process.env,
            OPERON_BROWSER_SMOKE_PID: String(desktop.pid),
            OPERON_BROWSER_TEST_DOWNLOAD_DIR: downloadFolder,
          },
        },
        (error, stdout) =>
          error ? reject(Error(error.stderr ?? error.message)) : resolve(stdout.trim()),
      ),
    );
    choose.catch(() => {});
    await triggerDownload();
    assert.match(await choose, /selected temporary download folder/);
    await until(
      async () =>
        (await rpc("browser.downloads", {})).find(
          (download) => download.id !== result.id && download.status === "completed",
        ),
      "second download completion",
    );
    assert.equal(
      readFileSync(path.join(downloadFolder, "browser-check.txt"), "utf8"),
      "Browser download test",
    );
    console.log("PASS: the second download prompts again and saves into the selected folder");
  } finally {
    const host = clients[0];
    if (host)
      await Promise.race([
        host
          .evaluate(
            `window.__TAURI_INTERNALS__.invoke('rpc_call', {
    payload: JSON.stringify({jsonrpc:'2.0',id:77,method:'window.exit',params:{}})
  })`,
          )
          .catch(() => {}),
        sleep(1000),
      ]);
    for (const client of clients) client.ws.close();
    server.close();
    if (desktop.exitCode === null) desktop.kill();
    try {
      const resolved = realpathSync(temporary);
      if (
        path.dirname(resolved) === realpathSync(os.tmpdir()) &&
        path.basename(resolved).startsWith("operon-browser-test-")
      ) {
        rmSync(resolved, { recursive: true, force: true });
      }
    } catch {
      /* WebView2 can briefly retain profile files. */
    }
  }
}

const scenarios = process.argv[3] ? [process.argv[3]] : ["session-polish", "panels", "browser"];
for (const scenario of scenarios) await run(scenario);

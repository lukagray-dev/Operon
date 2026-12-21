/**
 * Chrome / Edge MV3 background service worker for Operon.
 *
 * - Opens the Operon Side Panel when the user clicks the toolbar action icon.
 * - Maintains a persistent `chrome.runtime.connectNative("dev.operon.host")` port
 *   to `operon --native-messaging`, correlating JSON-RPC 2.0 replies by `id`,
 *   broadcasting unsolicited `storage.changed` / `session.event` notifications to
 *   all open Side Panel and Settings extension pages, and executing incoming
 *   reverse-RPC `browser.call` requests via `chrome.tabs` and `chrome.scripting`.
 * - Intercepts `shell.open_settings` and `shell.open_external` cleanly.
 */

const NATIVE_HOST_NAME = "dev.operon.host";
const RPC_REQUEST_TYPE = "operon.rpc.v2";
const MAX_SCREENSHOT_BASE64_CHARS = 650_000;

/** @type {chrome.runtime.Port | null} */
let nativePort = null;

/** @type {Map<string, { pageId: number | string, respond: Function }>} */
const pendingRequests = new Map();
let nextNativeRequestId = 1;

class BrowserRpcError extends Error {
  /**
   * @param {string} kind
   * @param {string} message
   * @param {string=} context
   * @param {string=} hint
   */
  constructor(kind, message, context, hint) {
    super(message);
    this.kind = kind;
    this.context = context;
    this.hint = hint;
  }
}

function toIdKey(id) {
  if (typeof id === "number" && Number.isFinite(id)) {
    return `n:${id}`;
  }
  if (typeof id === "string" && id.length > 0) {
    return `s:${id}`;
  }
  return null;
}

function rejectAllPending(reason) {
  for (const [key, { respond }] of pendingRequests.entries()) {
    pendingRequests.delete(key);
    respond({ ok: false, error: reason });
  }
}

function broadcastNotification(notification) {
  chrome.runtime
    .sendMessage({
      type: "operon.rpc.notification",
      payload: JSON.stringify(notification),
    })
    .catch(() => {
      // The Side Panel and Settings tabs may both be closed.
    });
}

function assertHttpUrl(rawUrl) {
  let parsed;
  try {
    parsed = new URL(String(rawUrl || "").trim());
  } catch {
    throw new BrowserRpcError("invalid_url", `Invalid URL: '${rawUrl}'`);
  }
  if (parsed.protocol !== "http:" && parsed.protocol !== "https:") {
    throw new BrowserRpcError(
      "invalid_url",
      `Unsupported URL scheme '${parsed.protocol}': only http:// and https:// are permitted.`,
    );
  }
  return parsed.toString();
}

function isInspectableWebUrl(url) {
  return typeof url === "string" && (url.startsWith("http://") || url.startsWith("https://"));
}

async function resolveTargetTab(tabId, requireHttp = false) {
  let tab = null;
  if (typeof tabId === "number" && Number.isFinite(tabId)) {
    try {
      tab = await chrome.tabs.get(tabId);
    } catch {
      throw new BrowserRpcError("tab_not_found", `Browser tab ${tabId} was not found.`);
    }
  } else {
    const focused = await chrome.tabs.query({ active: true, lastFocusedWindow: true });
    tab = focused[0] ?? (await chrome.tabs.query({ active: true }))[0] ?? null;
  }

  if (!tab || typeof tab.id !== "number") {
    throw new BrowserRpcError("no_active_tab", "No active browser tab is currently open.");
  }

  if (requireHttp && !isInspectableWebUrl(tab.url || "")) {
    throw new BrowserRpcError(
      "no_active_tab",
      `Tab ${tab.id} (${tab.url || "blank"}) is not an inspectable http:// or https:// page.`,
      "Chrome blocks scripting on internal chrome://, edge://, or extension pages.",
      "Use `browser_tabs` (action='open' or 'switch') or `browser_navigate` to open an https:// page first.",
    );
  }

  return tab;
}

async function mapAllTabs(preferredActiveId = null) {
  const all = await chrome.tabs.query({});
  const focused = await chrome.tabs.query({ active: true, lastFocusedWindow: true });
  const activeId = preferredActiveId ?? focused[0]?.id ?? all.find((t) => t.active)?.id ?? null;

  const tabs = all
    .filter((t) => typeof t.id === "number")
    .map((t) => ({
      id: t.id,
      title: t.title || t.url || "",
      url: t.url || "",
      active: t.id === activeId,
    }));

  return { tabs, active_tab_id: activeId };
}

function waitForTabLoad(tabId, timeoutMs = 10_000) {
  return new Promise((resolve) => {
    let settled = false;
    const finish = () => {
      if (settled) return;
      settled = true;
      chrome.tabs.onUpdated.removeListener(onUpdated);
      clearTimeout(timer);
      setTimeout(resolve, 250);
    };
    const onUpdated = (updatedTabId, changeInfo) => {
      if (updatedTabId === tabId && changeInfo.status === "complete") {
        finish();
      }
    };
    const timer = setTimeout(finish, timeoutMs);
    chrome.tabs.onUpdated.addListener(onUpdated);
  });
}

async function runInTab(tabId, func, args = []) {
  try {
    const results = await chrome.scripting.executeScript({
      target: { tabId },
      func,
      args,
    });
    if (!results || results.length === 0) {
      throw new BrowserRpcError("host_error", "Scripting execution returned no result.");
    }
    return results[0].result;
  } catch (err) {
    if (err instanceof BrowserRpcError) throw err;
    throw new BrowserRpcError(
      "host_error",
      `Failed to execute page script on tab ${tabId}: ${err instanceof Error ? err.message : String(err)}`,
    );
  }
}

async function captureBoundedScreenshot(tab) {
  if (!tab.active) {
    await chrome.tabs.update(tab.id, { active: true });
  }
  const dataUrl = await chrome.tabs.captureVisibleTab(tab.windowId, { format: "png" });
  const base64Part = dataUrl.split(",")[1] || "";
  if (base64Part.length <= MAX_SCREENSHOT_BASE64_CHARS) {
    return { base64: base64Part, mimeType: "image/png" };
  }

  // Downscale via OffscreenCanvas + JPEG compression so frame stays well below Chrome's 1 MiB limit.
  const blob = await (await fetch(dataUrl)).blob();
  const bitmap = await createImageBitmap(blob);
  const scale = Math.min(1, 1280 / Math.max(1, bitmap.width));
  const width = Math.max(1, Math.round(bitmap.width * scale));
  const height = Math.max(1, Math.round(bitmap.height * scale));
  const canvas = new OffscreenCanvas(width, height);
  const ctx = canvas.getContext("2d");
  if (!ctx) {
    bitmap.close();
    return { base64: null, mimeType: null };
  }
  ctx.drawImage(bitmap, 0, 0, width, height);
  bitmap.close();

  for (const quality of [0.82, 0.65, 0.45]) {
    const jpgBlob = await canvas.convertToBlob({ type: "image/jpeg", quality });
    const bytes = new Uint8Array(await jpgBlob.arrayBuffer());
    let bin = "";
    const chunk = 0x8000;
    for (let i = 0; i < bytes.length; i += chunk) {
      bin += String.fromCharCode(...bytes.subarray(i, i + chunk));
    }
    const b64 = btoa(bin);
    if (b64.length <= MAX_SCREENSHOT_BASE64_CHARS) {
      return { base64: b64, mimeType: "image/jpeg" };
    }
  }
  return { base64: null, mimeType: null };
}

// ── Page-injected DOM functions (MV3 CSP-safe; no string eval) ──────────────

function pageClearRefs() {
  if (window.__operonBrowserRefs instanceof Map) {
    window.__operonBrowserRefs.clear();
  }
  return { title: document.title || location.href, url: location.href };
}

function pageSnapshot(maxChars) {
  const INTERACTIVE_SELECTOR = [
    "a[href]",
    "button",
    'input:not([type="hidden"])',
    "textarea",
    "select",
    '[contenteditable="true"]',
    '[role="button"]',
    '[role="link"]',
    '[role="textbox"]',
    '[role="combobox"]',
    '[role="checkbox"]',
    '[role="radio"]',
    '[role="switch"]',
    '[role="tab"]',
    '[role="menuitem"]',
    '[role="option"]',
    '[tabindex]:not([tabindex="-1"])',
  ].join(",");

  const cleanText = (v) => String(v || "").replace(/\s+/g, " ").trim();

  const isVisible = (el) => {
    if (!el || !el.isConnected) return false;
    const style = window.getComputedStyle(el);
    if (!style || style.display === "none" || style.visibility === "hidden" || style.opacity === "0") {
      return false;
    }
    const rect = el.getBoundingClientRect();
    return rect.width > 0 || rect.height > 0 || el.getClientRects().length > 0;
  };

  const resolveRole = (el) => {
    const explicit = (el.getAttribute("role") || "").trim().toLowerCase();
    if (explicit) return explicit;
    const tag = el.tagName.toLowerCase();
    if (tag === "a") return "link";
    if (tag === "button") return "button";
    if (tag === "textarea") return "textbox";
    if (tag === "select") return "combobox";
    if (tag === "input") {
      const t = (el.getAttribute("type") || "text").toLowerCase();
      if (t === "checkbox") return "checkbox";
      if (t === "radio") return "radio";
      if (t === "submit" || t === "reset" || t === "button") return "button";
      return "textbox";
    }
    if (el.isContentEditable) return "textbox";
    return "generic";
  };

  const resolveName = (el) => {
    const aria = cleanText(el.getAttribute("aria-label"));
    if (aria) return aria;
    const labelledBy = cleanText(el.getAttribute("aria-labelledby"));
    if (labelledBy) {
      const joined = labelledBy
        .split(/\s+/)
        .map((id) => {
          const node = document.getElementById(id);
          return node ? cleanText(node.innerText || node.textContent) : "";
        })
        .filter(Boolean)
        .join(" ");
      if (joined) return joined;
    }
    if (el.id) {
      try {
        const lbl = document.querySelector(`label[for="${CSS.escape(el.id)}"]`);
        if (lbl) {
          const txt = cleanText(lbl.innerText || lbl.textContent);
          if (txt) return txt;
        }
      } catch {}
    }
    const parentLabel = el.closest("label");
    if (parentLabel) {
      const clone = parentLabel.cloneNode(true);
      clone.querySelectorAll("input,select,textarea").forEach((n) => n.remove());
      const txt = cleanText(clone.innerText || clone.textContent);
      if (txt) return txt;
    }
    const placeholder = cleanText(el.getAttribute("placeholder"));
    if (placeholder) return placeholder;
    const nameAttr = cleanText(el.getAttribute("name"));
    const inner = cleanText(el.innerText || el.textContent);
    if (inner) return inner.slice(0, 120);
    const titleAttr = cleanText(el.getAttribute("title") || el.getAttribute("alt"));
    if (titleAttr) return titleAttr;
    if (el.tagName.toLowerCase() === "input" && (el.type === "submit" || el.type === "button")) {
      return cleanText(el.value) || "Submit";
    }
    return nameAttr || "";
  };

  const collectElements = (root, out, seen) => {
    const nodes = root.querySelectorAll(INTERACTIVE_SELECTOR);
    for (const el of nodes) {
      if (seen.has(el)) continue;
      seen.add(el);
      if (isVisible(el)) out.push(el);
      if (out.length >= 250) return;
    }
    const all = root.querySelectorAll("*");
    for (const host of all) {
      if (host.shadowRoot) {
        collectElements(host.shadowRoot, out, seen);
        if (out.length >= 250) return;
      }
    }
  };

  const found = [];
  collectElements(document, found, new Set());
  const refMap = new Map();
  const elements = [];

  for (let i = 0; i < found.length; i += 1) {
    const el = found[i];
    const ref = `e${i + 1}`;
    refMap.set(ref, el);
    const role = resolveRole(el);
    const name = resolveName(el);
    const tag = el.tagName.toLowerCase();
    const inputType = tag === "input" ? (el.getAttribute("type") || "text").toLowerCase() : "";

    let value = null;
    if (tag === "input" || tag === "textarea") {
      if (inputType === "password") {
        value = el.value ? "••••" : "";
      } else if (inputType !== "checkbox" && inputType !== "radio") {
        value = String(el.value ?? "");
      }
    } else if (tag === "select") {
      const selOpt = el.options && el.selectedIndex >= 0 ? el.options[el.selectedIndex] : null;
      value = selOpt ? cleanText(selOpt.text || selOpt.value) : String(el.value ?? "");
    } else if (el.isContentEditable) {
      value = cleanText(el.textContent).slice(0, 200);
    }

    let checked = null;
    if (role === "checkbox" || role === "radio" || role === "switch") {
      if (typeof el.checked === "boolean") {
        checked = el.checked;
      } else {
        const ariaChecked = el.getAttribute("aria-checked");
        if (ariaChecked === "true" || ariaChecked === "false") {
          checked = ariaChecked === "true";
        }
      }
    }

    const required = Boolean(el.required || el.getAttribute("aria-required") === "true");
    const disabled = Boolean(el.disabled || el.getAttribute("aria-disabled") === "true");
    const options =
      tag === "select" && el.options
        ? Array.from(el.options)
            .slice(0, 25)
            .map((o) => cleanText(o.text || o.value))
            .filter(Boolean)
        : [];

    elements.push({ ref, role, name, value, checked, required, disabled, options });
  }

  window.__operonBrowserRefs = refMap;

  const rawBody = document.body ? document.body.innerText || document.body.textContent || "" : "";
  const normalizedText = rawBody
    .split(/\r?\n/)
    .map((line) => line.replace(/[ \t]+/g, " ").trim())
    .filter(Boolean)
    .join("\n");

  const budget = Math.max(1000, Math.min(50000, Number(maxChars) || 15000));
  const approxTreeChars = elements.length * 64;
  const textBudget = Math.max(400, budget - Math.min(budget - 400, approxTreeChars));
  const truncated = normalizedText.length > textBudget;
  const page_text = truncated ? normalizedText.slice(0, textBudget) : normalizedText;

  return {
    title: document.title || location.href,
    url: location.href,
    elements,
    page_text,
    truncated,
  };
}

function pageClick(ref, pressEnter) {
  const map = window.__operonBrowserRefs;
  const el = map instanceof Map ? map.get(ref) : null;
  if (!el || !el.isConnected) {
    return { ok: false, stale: true, error: `Element ref [${ref}] is missing or detached.` };
  }

  const clean = (v) => String(v || "").replace(/\s+/g, " ").trim();
  const role = (el.getAttribute("role") || el.tagName.toLowerCase()).toLowerCase();
  const label = clean(
    el.getAttribute("aria-label") ||
      el.getAttribute("placeholder") ||
      el.innerText ||
      el.textContent ||
      el.value ||
      ref,
  ).slice(0, 120);

  el.scrollIntoView({ block: "center", inline: "center", behavior: "instant" });
  if (typeof el.focus === "function") {
    el.focus({ preventScroll: true });
  }
  if (typeof el.click === "function") {
    el.click();
  } else {
    el.dispatchEvent(new MouseEvent("click", { bubbles: true, cancelable: true, view: window }));
  }

  if (pressEnter) {
    const opts = { key: "Enter", code: "Enter", keyCode: 13, which: 13, bubbles: true, cancelable: true };
    el.dispatchEvent(new KeyboardEvent("keydown", opts));
    el.dispatchEvent(new KeyboardEvent("keypress", opts));
    el.dispatchEvent(new KeyboardEvent("keyup", opts));
    if (el.form && typeof el.form.requestSubmit === "function") {
      try {
        el.form.requestSubmit();
      } catch {}
    }
  }

  return { ok: true, stale: false, role, label, current_url: location.href };
}

function pageFill(fields) {
  const map = window.__operonBrowserRefs;
  const clean = (v) => String(v || "").replace(/\s+/g, " ").trim();

  const resolveLabel = (el, fallbackRef) => {
    const aria = clean(el.getAttribute("aria-label"));
    if (aria) return aria;
    if (el.id) {
      try {
        const lbl = document.querySelector(`label[for="${CSS.escape(el.id)}"]`);
        if (lbl && clean(lbl.textContent)) return clean(lbl.textContent);
      } catch {}
    }
    const pLbl = el.closest("label");
    if (pLbl && clean(pLbl.textContent)) return clean(pLbl.textContent).slice(0, 80);
    return clean(el.getAttribute("placeholder") || el.getAttribute("name") || fallbackRef);
  };

  const setNativeValue = (el, val) => {
    const proto =
      el.tagName === "TEXTAREA" ? window.HTMLTextAreaElement.prototype : window.HTMLInputElement.prototype;
    const desc = Object.getOwnPropertyDescriptor(proto, "value");
    if (desc && typeof desc.set === "function") {
      desc.set.call(el, val);
    } else {
      el.value = val;
    }
  };

  const outcomes = [];
  for (const item of fields) {
    const ref = item.ref;
    const val = String(item.value ?? "");
    const el = map instanceof Map ? map.get(ref) : null;
    if (!el || !el.isConnected) {
      outcomes.push({
        ref,
        role: "unknown",
        label: ref,
        ok: false,
        selected_value: null,
        error: `Element ref [${ref}] is stale or detached; run browser_snapshot again.`,
      });
      continue;
    }

    const tag = el.tagName.toLowerCase();
    const role = (el.getAttribute("role") || (tag === "select" ? "combobox" : "textbox")).toLowerCase();
    const label = resolveLabel(el, ref);

    if (el.disabled) {
      outcomes.push({
        ref,
        role,
        label,
        ok: false,
        selected_value: null,
        error: "Target element is disabled.",
      });
      continue;
    }

    try {
      el.scrollIntoView({ block: "center", inline: "center", behavior: "instant" });
      if (typeof el.focus === "function") el.focus({ preventScroll: true });

      if (tag === "select") {
        const opts = Array.from(el.options || []);
        const lower = val.trim().toLowerCase();
        const match =
          opts.find((o) => o.value.trim().toLowerCase() === lower) ||
          opts.find((o) => clean(o.text).toLowerCase() === lower);
        if (!match) {
          outcomes.push({
            ref,
            role: "combobox",
            label,
            ok: false,
            selected_value: null,
            error: `No matching option found in <select> "${label}".`,
          });
          continue;
        }
        el.value = match.value;
        el.dispatchEvent(new Event("input", { bubbles: true }));
        el.dispatchEvent(new Event("change", { bubbles: true }));
        outcomes.push({
          ref,
          role: "combobox",
          label,
          ok: true,
          selected_value: clean(match.text || match.value),
          error: null,
        });
      } else if (tag === "input" && (el.type === "checkbox" || el.type === "radio")) {
        const want = ["true", "1", "yes", "checked", "on"].includes(val.trim().toLowerCase());
        if (Boolean(el.checked) !== want) {
          el.click();
          if (Boolean(el.checked) !== want) {
            el.checked = want;
            el.dispatchEvent(new Event("input", { bubbles: true }));
            el.dispatchEvent(new Event("change", { bubbles: true }));
          }
        }
        outcomes.push({
          ref,
          role: el.type,
          label,
          ok: true,
          selected_value: String(Boolean(el.checked)),
          error: null,
        });
      } else if (el.isContentEditable) {
        el.textContent = val;
        el.dispatchEvent(new Event("input", { bubbles: true }));
        el.dispatchEvent(new Event("change", { bubbles: true }));
        outcomes.push({ ref, role: "textbox", label, ok: true, selected_value: null, error: null });
      } else {
        setNativeValue(el, val);
        el.dispatchEvent(new Event("input", { bubbles: true }));
        el.dispatchEvent(new Event("change", { bubbles: true }));
        el.dispatchEvent(new Event("blur", { bubbles: true }));
        outcomes.push({ ref, role: "textbox", label, ok: true, selected_value: null, error: null });
      }
    } catch (err) {
      outcomes.push({
        ref,
        role,
        label,
        ok: false,
        selected_value: null,
        error: String(err && err.message ? err.message : err),
      });
    }
  }
  return outcomes;
}

function pageScroll(direction, ref) {
  let target = null;
  if (ref) {
    const map = window.__operonBrowserRefs;
    const el = map instanceof Map ? map.get(ref) : null;
    if (!el || !el.isConnected) {
      return { ok: false, stale: true, error: `Scroll container ref [${ref}] is missing or detached.` };
    }
    target = el;
  }

  const scroller = target || document.scrollingElement || document.documentElement || document.body;
  const viewH = target ? target.clientHeight : window.innerHeight || scroller.clientHeight || 800;
  const step = Math.max(200, Math.round(viewH * 0.75));
  const maxH = scroller.scrollHeight || 0;

  if (direction === "top") {
    if (target) target.scrollTop = 0;
    else window.scrollTo(0, 0);
  } else if (direction === "bottom") {
    if (target) target.scrollTop = maxH;
    else window.scrollTo(0, maxH);
  } else if (direction === "up") {
    if (target) target.scrollTop = Math.max(0, target.scrollTop - step);
    else window.scrollBy(0, -step);
  } else {
    if (target) target.scrollTop = Math.min(maxH, target.scrollTop + step);
    else window.scrollBy(0, step);
  }

  const yOffset = Math.round(target ? target.scrollTop : window.scrollY ?? scroller.scrollTop ?? 0);
  return { ok: true, stale: false, y_offset: yOffset, scroll_height: Math.round(scroller.scrollHeight || maxH) };
}

// ── Reverse-RPC dispatcher ──────────────────────────────────────────────────

async function executeBrowserCall(tool, args) {
  switch (tool) {
    case "active_tab_summary": {
      const focused = await chrome.tabs.query({ active: true, lastFocusedWindow: true });
      const tab = focused[0] ?? (await chrome.tabs.query({ active: true }))[0] ?? null;
      if (!tab || typeof tab.id !== "number") {
        return null;
      }
      return {
        id: tab.id,
        title: tab.title || tab.url || "",
        url: tab.url || "",
        active: true,
      };
    }

    case "browser_tabs": {
      const action = args?.action;
      if (action === "list") {
        return await mapAllTabs();
      }
      if (action === "switch") {
        const tab = await resolveTargetTab(args.tab_id, false);
        await chrome.tabs.update(tab.id, { active: true });
        await chrome.windows.update(tab.windowId, { focused: true });
        const listed = await mapAllTabs(tab.id);
        return { ...listed, note: `Switched to tab ${tab.id}.` };
      }
      if (action === "open") {
        const cleanUrl = assertHttpUrl(args.url);
        const created = await chrome.tabs.create({ url: cleanUrl, active: true });
        if (typeof created.id === "number") {
          await waitForTabLoad(created.id, 4_000);
        }
        const listed = await mapAllTabs(created.id ?? null);
        return { ...listed, note: `Opened ${cleanUrl}.` };
      }
      if (action === "close") {
        const tab = await resolveTargetTab(args.tab_id, false);
        await chrome.tabs.remove(tab.id);
        const listed = await mapAllTabs();
        return { ...listed, note: `Closed tab ${tab.id}.` };
      }
      throw new BrowserRpcError("host_error", `Unknown browser_tabs action: ${action}`);
    }

    case "browser_navigate": {
      const tab = await resolveTargetTab(args?.tab_id, false);
      const action = args?.action;
      if (action === "goto") {
        const cleanUrl = assertHttpUrl(args.url);
        await chrome.tabs.update(tab.id, { url: cleanUrl });
      } else if (action === "back") {
        await chrome.tabs.goBack(tab.id);
      } else if (action === "forward") {
        await chrome.tabs.goForward(tab.id);
      } else if (action === "reload") {
        await chrome.tabs.reload(tab.id);
      } else {
        throw new BrowserRpcError("host_error", `Unknown browser_navigate action: ${action}`);
      }

      await waitForTabLoad(tab.id, 10_000);
      const updated = await chrome.tabs.get(tab.id);
      if (isInspectableWebUrl(updated.url || "")) {
        await runInTab(tab.id, pageClearRefs).catch(() => null);
      }
      return {
        tab_id: tab.id,
        title: updated.title || updated.url || "",
        url: updated.url || "",
        status: "loaded (refs cleared; call browser_snapshot to inspect elements)",
      };
    }

    case "browser_snapshot": {
      const tab = await resolveTargetTab(args?.tab_id, true);
      const maxChars = Number(args?.max_chars) || 15_000;
      const snap = await runInTab(tab.id, pageSnapshot, [maxChars]);

      let screenshot_base64 = null;
      let screenshot_mime_type = null;
      if (args?.include_screenshot) {
        const cap = await captureBoundedScreenshot(tab).catch(() => ({
          base64: null,
          mimeType: null,
        }));
        screenshot_base64 = cap.base64;
        screenshot_mime_type = cap.mimeType;
      }

      return {
        tab_id: tab.id,
        title: snap.title,
        url: snap.url,
        elements: snap.elements,
        page_text: snap.page_text,
        truncated: snap.truncated,
        screenshot_base64,
        screenshot_mime_type,
      };
    }

    case "browser_click": {
      const tab = await resolveTargetTab(args?.tab_id, true);
      const out = await runInTab(tab.id, pageClick, [args.ref, Boolean(args.press_enter)]);
      if (!out.ok) {
        throw new BrowserRpcError(out.stale ? "stale_ref" : "host_error", out.error);
      }
      return {
        tab_id: tab.id,
        ref: args.ref,
        role: out.role,
        label: out.label,
        current_url: out.current_url,
      };
    }

    case "browser_fill": {
      const tab = await resolveTargetTab(args?.tab_id, true);
      const outcomes = await runInTab(tab.id, pageFill, [args.fields || []]);
      return {
        tab_id: tab.id,
        outcomes,
      };
    }

    case "browser_scroll": {
      const tab = await resolveTargetTab(args?.tab_id, true);
      const out = await runInTab(tab.id, pageScroll, [args.direction, args.ref ?? null]);
      if (!out.ok) {
        throw new BrowserRpcError(out.stale ? "stale_ref" : "host_error", out.error);
      }
      return {
        tab_id: tab.id,
        direction: args.direction,
        y_offset: out.y_offset,
        scroll_height: out.scroll_height,
      };
    }

    default:
      throw new BrowserRpcError("host_error", `Unsupported browser.call tool '${tool}'`);
  }
}

async function handleReverseRpcRequest(port, msg) {
  if (msg.method === "host.rpc") {
    const targetMethod = msg.params && typeof msg.params.method === "string" ? msg.params.method : "";
    const targetParams =
      msg.params && msg.params.params && typeof msg.params.params === "object"
        ? msg.params.params
        : {};
    if (targetMethod === "shell.open_external") {
      const rawUrl = typeof targetParams.url === "string" ? targetParams.url.trim() : "";
      if (!rawUrl.startsWith("https://") || rawUrl.length <= "https://".length) {
        port.postMessage({
          jsonrpc: "2.0",
          id: msg.id,
          error: { code: -32602, message: "only https:// URLs are permitted" },
        });
        return;
      }
      chrome.tabs.create({ url: rawUrl }, () => {
        port.postMessage({
          jsonrpc: "2.0",
          id: msg.id,
          result: { ok: true },
        });
      });
      return;
    }
    port.postMessage({
      jsonrpc: "2.0",
      id: msg.id,
      error: { code: -32601, message: `Unsupported Chrome host.rpc method: ${targetMethod}` },
    });
    return;
  }

  if (msg.method !== "browser.call") {
    port.postMessage({
      jsonrpc: "2.0",
      id: msg.id,
      error: { code: -32601, message: `Unsupported reverse-RPC method: ${msg.method}` },
    });
    return;
  }

  try {
    const result = await executeBrowserCall(msg.params?.tool, msg.params?.args);
    port.postMessage({
      jsonrpc: "2.0",
      id: msg.id,
      result,
    });
  } catch (err) {
    if (err instanceof BrowserRpcError) {
      port.postMessage({
        jsonrpc: "2.0",
        id: msg.id,
        error: {
          code: -32005,
          message: err.message,
          data: {
            kind: err.kind,
            ...(err.context ? { context: err.context } : {}),
            ...(err.hint ? { hint: err.hint } : {}),
          },
        },
      });
      return;
    }
    port.postMessage({
      jsonrpc: "2.0",
      id: msg.id,
      error: {
        code: -32603,
        message: err instanceof Error ? err.message : String(err),
        data: { kind: "host_error" },
      },
    });
  }
}

/**
 * Lazily connects to `dev.operon.host` via persistent Native Messaging so streaming
 * notifications (`session.event`, `storage.changed`) and concurrent RPCs flow freely.
 */
function ensureNativePort() {
  if (nativePort) {
    return nativePort;
  }

  const port = chrome.runtime.connectNative(NATIVE_HOST_NAME);

  port.onMessage.addListener((msg) => {
    if (nativePort !== port || !msg || typeof msg !== "object") {
      return;
    }

    const key = toIdKey(msg.id);
    if (key && pendingRequests.has(key)) {
      const { pageId, respond } = pendingRequests.get(key);
      pendingRequests.delete(key);
      const hasResult = Object.hasOwn(msg, "result");
      const hasError = Object.hasOwn(msg, "error");
      const validError = Number.isInteger(msg.error?.code) && typeof msg.error?.message === "string";
      if (
        msg.jsonrpc !== "2.0" ||
        Object.hasOwn(msg, "method") ||
        (hasError ? hasResult || !validError : !hasResult)
      ) {
        respond({ ok: false, error: "Invalid JSON-RPC response from the native host" });
        return;
      }
      respond({ ok: true, payload: JSON.stringify({ ...msg, id: pageId }) });
      return;
    }

    // Incoming reverse-RPC request from `operon-bridge` (e.g. `browser.call` with `rev_<ULID>`).
    if (key && typeof msg.method === "string") {
      void handleReverseRpcRequest(port, msg);
      return;
    }

    // Unsolicited JSON-RPC 2.0 notification (`storage.changed`, `session.event`, etc.).
    if (msg.id == null && msg.jsonrpc === "2.0" && typeof msg.method === "string") {
      broadcastNotification(msg);
    }
  });

  port.onDisconnect.addListener(() => {
    if (nativePort !== port) return;
    const errMsg = chrome.runtime.lastError
      ? `${chrome.runtime.lastError.message} (Run scripts/tools/register-chrome-host.mjs with your extension ID)`
      : "Native messaging host disconnected";
    nativePort = null;
    rejectAllPending(errMsg);
    broadcastNotification({
      jsonrpc: "2.0",
      method: "chrome.native_disconnected",
      params: { message: errMsg },
    });
  });

  nativePort = port;
  return port;
}

async function openSettingsTab(requestedTab) {
  const settingsPage = chrome.runtime.getURL("ui/index.html");
  const settingsUrl = new URL(settingsPage);
  settingsUrl.searchParams.set("host", "chrome");
  settingsUrl.searchParams.set("view", "settings");
  const existing = (await chrome.tabs.query({})).find((tab) => {
    const url = tab.pendingUrl || tab.url || "";
    return typeof tab.id === "number" &&
      url.startsWith(`${settingsPage}?`) &&
      new URL(url).searchParams.get("view") === "settings";
  });
  if (requestedTab) settingsUrl.searchParams.set("tab", requestedTab);

  if (!existing) {
    await chrome.tabs.create({ url: settingsUrl.href, active: true });
    return;
  }

  const update = { active: true };
  if (requestedTab && settingsUrl.href !== (existing.pendingUrl || existing.url)) {
    update.url = settingsUrl.href;
  }
  await chrome.tabs.update(existing.id, update);
  await chrome.windows.update(existing.windowId, { focused: true });
}

// Open the side panel immediately on toolbar click.
chrome.sidePanel
  .setPanelBehavior({ openPanelOnActionClick: true })
  .catch((err) => {
    console.warn("[operon-chrome] Could not configure sidePanel behavior:", err);
  });

chrome.runtime.onMessage.addListener((message, _sender, sendResponse) => {
  // The old worker used page-local IDs on the shared native port. A mixed build
  // must fail before submitting prompts through that protocol.
  if (message?.type === "operon.rpc") {
    sendResponse({ ok: false, error: "Reload Operon in Extensions and reopen its side panel." });
    return false;
  }
  if (message?.type !== RPC_REQUEST_TYPE || typeof message.payload !== "string") {
    return false;
  }

  let parsedRequest;
  try {
    parsedRequest = JSON.parse(message.payload);
  } catch (err) {
    sendResponse({
      ok: false,
      error: `Invalid JSON-RPC payload: ${err instanceof Error ? err.message : String(err)}`,
    });
    return false;
  }

  // Open Operon Settings in a full browser tab instead of the narrow Chrome Side Panel.
  if (parsedRequest && parsedRequest.method === "shell.open_settings") {
    const requestedTab =
      parsedRequest.params && typeof parsedRequest.params.tab === "string"
        ? parsedRequest.params.tab.trim()
        : "";
    void openSettingsTab(requestedTab).then(
      () => sendResponse({
        ok: true,
        payload: JSON.stringify({
          jsonrpc: "2.0",
          id: parsedRequest.id ?? null,
          result: { opened_in_tab: true },
        }),
      }),
      (err) => sendResponse({ ok: false, error: err instanceof Error ? err.message : String(err) }),
    );
    return true;
  }

  // Open validated HTTPS links directly in a new Chrome tab.
  if (parsedRequest && parsedRequest.method === "shell.open_external") {
    const rawUrl =
      parsedRequest.params && typeof parsedRequest.params.url === "string"
        ? parsedRequest.params.url.trim()
        : "";
    if (!rawUrl.startsWith("https://") || rawUrl.length <= "https://".length) {
      sendResponse({
        ok: true,
        payload: JSON.stringify({
          jsonrpc: "2.0",
          id: parsedRequest.id ?? null,
          error: { code: -32602, message: "only https:// URLs are permitted" },
        }),
      });
      return false;
    }
    chrome.tabs.create({ url: rawUrl }, () => {
      sendResponse({
        ok: true,
        payload: JSON.stringify({
          jsonrpc: "2.0",
          id: parsedRequest.id ?? null,
          result: { ok: true },
        }),
      });
    });
    return true;
  }

  // Display native Chrome notification when `notify_on_*` triggers `shell.notify`.
  if (parsedRequest && parsedRequest.method === "shell.notify") {
    const title =
      parsedRequest.params && typeof parsedRequest.params.title === "string"
        ? parsedRequest.params.title.trim()
        : "Operon";
    const body =
      parsedRequest.params && typeof parsedRequest.params.body === "string"
        ? parsedRequest.params.body.trim()
        : "";
    if (chrome.notifications && chrome.notifications.create) {
      chrome.notifications.create(
        {
          type: "basic",
          iconUrl: chrome.runtime.getURL("icons/128x128.png"),
          title: title || "Operon",
          message: body || "",
        },
        () => {
          sendResponse({
            ok: true,
            payload: JSON.stringify({
              jsonrpc: "2.0",
              id: parsedRequest.id ?? null,
              result: { ok: true },
            }),
          });
        },
      );
      return true;
    }
    sendResponse({
      ok: true,
      payload: JSON.stringify({
        jsonrpc: "2.0",
        id: parsedRequest.id ?? null,
        result: { ok: true },
      }),
    });
    return false;
  }

  const pageId = parsedRequest?.id;
  // Each extension page starts its RPC counter at 1, so IDs need a worker-wide namespace.
  const nativeId = toIdKey(pageId) ? `chrome_${nextNativeRequestId++}` : null;
  const key = toIdKey(nativeId);
  try {
    const port = ensureNativePort();
    if (key) {
      pendingRequests.set(key, { pageId, respond: sendResponse });
      port.postMessage({ ...parsedRequest, id: nativeId });
      return true;
    }
    port.postMessage(parsedRequest);
    sendResponse({ ok: true, payload: "" });
    return false;
  } catch (err) {
    if (key) {
      pendingRequests.delete(key);
    }
    sendResponse({
      ok: false,
      error: `${err instanceof Error ? err.message : String(err)} (Run scripts/tools/register-chrome-host.mjs with your extension ID)`,
    });
    return false;
  }
});

//! Shared browser DOM inspection, `[eN]` ref registry, click, fill, and scroll JS scripts.
//!
//! Why this lives in `operon-rs`:
//! - `DesktopCdpBrowserHost` in `operon-bridge` evaluates these functions over CDP
//!   `Runtime.evaluate`, guaranteeing identical `[e1]..[eN]` accessibility snapshots and
//!   React/Vue-safe event dispatch across Desktop CDP and Chrome MV3 `background.js`.

/// JavaScript function `(maxChars) => { ... }` that captures visible interactive elements
/// into `window.__operonBrowserRefs`, extracts clean readable page text, and returns
/// `{ title, url, elements, page_text, truncated }`.
pub const SNAPSHOT_FN_JS: &str = r#"(maxChars) => {
  const INTERACTIVE_SELECTOR = [
    'a[href]',
    'button',
    'input:not([type="hidden"])',
    'textarea',
    'select',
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
    '[tabindex]:not([tabindex="-1"])'
  ].join(',');

  const cleanText = (v) => String(v || '').replace(/\s+/g, ' ').trim();

  const isVisible = (el) => {
    if (!el || !el.isConnected) return false;
    const style = window.getComputedStyle(el);
    if (!style || style.display === 'none' || style.visibility === 'hidden' || style.opacity === '0') {
      return false;
    }
    const rect = el.getBoundingClientRect();
    return rect.width > 0 || rect.height > 0 || el.getClientRects().length > 0;
  };

  const resolveRole = (el) => {
    const explicit = (el.getAttribute('role') || '').trim().toLowerCase();
    if (explicit) return explicit;
    const tag = el.tagName.toLowerCase();
    if (tag === 'a') return 'link';
    if (tag === 'button') return 'button';
    if (tag === 'textarea') return 'textbox';
    if (tag === 'select') return 'combobox';
    if (tag === 'input') {
      const t = (el.getAttribute('type') || 'text').toLowerCase();
      if (t === 'checkbox') return 'checkbox';
      if (t === 'radio') return 'radio';
      if (t === 'submit' || t === 'reset' || t === 'button') return 'button';
      return 'textbox';
    }
    if (el.isContentEditable) return 'textbox';
    return 'generic';
  };

  const resolveName = (el) => {
    const aria = cleanText(el.getAttribute('aria-label'));
    if (aria) return aria;
    const labelledBy = cleanText(el.getAttribute('aria-labelledby'));
    if (labelledBy) {
      const joined = labelledBy.split(/\s+/).map((id) => {
        const node = document.getElementById(id);
        return node ? cleanText(node.innerText || node.textContent) : '';
      }).filter(Boolean).join(' ');
      if (joined) return joined;
    }
    if (el.id) {
      try {
        const lbl = document.querySelector(`label[for="${CSS.escape(el.id)}"]`);
        if (lbl) {
          const txt = cleanText(lbl.innerText || lbl.textContent);
          if (txt) return txt;
        }
      } catch (_) {}
    }
    const parentLabel = el.closest('label');
    if (parentLabel) {
      const clone = parentLabel.cloneNode(true);
      clone.querySelectorAll('input,select,textarea').forEach((n) => n.remove());
      const txt = cleanText(clone.innerText || clone.textContent);
      if (txt) return txt;
    }
    const placeholder = cleanText(el.getAttribute('placeholder'));
    if (placeholder) return placeholder;
    const nameAttr = cleanText(el.getAttribute('name'));
    const inner = cleanText(el.innerText || el.textContent);
    if (inner) return inner.slice(0, 120);
    const titleAttr = cleanText(el.getAttribute('title') || el.getAttribute('alt'));
    if (titleAttr) return titleAttr;
    if (el.tagName.toLowerCase() === 'input' && (el.type === 'submit' || el.type === 'button')) {
      return cleanText(el.value) || 'Submit';
    }
    return nameAttr || '';
  };

  const collectElements = (root, out, seen) => {
    const nodes = root.querySelectorAll(INTERACTIVE_SELECTOR);
    for (const el of nodes) {
      if (seen.has(el)) continue;
      seen.add(el);
      if (isVisible(el)) out.push(el);
      if (out.length >= 250) return;
    }
    const all = root.querySelectorAll('*');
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
    const inputType = tag === 'input' ? (el.getAttribute('type') || 'text').toLowerCase() : '';

    let value = null;
    if (tag === 'input' || tag === 'textarea') {
      if (inputType === 'password') {
        value = el.value ? '••••' : '';
      } else if (inputType !== 'checkbox' && inputType !== 'radio') {
        value = String(el.value ?? '');
      }
    } else if (tag === 'select') {
      const selOpt = el.options && el.selectedIndex >= 0 ? el.options[el.selectedIndex] : null;
      value = selOpt ? cleanText(selOpt.text || selOpt.value) : String(el.value ?? '');
    } else if (el.isContentEditable) {
      value = cleanText(el.textContent).slice(0, 200);
    }

    let checked = null;
    if (role === 'checkbox' || role === 'radio' || role === 'switch') {
      if (typeof el.checked === 'boolean') {
        checked = el.checked;
      } else {
        const ariaChecked = el.getAttribute('aria-checked');
        if (ariaChecked === 'true' || ariaChecked === 'false') {
          checked = ariaChecked === 'true';
        }
      }
    }

    const required = Boolean(el.required || el.getAttribute('aria-required') === 'true');
    const disabled = Boolean(el.disabled || el.getAttribute('aria-disabled') === 'true');
    const options = tag === 'select' && el.options
      ? Array.from(el.options).slice(0, 25).map((o) => cleanText(o.text || o.value)).filter(Boolean)
      : [];

    elements.push({ ref, role, name, value, checked, required, disabled, options });
  }

  window.__operonBrowserRefs = refMap;

  const rawBody = document.body ? (document.body.innerText || document.body.textContent || '') : '';
  const normalizedText = rawBody
    .split(/\r?\n/)
    .map((line) => line.replace(/[ \t]+/g, ' ').trim())
    .filter(Boolean)
    .join('\n');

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
    truncated
  };
}"#;

/// JavaScript function `(ref, pressEnter) => { ... }` that clicks/focuses an `[eN]` ref.
pub const CLICK_FN_JS: &str = r#"(ref, pressEnter) => {
  const map = window.__operonBrowserRefs;
  const el = map instanceof Map ? map.get(ref) : null;
  if (!el || !el.isConnected) {
    return { ok: false, stale: true, error: `Element ref [${ref}] is missing or detached.` };
  }

  const clean = (v) => String(v || '').replace(/\s+/g, ' ').trim();
  const role = (el.getAttribute('role') || el.tagName.toLowerCase()).toLowerCase();
  const label = clean(
    el.getAttribute('aria-label') ||
    el.getAttribute('placeholder') ||
    el.innerText ||
    el.textContent ||
    el.value ||
    ref
  ).slice(0, 120);

  el.scrollIntoView({ block: 'center', inline: 'center', behavior: 'instant' });
  if (typeof el.focus === 'function') {
    el.focus({ preventScroll: true });
  }
  if (typeof el.click === 'function') {
    el.click();
  } else {
    el.dispatchEvent(new MouseEvent('click', { bubbles: true, cancelable: true, view: window }));
  }

  if (pressEnter) {
    const opts = { key: 'Enter', code: 'Enter', keyCode: 13, which: 13, bubbles: true, cancelable: true };
    el.dispatchEvent(new KeyboardEvent('keydown', opts));
    el.dispatchEvent(new KeyboardEvent('keypress', opts));
    el.dispatchEvent(new KeyboardEvent('keyup', opts));
    if (el.form && typeof el.form.requestSubmit === 'function') {
      try { el.form.requestSubmit(); } catch (_) {}
    }
  }

  return {
    ok: true,
    stale: false,
    role,
    label,
    current_url: location.href
  };
}"#;

/// JavaScript function `(fields) => { ... }` that batch-fills form inputs/selects/checkboxes.
pub const FILL_FN_JS: &str = r#"(fields) => {
  const map = window.__operonBrowserRefs;
  const clean = (v) => String(v || '').replace(/\s+/g, ' ').trim();

  const resolveLabel = (el, fallbackRef) => {
    const aria = clean(el.getAttribute('aria-label'));
    if (aria) return aria;
    if (el.id) {
      try {
        const lbl = document.querySelector(`label[for="${CSS.escape(el.id)}"]`);
        if (lbl && clean(lbl.textContent)) return clean(lbl.textContent);
      } catch (_) {}
    }
    const pLbl = el.closest('label');
    if (pLbl && clean(pLbl.textContent)) return clean(pLbl.textContent).slice(0, 80);
    return clean(el.getAttribute('placeholder') || el.getAttribute('name') || fallbackRef);
  };

  const setNativeValue = (el, val) => {
    const proto = el.tagName === 'TEXTAREA'
      ? window.HTMLTextAreaElement.prototype
      : window.HTMLInputElement.prototype;
    const desc = Object.getOwnPropertyDescriptor(proto, 'value');
    if (desc && typeof desc.set === 'function') {
      desc.set.call(el, val);
    } else {
      el.value = val;
    }
  };

  const outcomes = [];
  for (const item of fields) {
    const ref = item.ref;
    const val = String(item.value ?? '');
    const el = map instanceof Map ? map.get(ref) : null;
    if (!el || !el.isConnected) {
      outcomes.push({
        ref,
        role: 'unknown',
        label: ref,
        ok: false,
        selected_value: null,
        error: `Element ref [${ref}] is stale or detached; run browser_snapshot again.`
      });
      continue;
    }

    const tag = el.tagName.toLowerCase();
    const role = (el.getAttribute('role') || (tag === 'select' ? 'combobox' : 'textbox')).toLowerCase();
    const label = resolveLabel(el, ref);

    if (el.disabled) {
      outcomes.push({
        ref,
        role,
        label,
        ok: false,
        selected_value: null,
        error: 'Target element is disabled.'
      });
      continue;
    }

    try {
      el.scrollIntoView({ block: 'center', inline: 'center', behavior: 'instant' });
      if (typeof el.focus === 'function') el.focus({ preventScroll: true });

      if (tag === 'select') {
        const opts = Array.from(el.options || []);
        const lower = val.trim().toLowerCase();
        const match = opts.find((o) => o.value.trim().toLowerCase() === lower)
          || opts.find((o) => clean(o.text).toLowerCase() === lower);
        if (!match) {
          outcomes.push({
            ref,
            role: 'combobox',
            label,
            ok: false,
            selected_value: null,
            error: `No matching option found in <select> "${label}".`
          });
          continue;
        }
        el.value = match.value;
        el.dispatchEvent(new Event('input', { bubbles: true }));
        el.dispatchEvent(new Event('change', { bubbles: true }));
        outcomes.push({
          ref,
          role: 'combobox',
          label,
          ok: true,
          selected_value: clean(match.text || match.value),
          error: null
        });
      } else if (tag === 'input' && (el.type === 'checkbox' || el.type === 'radio')) {
        const want = ['true', '1', 'yes', 'checked', 'on'].includes(val.trim().toLowerCase());
        if (Boolean(el.checked) !== want) {
          el.click();
          if (Boolean(el.checked) !== want) {
            el.checked = want;
            el.dispatchEvent(new Event('input', { bubbles: true }));
            el.dispatchEvent(new Event('change', { bubbles: true }));
          }
        }
        outcomes.push({
          ref,
          role: el.type,
          label,
          ok: true,
          selected_value: String(Boolean(el.checked)),
          error: null
        });
      } else if (el.isContentEditable) {
        el.textContent = val;
        el.dispatchEvent(new Event('input', { bubbles: true }));
        el.dispatchEvent(new Event('change', { bubbles: true }));
        outcomes.push({ ref, role: 'textbox', label, ok: true, selected_value: null, error: null });
      } else {
        setNativeValue(el, val);
        el.dispatchEvent(new Event('input', { bubbles: true }));
        el.dispatchEvent(new Event('change', { bubbles: true }));
        el.dispatchEvent(new Event('blur', { bubbles: true }));
        outcomes.push({ ref, role: 'textbox', label, ok: true, selected_value: null, error: null });
      }
    } catch (err) {
      outcomes.push({
        ref,
        role,
        label,
        ok: false,
        selected_value: null,
        error: String(err && err.message ? err.message : err)
      });
    }
  }
  return outcomes;
}"#;

/// JavaScript function `(direction, ref) => { ... }` that scrolls viewport or container.
pub const SCROLL_FN_JS: &str = r#"(direction, ref) => {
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
  const viewH = target ? target.clientHeight : (window.innerHeight || scroller.clientHeight || 800);
  const step = Math.max(200, Math.round(viewH * 0.75));
  const maxH = scroller.scrollHeight || 0;

  if (direction === 'top') {
    if (target) target.scrollTop = 0;
    else window.scrollTo(0, 0);
  } else if (direction === 'bottom') {
    if (target) target.scrollTop = maxH;
    else window.scrollTo(0, maxH);
  } else if (direction === 'up') {
    if (target) target.scrollTop = Math.max(0, target.scrollTop - step);
    else window.scrollBy(0, -step);
  } else {
    if (target) target.scrollTop = Math.min(maxH, target.scrollTop + step);
    else window.scrollBy(0, step);
  }

  const yOffset = Math.round(target ? target.scrollTop : (window.scrollY ?? scroller.scrollTop ?? 0));
  return {
    ok: true,
    stale: false,
    y_offset: yOffset,
    scroll_height: Math.round(scroller.scrollHeight || maxH)
  };
}"#;

/// JavaScript snippet clearing cached element refs after navigation.
pub const CLEAR_REFS_FN_JS: &str = r#"() => {
  if (window.__operonBrowserRefs instanceof Map) {
    window.__operonBrowserRefs.clear();
  }
  return { title: document.title || location.href, url: location.href };
}"#;

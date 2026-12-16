/* The host evaluates this fixed picker in a private script world. The overlay

   does not participate in hit testing, so elementFromPoint sees the page. */

(() => {

  globalThis.__operonPicker?.stop();

  const surface = document.createElement("div");

  surface.style.cssText = "position:fixed;inset:0;z-index:2147483647;cursor:crosshair";

  const highlight = document.createElement("div");

  highlight.style.cssText = "position:fixed;pointer-events:none;z-index:2147483647;outline:2px solid #499cff;background:#499cff24;display:none";

  document.documentElement.append(surface, highlight);

  const picker = { result: null, stop };

  function stop() {

    surface.remove();

    highlight.remove();

    window.removeEventListener("keydown", key, true);

  }

  function at(event) {

    surface.style.pointerEvents = "none";

    const element = document.elementFromPoint(event.clientX, event.clientY);

    surface.style.pointerEvents = "auto";

    return element;

  }

  function move(event) {

    const rect = at(event)?.getBoundingClientRect();

    if (!rect) return;

    Object.assign(highlight.style, {

      display: "block", left: rect.left + "px", top: rect.top + "px",

      width: rect.width + "px", height: rect.height + "px",

    });

  }

  function click(event) {

    const element = at(event);

    event.preventDefault();

    event.stopImmediatePropagation();

    if (element) {

      const tag = element.localName;

      const role = (element.getAttribute("role") || "").slice(0, 50);

      // Form fields, editable content and form values are never read.

      const sensitive = element.closest("input, textarea, select, [contenteditable], form");

      const visible = sensitive || tag === "iframe" ? "" :

        (element.getAttribute("aria-label") ||

          Array.from(element.childNodes).filter((node) => node.nodeType === Node.TEXT_NODE)

            .map((node) => node.textContent).join(" ")).replace(/\s+/g, " ").trim().slice(0, 180);

      const label = [tag, role && "role=" + role, visible].filter(Boolean).join(" · ");

      picker.result = { label };

    } else picker.result = { cancelled: true };

    stop();

  }

  function key(event) {

    if (event.key !== "Escape") return;

    event.preventDefault();

    event.stopImmediatePropagation();

    picker.result = { cancelled: true };

    stop();

  }

  surface.addEventListener("pointermove", move, true);

  surface.addEventListener("click", click, true);

  window.addEventListener("keydown", key, true);

  globalThis.__operonPicker = picker;

  return true;

})()

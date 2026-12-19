(css) => {
  // A constructed stylesheet works on pages with an inline-style CSP and leaves
  // the page's own layout and scroll containers intact.
  if (typeof CSSStyleSheet === "function" && "adoptedStyleSheets" in document) {
    try {
      const sheet = new CSSStyleSheet();
      sheet.replaceSync(css);
      document.adoptedStyleSheets = [...document.adoptedStyleSheets, sheet];
      return;
    } catch {
      // Older WebKit engines can expose the constructor without replaceSync.
    }
  }
  const mount = () => {
    const style = document.createElement("style");
    style.textContent = css;
    document.documentElement.append(style);
  };
  if (document.documentElement) mount();
  else document.addEventListener("DOMContentLoaded", mount, { once: true });
}

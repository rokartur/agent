// Loaded only for a formula in a thread with math enabled. Each shadow root shares
// the same stylesheet. Chromium resolves @font-face in the containing document.
import katex from "katex";
import css from "katex/dist/katex.min.css?inline";

const styles = new CSSStyleSheet();
styles.replaceSync(css);
const fonts = new CSSStyleSheet();
for (const rule of styles.cssRules) {
  if (rule instanceof CSSFontFaceRule) fonts.insertRule(rule.cssText, fonts.cssRules.length);
}
document.adoptedStyleSheets.push(fonts);

export function typeset(host: HTMLElement, tex: string, display: boolean) {
  const box = document.createElement("span");
  katex.render(tex, box, {
    displayMode: display,
    throwOnError: true,
    trust: false,
    maxExpand: 1000,
    maxSize: 20,
  });
  const root = host.shadowRoot ?? host.attachShadow({ mode: "open" });
  root.adoptedStyleSheets = [styles];
  root.replaceChildren(box);
}

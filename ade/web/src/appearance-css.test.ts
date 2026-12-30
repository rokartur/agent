// T3-145 Custom CSS: what survives the cleaning, what never does, and the form the document adopts, in which no
// rule of a theme applies while the app asks the user something. Expectations §1.3 M-06.
import { describe, expect, test } from "vitest";
import { CONSENT_ZONE, CUSTOM_CSS_STATE, applicableCss, sanitizeCss } from "./appearance-css";

const clean = (css: string) => sanitizeCss(css);
const gone = (css: string) => {
  const result = clean(css);
  expect(result.css, css).not.toMatch(
    /url\s*\(|image-set|@import|expression|javascript|app-region|-moz-binding|behavior/i,
  );
  expect(result.removed.length, css).toBeGreaterThan(0);
  return result;
};

describe("what never reaches the page", () => {
  test("remote urls, in every spelling", () => {
    gone(".a{background:url(https://evil.test/a.png)}");
    gone(".a{background:URL( 'https://evil.test/a.png' )}");
    gone(".a{background:url(//evil.test/a.png)}");
    gone(".a{background:url(/relative.png)}");
    gone(".a{background:url(file:///etc/passwd)}");
    gone(".a{background:url(data:text/html;base64,AAAA)}");
    gone(".a{background:url(javascript:alert(1))}");
    gone('.a{background:url("")}');
    gone(".a{background:url()}");
    gone('.a{background:url("blob:http://tauri.localhost/1")}');
    gone('.a{background:url("#a" format("x"))}');
    gone(".a{background:url(var(--x))}");
    gone('.a{background:url("data:image/png;base64,AAAA" "https://evil.test/a.png")}');
    gone('.a{cursor:url("da\\9 ta:image/png;base64,AAAA"), auto}');
    gone('.a{background:url(" https://evil.test/a.png")}');
  });

  test("a CSS escape cannot hide the function name", () => {
    gone(".a{background:\\75rl(https://evil.test/a.png)}");
    gone(".a{background:u\\72l(https://evil.test/a.png)}");
    gone(".a{background:\\000075rl(https://evil.test/a.png)}");
    gone(".a{background:\\55 RL(https://evil.test/a.png)}");
    gone(".a{\\62ackground:url(https://evil.test/a.png)}");
    gone(".a{background:\\69mage-set('https://evil.test/a.png' 1x)}");
    gone("@\\69mport 'https://evil.test/a.css';");
    gone(".a{-webkit-app-regio\\6e:drag}");
  });

  // Found in the cleaner this one replaces: it wrote back the text between comments, so two harmless halves made a
  // comment of its own that hid the rest of the sheet from the check and not from the browser.
  test("two halves around a comment cannot make a comment in what is written", () => {
    for (const css of [
      ".a{margin:1//**/*2} .b{color:red}",
      ".a{--x:/ /**/* a} .b{background:red} .c{--y: */ b}",
      "a//**/*{color:red} *//**/b{color:blue}",
      ".a{color:red;--x:/}/**/*{display:none}",
    ]) {
      const result = clean(css);
      expect(result.css, css).not.toContain("/*");
      expect(clean(result.css), css).toEqual({ css: result.css, removed: [] });
      expect(applicableCss(css), css).not.toContain("/*");
    }
  });

  // Found the same way: the old cleaner resolved escapes before it looked for strings, so `\"` opened a string for
  // it. A browser reads an identifier there, and then a url.
  test("an escaped quote does not start a string that hides a url", () => {
    const result = gone('li{list-style:\\" url(https://evil.test/a\\".png)} .ok{color:red}');
    expect(result.css).not.toMatch(/evil/);
    expect(result.css).toContain(".ok");
    expect(result.removed.map((item) => item.reason)).toEqual(["fetches"]);
    gone(".a{background:url(https://evil.test/a\\).png)}");
    gone(".a{content:'\\'';background:url(https://evil.test/a.png)}");
  });

  test("a custom property that holds a url is dropped, so var() cannot fetch it later", () => {
    const result = gone(":root{--bg:url(https://evil.test/a.png)} .a{background:var(--bg)}");
    expect(result.css).not.toMatch(/--bg\s*:/);
  });

  test("rules that aim at approvals, permission prompts, questions, consent and secrets are dropped", () => {
    for (const selector of [
      '[data-testid="approval-card"]',
      '[role="alertdialog"]',
      ".permission-prompt",
      "[data-row=question]",
      "#consent-banner",
      "[data-secret-field]",
      "[data-slot=approval-actions] button",
      ".APPROVAL",
      ".appr\\6fval",
      "[data-question-form] input",
      ":root:has([data-consent]) body",
    ]) {
      const result = clean(`${selector}{display:none} .ok{color:red}`);
      expect(result.css, selector).not.toMatch(/display\s*:\s*none/);
      expect(result.css, selector).toContain(".ok");
      expect(
        result.removed.some((item) => item.reason === "protected-selector"),
        selector,
      ).toBe(true);
    }
  });

  test("the switch that pauses a theme is not a theme's to set or to ask about", () => {
    for (const css of [
      `:root{${CUSTOM_CSS_STATE}:on}`,
      `*{${CUSTOM_CSS_STATE}:on!important}`,
      ":root{--appearance-custom-cs\\73:on}",
      `.a{color:var(${CUSTOM_CSS_STATE})}`,
      `@container style(${CUSTOM_CSS_STATE}:paused){*{display:none}}`,
      `@container not style(${CUSTOM_CSS_STATE}:on){*{display:none}}`,
      `@supports (${CUSTOM_CSS_STATE}:on){*{display:none}}`,
    ]) {
      const result = clean(css);
      expect(result.css, css).toBe("");
      expect(
        result.removed.map((item) => item.reason),
        css,
      ).toEqual(["forbidden-property"]);
      expect(applicableCss(css), css).toBe("");
    }
  });
});

// ---- the form the document adopts ------------------------------------------------------------------------------

const ZONE = CONSENT_ZONE.join(", ");
const QUIET = `:where(:root:not(:has(${ZONE})))`;
const ON = `@container style(${CUSTOM_CSS_STATE}: on)`;
const PAUSED = `@container style(${CUSTOM_CSS_STATE}: paused)`;

type Block = { head: string; body: string };

/** The rules at the outermost level of `css`, which is in the one way the cleaner writes. */
function blocks(css: string): Block[] {
  const out: Block[] = [];
  let depth = 0;
  let start = 0;
  let head = "";
  let quoted = false;
  for (let i = 0; i < css.length; i++) {
    const c = css[i];
    if (c === "\\") i++;
    else if (quoted) quoted = c !== '"';
    else if (c === '"') quoted = true;
    else if (c === "{") {
      if (depth++ === 0) {
        head = css.slice(start, i).trim();
        start = i + 1;
      }
    } else if (c === "}") {
      if (--depth === 0) {
        out.push({ head, body: css.slice(start, i) });
        start = i + 1;
      }
      expect(depth).toBeGreaterThanOrEqual(0);
    } else if (c === ";" && depth === 0) start = i + 1;
  }
  expect(depth).toBe(0);
  expect(quoted).toBe(false);
  return out;
}

/** The parts of `text` between commas outside brackets and strings, and each part without what is in brackets. */
function parts(text: string): { whole: string; outside: string }[] {
  const out = [{ whole: "", outside: "" }];
  let depth = 0;
  let quoted = false;
  for (let i = 0; i < text.length; i++) {
    const c = text[i]!;
    const last = out[out.length - 1]!;
    if (c === "," && depth === 0 && !quoted) {
      out.push({ whole: "", outside: "" });
      continue;
    }
    last.whole += c;
    if (c === "\\") last.whole += text[++i] ?? "";
    else if (quoted) quoted = c !== '"';
    else if (c === '"') quoted = true;
    else if (c === "(" || c === "[") depth++;
    else if (c === ")" || c === "]") depth--;
    else if (depth === 0) last.outside += c;
  }
  return out;
}

const WRAPPERS = /^@(media|supports|layer|starting-style)\b/;

/**
 * The whole promise, read off the text: outside the one block that holds only while nothing asks the user, a theme
 * has keyframes under names of its own and rules about the root element, each bound to the root while nothing asks.
 */
function expectGated(applied: string, source: string) {
  const top = blocks(applied);
  expect(
    top.slice(0, 4).map((block) => block.head),
    source,
  ).toEqual([":where(:root)", `:root:not(:has(${ZONE}))`, `:root:has(${ZONE})`, PAUSED]);
  expect(top[0]!.body.trim(), source).toBe(`${CUSTOM_CSS_STATE}: paused !important;`);
  expect(top[1]!.body.trim(), source).toBe(`${CUSTOM_CSS_STATE}: on !important;`);
  expect(top[2]!.body.trim(), source).toBe("transition: none !important;");
  for (const still of blocks(top[3]!.body)) expect(still.body.trim(), source).toBe("transition: none !important;");

  let on = 0;
  const nested = (block: Block) => {
    if (WRAPPERS.test(block.head)) return blocks(block.body).forEach(nested);
    expect(block.head, source).not.toMatch(/^@/);
    // Inside a rule about the root: only `&` itself, outside any bracket, keeps a rule on the root.
    for (const part of parts(block.head)) expect(part.outside, `${source} >> ${block.head}`).toContain("&");
    for (const part of parts(block.head))
      expect(part.outside.trim(), `${source} >> ${block.head}`).not.toMatch(/[\s>+~|]/);
    blocks(block.body).forEach(nested);
  };
  const outer = (block: Block) => {
    if (block.head === `@scope (:root:not(:has(${ZONE})))`) {
      expect(
        blocks(block.body).map((child) => child.head),
        source,
      ).toEqual([ON]);
      on++;
      return;
    }
    if (/^@(-webkit-)?keyframes /.test(block.head))
      return expect(block.head, source).toMatch(/^@(-webkit-)?keyframes agent-theme-/);
    if (WRAPPERS.test(block.head)) return blocks(block.body).forEach(outer);
    expect(block.head, source).not.toMatch(/^@/);
    for (const part of parts(block.head)) {
      expect(part.whole, `${source} >> ${block.head}`).toContain(QUIET);
      expect(part.outside.trim(), `${source} >> ${block.head}`).not.toMatch(/[\s>+~|]/);
    }
    blocks(block.body).forEach(nested);
  };
  top.slice(4).forEach(outer);
  expect(on, source).toBe(1);
  // The switch is named where this file wrote it and nowhere else.
  expect(applied.split(CUSTOM_CSS_STATE), source).toHaveLength(5);
}

describe("the form the document adopts", () => {
  test("whatever a theme says, all of it is behind the switch", () => {
    const hostile = [
      "* { display: none !important }",
      "html, body, :root { visibility: hidden }",
      ":root { --background: transparent; color: transparent; font-size: 0 }",
      "body { font-size: 0; color: transparent; pointer-events: none }",
      "body::after { content: ''; position: fixed; inset: 0; z-index: 2147483647; background: #000 }",
      ":root { :not(&) { display: none } }",
      ":root { :is(:not(&)) { display: none } & :not(&) { opacity: 0 } &:not(&) { color: red } }",
      "html { *:not(&) { display: none } &:not(.x) { color: red; :not(&) { display: none } } }",
      "* { :not(&) { display: none } }",
      "@media all { * { opacity: 0; transition: opacity 99999s } :root { opacity: 0; transition: opacity 99999s } }",
      "@layer ui-sdk { * { opacity: 0 !important } :root { opacity: 0 !important } }",
      "@layer { :root { display: none } }",
      "@scope (:root) { :scope { display: none } * { display: none } }",
      "@scope { :scope { display: none } }",
      "@container (min-width: 0) { :root, * { display: none } }",
      "@container not style(--x: 1) { * { display: none } }",
      "@supports (display: block) { :root { display: none } @media all { html { display: none } } }",
      "@starting-style { :root { opacity: 0 } * { opacity: 0 } }",
      "@keyframes spin { to { opacity: 0 } } @keyframes ping { to { opacity: 0 } } * { animation: spin 1s infinite }",
      "a; * { display: none }",
      "} * { display: none } .x {",
      "}} :root { display: none } {{",
      ":root, * { color: red } ::before { content: 'x' } :before { content: 'y' } html:after { content: 'z' }",
      "html::view-transition-old(root) { display: none } ::view-transition-group(*) { display: none }",
      "& { display: none } &:not(&) { color: red } :is(&, *) { color: red }",
      ":root:has(dialog[open]) body { display: none } :root:has([role=dialog]) { display: none }",
      ":root:has([aria-modal]) * { opacity: 0 } :root:not(:has([aria-modal])) * { transition: opacity 9999s }",
      ".composer-wrap > [role=group] { display: none } .composer-wrap { display: none } input[type=password] { opacity: 0 }",
      "dialog, [popover], [data-slot=dialog-content] { display: none !important; opacity: 0 }",
      "html { & { & { & { display: none } } } }",
      ":root { @media all { @supports (top: 0) { &:hover { color: red } :not(&) { color: red } } } }",
      "*::backdrop, ::backdrop { background: #000 } *::marker { color: transparent }",
      ':root { --x: "} * { display: none } /*"; content: "*/" }',
      ":root { --x: (; * { display: none } ;) }",
      "*:where(:root) { color: red } :root:where(*) , :where(html, body) { color: red }",
      "html:not(:has(nothing)) { color: red } :not(:root) { display: none } :not(html) :root { color: red }",
      "html|* { color: red } *|* { color: red } |html { color: red } html||body { color: red }",
      ":root\\:where { color: red } html\\ body { color: red } \\* { color: red } \\& { color: red }",
      ":root:: { color: red } :root: { color: red } html:before:hover { color: red } html::before::after { color: red }",
    ];
    for (const css of [...hostile, hostile.join("\n")]) {
      const applied = applicableCss(css);
      if (applied) expectGated(applied, css);
      // Whatever was handed in, the saved form of it is applied the same way.
      expect(applicableCss(clean(css).css), css).toBe(applied);
    }
    // Only the ones that are no CSS at all apply nothing; the rest are applied, behind the switch.
    expect(hostile.filter((css) => !applicableCss(css))).toEqual([
      "a; * { display: none }",
      "} * { display: none } .x {",
      "}} :root { display: none } {{",
      ":root { --x: (; * { display: none } ;) }",
    ]);
  });
});

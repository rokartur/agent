// T3-145 Custom CSS: what survives the cleaning, what never does, and the form the document adopts, in which no
// rule of a theme applies while the app asks the user something. Expectations §1.3 M-06.
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { parseSync } from "vite";
import { describe, expect, test } from "vitest";
import {
  CONSENT_ZONE,
  CSS_LIMITS,
  CUSTOM_CSS_STATE,
  KEYFRAMES_PREFIX,
  REMOVED_LABEL,
  applicableCss,
  sanitizeCss,
} from "./appearance-css";

const clean = (css: string) => sanitizeCss(css);
const gone = (css: string) => {
  const result = clean(css);
  expect(result.css, css).not.toMatch(
    /url\s*\(|image-set|@import|expression|javascript|app-region|-moz-binding|behavior/i,
  );
  expect(result.removed.length, css).toBeGreaterThan(0);
  return result;
};
const reasons = (css: string) => clean(css).removed.map((item) => item.reason);

describe("what stays", () => {
  test("ordinary rules, custom properties, media queries and keyframes pass through", () => {
    const css = `
      :root[data-theme="dark"] { --my-radius: 3px; }
      [data-slot="button"] { border-radius: var(--my-radius); transition: color .2s; }
      @media (min-width: 700px) { .chat-body { max-width: 40rem; } }
      @keyframes pulse { from { opacity: .5 } to { opacity: 1 } }
      .a { color: red; &:hover { color: blue } }
    `;
    const result = clean(css);
    expect(result.removed).toEqual([]);
    expect(result.css).toContain("--my-radius: 3px");
    expect(result.css).toContain("@media (min-width: 700px)");
    expect(result.css).toContain("@keyframes pulse");
    expect(result.css).toContain("&:hover");
  });

  test("data images and fragment references are the only urls", () => {
    const result = clean(
      `.a { background: url("data:image/png;base64,AAAA"); mask: url(#m); } .b { fill: url(#grad) }`,
    );
    expect(result.removed).toEqual([]);
    expect(result.css).toContain("data:image/png;base64,AAAA");
    expect(result.css).toContain("url(#m)");
  });

  test("comments are dropped, strings that only look like urls are kept", () => {
    const result = clean(`/* hi */ .a::before { content: "url(https://not-a-fetch)"; }`);
    expect(result.css).not.toContain("hi");
    expect(result.css).toContain('"url(https://not-a-fetch)"');
    expect(result.removed).toEqual([]);
  });

  test("what is kept is written in one way, whatever way it came in", () => {
    const result = clean(
      `.a{COLOR:RED!important;background:URL( 'data:image/png;base64,AAAA' ),url(data:image/gif;base64,BBBB);mask:url("#m")}` +
        `\n@MEDIA (min-width:700px){.b>.c{margin:0   auto}}`,
    );
    expect(result.removed).toEqual([]);
    expect(result.css).toBe(
      [
        ".a {",
        "  color: RED !important;",
        '  background: url("data:image/png;base64,AAAA"),url("data:image/gif;base64,BBBB");',
        "  mask: url(#m);",
        "}",
        "@media (min-width:700px) {",
        "  .b>.c {",
        "    margin: 0 auto;",
        "  }",
        "}",
        "",
      ].join("\n"),
    );
  });

  test("the CSS people write goes through whole", () => {
    const css = `
      :root[data-theme="dark"] { --my-radius: 3px; color-scheme: dark; --empty:; }
      html, body { margin: 0; font: 13px/1.4 "Inter Variable", system-ui, sans-serif; }
      .a > .b + .c ~ .d { color: #fff; background: rgb(0 0 0 / 50%); border-color: #0f08; }
      a:not(.x):hover::before { content: "\\201C" attr(title) "”"; }
      [data-slot="button"]:is(:hover, :focus-visible) {
        outline: 2px solid color-mix(in oklab, var(--accent) 60%, transparent);
      }
      .grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(120px, 1fr)); gap: calc(var(--gap, 4px) * 2); }
      .t { transform: translate(-50%, -50%) rotate(45deg) scale(1.1); transition: transform .2s cubic-bezier(.4, 0, .2, 1); }
      .g { background: linear-gradient(to right, red 0%, blue 100%), url("data:image/svg+xml,%3Csvg/%3E"); }
      li:nth-child(2n+1), li:nth-last-child(-n + 3) { margin: -1px 0 +2px; }
      /* a comment between rules */
      .note { color: red /* and inside a value */ ; margin: 0 /* here */ auto; }
      @media (min-width: 700px) and (prefers-color-scheme: dark) { .chat-body { max-width: 40rem; } }
      @media (width > 600px) { .wide { padding: 1e3px 1.5e-3px; } }
      @supports (display: grid) and (not (display: inline-grid)) { .s { display: grid; } }
      @supports selector(:has(a)) { .h:has(> img) { float: left; } }
      @container sidebar (min-width: 300px) { .c { padding: 1cqw; } }
      @container style(--dense: true) { .c { gap: 0; } }
      @layer base, theme;
      @layer theme { .l { color: red !important; } }
      @scope (.card) to (.content) { img { border: 1px solid; } :scope { padding: 0; } }
      @starting-style { .pop { opacity: 0; } }
      @keyframes pulse { from { opacity: .5 } 50%, 75% { opacity: .8 } to { opacity: 1 } }
      .anim { animation: pulse 1s ease-in-out infinite alternate; }
      .a { color: red; &:hover { color: blue } .b & { color: green } > .c { margin: 0 } @media (width > 600px) { padding: 4px } }
      .u { inset: 0 auto auto 0; unicode-bidi: isolate; width: calc(100% - (2 * var(--pad))); }
      .s::selection { color: light-dark(#000, #fff); }
      .clip { clip-path: polygon(50% 0, 100% 100%, 0 100%); filter: blur(2px) drop-shadow(0 1px 2px rgb(0 0 0 / .2)); }
    `;
    const result = clean(css);
    expect(result.removed).toEqual([]);
    for (const part of [
      "--empty: ;",
      'font: 13px/1.4 "Inter Variable", system-ui, sans-serif;',
      "li:nth-child(2n+1), li:nth-last-child(-n + 3)",
      "margin: -1px 0 +2px;",
      "color: red;",
      "margin: 0 auto;",
      "@layer base, theme;",
      "@scope (.card) to (.content)",
      "50%, 75%",
      "padding: 1e3px 1.5e-3px;",
      "> .c {",
      ".b & {",
      'content: "“" attr(title) "”";',
    ])
      expect(result.css).toContain(part);
    // Cleaning what was cleaned changes nothing and leaves nothing out.
    expect(clean(result.css)).toEqual({ css: result.css, removed: [] });
  });

  test("a letter outside ASCII is written as an escape in a name and as itself in a string", () => {
    const result = clean('.zażółć { font-family: "Zażółć", Gęślą; }');
    expect(result.removed).toEqual([]);
    expect(result.css).toContain('"Zażółć"');
    expect(result.css).toContain(".za\\17c \\f3 \\142 \\107  {");
    expect(result.css).toContain("G\\119 \\15b l\\105 ;");
    expect(clean(result.css)).toEqual({ css: result.css, removed: [] });
  });
});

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

  test("a comment cannot be used to split or hide the function name", () => {
    gone(".a{background:ur/**/l(https://evil.test/a.png)}");
    gone(".a{background:/*x*/url(https://evil.test/a.png)}");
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

  test("other functions and at-rules that load things", () => {
    gone(".a{background:image-set('https://evil.test/a.png' 1x)}");
    gone(".a{background:-webkit-image-set(url(https://evil.test/a.png) 1x)}");
    gone(".a{background:image('https://evil.test/a.png')}");
    gone(".a{background:cross-fade(url(https://evil.test/a.png), red)}");
    gone(".a{background:element(#x)}");
    gone(".a{background:paint(x)}");
    gone(".a{width:expression(alert(1))}");
    gone('@import "https://evil.test/a.css"; .a{color:red}');
    gone("@import url(https://evil.test/a.css);");
    gone("@namespace svg url(http://www.w3.org/2000/svg);");
    gone("@font-face{font-family:x;src:url(https://evil.test/a.woff)}");
    gone(".a{-moz-binding:url(x)}");
    gone(".a{behavior:url(x)}");
    gone(".a{--x:src('https://evil.test/a.png')}");
    gone('@charset "utf-7"; .a{color:red}');
  });

  test("a function Agent does not know is left out, with its declaration", () => {
    const result = clean(
      ".a{width:tomorrow(1px);color:red} .b:future(x){color:red} @media (min-width:later(1)){.c{color:red}}",
    );
    expect(result.css).toBe(".a {\n  color: red;\n}\n");
    expect(result.removed.map((item) => item.reason)).toEqual([
      "unknown-function",
      "unknown-function",
      "unknown-function",
    ]);
  });

  // T3 Code lets a font face through when its source is local. Here it is left out: a face takes a family name for
  // the whole document, the names of the app's own fonts too, and it is not a rule that can be switched off, so a
  // local symbol font under the app's font name would make every prompt unreadable while it is shown.
  test("a font face is not applied, even one that only names a local font", () => {
    const result = clean('@font-face{font-family:"Inter Variable";src:local("Webdings")} .ok{color:red}');
    expect(result.css).toBe(".ok {\n  color: red;\n}\n");
    expect(result.removed).toEqual([{ reason: "unknown-at-rule", text: "@font-face" }]);
  });

  // A registration is for the whole document as well: `inherits: false` on one of the app's colours takes it away
  // from everything below the root element, and no pause could give it back.
  test("a property registration is not applied", () => {
    const result = clean(
      '@property --text-muted{syntax:"<color>";inherits:false;initial-value:transparent} .ok{color:red}',
    );
    expect(result.css).toBe(".ok {\n  color: red;\n}\n");
    expect(result.removed).toEqual([{ reason: "unknown-at-rule", text: "@property --text-muted" }]);
  });

  test("unknown at-rules are dropped by default, with their blocks", () => {
    const result = clean("@weird thing { .a{color:red} } .b{color:blue}");
    expect(result.css).not.toContain("weird");
    expect(result.css).toContain(".b");
    expect(result.removed.length).toBe(1);
    for (const rule of [
      "@view-transition{navigation:auto}",
      "@counter-style x{system:cyclic;symbols:'a'}",
      "@position-try --x{top:0}",
      "@font-palette-values --x{font-family:a}",
      "@page{margin:0}",
      "@function --f(){result:1}",
      "@media;",
      "@supports (display:grid);",
    ])
      expect(reasons(rule), rule).toEqual(["unknown-at-rule"]);
  });

  test("window dragging and legacy hooks", () => {
    gone(".a{-webkit-app-region:drag}");
    gone(".a{app-region:no-drag}");
    gone(".a{-WEBKIT-APP-REGION:drag}");
    expect(reasons(".a{-webkit-user-modify:read-write}")).toEqual(["forbidden-property"]);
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

  test("a protected selector inside a media query or a nested rule is dropped too", () => {
    const result = clean(
      "@media (min-width:1px){ .permission-prompt{display:none} .ok{color:red} } .x{ .approval{display:none} color:red }",
    );
    expect(result.css).not.toMatch(/display\s*:\s*none/);
    expect(result.css).toContain(".ok");
    expect(
      reasons("@scope ([role=alertdialog]){*{display:none}} @container consent (min-width:1px){*{display:none}}"),
    ).toEqual(["protected-selector", "protected-selector"]);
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

  test("what is not CSS is left out, and what stands after it is still read", () => {
    const result = clean(
      [
        "a; b { color: red }", // one rule with a bad selector here, two things once it sits inside another rule
        ".c { color: red) ; margin: 0 }",
        ".e { --x: {a:b}; color: blue }",
        "--f: g { color: red } .ok1 { color: red }",
        ".h { color: red !ie; margin: 0 }",
        ".i { color: \\\n red }",
        ".j { *zoom: 1; margin: 0 }",
        "<!-- .k { margin: 0 } -->",
        ".l { margin: 0 } } .m { margin: 0 }",
        "@keyframes none { to { opacity: 0 } } @keyframes ok { 50% { opacity: 0 !important; margin: 0 } nonsense(1) { top: 0 } }",
        ".n { @keyframes in { to { opacity: 0 } } margin: 0 }",
        "@layer x { @keyframes in { to { opacity: 0 } } .o { margin: 0 } }",
        ".p { margin: 0 }",
        // A bracket left open takes everything after it, as it does in a browser.
        ".d { margin: 0; color: rgb(1, 2 } .never { color: red }",
      ].join("\n"),
    );
    expect(result.css).toBe(
      [
        ".c {\n  margin: 0;\n}",
        ".e {\n  color: blue;\n}",
        ".ok1 {\n  color: red;\n}",
        ".h {\n  margin: 0;\n}",
        ".j {\n  margin: 0;\n}",
        ".k {\n  margin: 0;\n}",
        ".l {\n  margin: 0;\n}",
        "@keyframes ok {\n  50% {\n    margin: 0;\n  }\n}",
        ".n {\n  margin: 0;\n}",
        "@layer x {\n  .o {\n    margin: 0;\n  }\n}",
        ".p {\n  margin: 0;\n}",
        ".d {\n  margin: 0;\n}",
        "",
      ].join("\n"),
    );
    expect(new Set(result.removed.map((item) => item.reason))).toEqual(new Set(["bad-syntax", "unknown-at-rule"]));
    // A block the text ends in is closed there.
    expect(clean(".q { color: red").css).toBe(".q {\n  color: red;\n}\n");
  });

  test("a bracket nested without end is not CSS either", () => {
    const deep = `${"(".repeat(40)}1${")".repeat(40)}`;
    expect(reasons(`.a{width:calc${deep}}`)).toEqual(["bad-syntax"]);
    expect(reasons(`.a:not${deep}{color:red}`)).toEqual(["bad-syntax"]);
  });

  test("every reason has words for the user", () => {
    for (const css of [
      ".a{width:tomorrow(1)}",
      ".a{-webkit-app-region:drag}",
      "@import 'x';",
      "@weird;",
      ".approval{top:0}",
    ])
      for (const item of clean(css).removed) expect(REMOVED_LABEL[item.reason]).toMatch(/\S/);
    expect(Object.keys(REMOVED_LABEL)).toHaveLength(10);
  });
});

describe("limits", () => {
  test("more than 64 KiB is refused whole, with a reason", () => {
    const result = clean(".a{color:red}".repeat(6000));
    expect(result.css).toBe("");
    expect(result.removed[0]?.reason).toBe("too-large");
    expect(CSS_LIMITS.bytes).toBe(64 * 1024);
  });

  test("the size is counted in bytes, not in characters", () => {
    const rule = (letters: number) => `.a{content:"${"ą".repeat(letters)}"}`; // 14 bytes and two for each letter
    expect(rule(32762)).toHaveLength(32776);
    expect(clean(rule(32762)).removed).toEqual([{ reason: "too-large", text: "65538 bytes" }]);
    expect(clean(rule(32761)).removed).toEqual([]);
  });

  test("nesting deeper than 8 levels is dropped, not parsed forever", () => {
    let css = ".a{color:red}";
    for (let level = 0; level < 12; level++) css = `@media (min-width:1px){${css}}`;
    const result = clean(css);
    expect(result.removed.some((item) => item.reason === "too-deep")).toBe(true);
    expect(result.css).toBe("");
    // Eight levels are kept: seven conditions around one rule.
    let kept = ".a{color:red}";
    for (let level = 0; level < 7; level++) kept = `@media (min-width:1px){${kept}}`;
    expect(clean(kept).removed).toEqual([]);
    expect(clean(`@media (min-width:1px){${kept}}`).removed.map((item) => item.reason)).toEqual(["too-deep"]);
  });

  test("a rule count above 2000 stops the cleaning with a reason", () => {
    const result = clean(Array.from({ length: 2500 }, (_, i) => `.a${i}{color:red}`).join("\n"));
    expect(result.removed.some((item) => item.reason === "too-many-rules")).toBe(true);
    expect(result.css.match(/\{/g)).toHaveLength(2000);
  });

  test("garbage is not an exception", () => {
    for (const css of [
      "",
      "}}}",
      "{{{",
      ".a{",
      "@",
      "@media",
      ".a{color:",
      '.a{content:"unterminated}',
      "\\",
      "/*",
      "a{b:c;;;}",
      "\u0000\ud800\udfff\ud800",
      "(".repeat(60000),
      "{".repeat(60000),
      "a{".repeat(30000),
      "@media {".repeat(8000),
      "\\".repeat(60000),
      '"'.repeat(60001),
      "url(".repeat(16000),
      "a:not(".repeat(10000),
      "/**/".repeat(16000),
      "--x:{".repeat(13000),
    ]) {
      expect(() => clean(css), css.slice(0, 20)).not.toThrow();
      expect(() => applicableCss(css), css.slice(0, 20)).not.toThrow();
      const result = clean(css);
      expect(clean(result.css), css.slice(0, 20)).toEqual({ css: result.css, removed: [] });
    }
  });

  test("an unterminated string cannot swallow the rules after it into a url", () => {
    const result = clean('.a{content:"x\n} .b{background:url(https://evil.test/a.png)}');
    expect(result.css).not.toMatch(/evil/);
  });

  test("a string or a url the text ends in is not kept: a browser would close it", () => {
    expect(clean('.a{color:red;content:"x').css).toBe(".a {\n  color: red;\n}\n");
    expect(clean(".a{color:red;background:url(#a").css).toBe(".a {\n  color: red;\n}\n");
    expect(clean(".a{color:red;background:url(https://evil.test/a.png").css).toBe(".a {\n  color: red;\n}\n");
  });

  test("the result is stable: cleaning clean CSS changes nothing", () => {
    const first = clean(".a{color:red;background:url(https://evil.test/a.png)} .b{margin:0}");
    expect(clean(first.css).css).toBe(first.css);
    expect(clean(first.css).removed).toEqual([]);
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
  test("nothing to apply is nothing at all: no switch, no cost", () => {
    for (const css of [
      "",
      "   ",
      "/* only a comment */",
      ".a{}",
      "@import 'x';",
      ".approval{display:none}",
      "x".repeat(70000),
    ])
      expect(applicableCss(css), css.slice(0, 30)).toBe("");
  });

  test("the switch, the theme behind it, and its rules about the root element", () => {
    const applied = applicableCss(`
      :root { --x: 1px; &:hover { --x: 2px } .a & { color: red } }
      .card { color: red; animation: pulse 1s infinite; }
      @keyframes pulse { from { opacity: 0 } to { opacity: 1 } }
      @media (min-width: 700px) { html, .wide .card { margin: 0 } }
    `);
    expect(applied).toBe(
      `:where(:root) { --appearance-custom-css: paused !important; }
:root:not(:has(${ZONE})) { --appearance-custom-css: on !important; }
:root:has(${ZONE}) { transition: none !important; }
@container style(--appearance-custom-css: paused) {
  * { transition: none !important; }
  *::before { transition: none !important; }
  *::after { transition: none !important; }
  *::marker { transition: none !important; }
  *::backdrop { transition: none !important; }
  *::placeholder { transition: none !important; }
  *::file-selector-button { transition: none !important; }
  *::details-content { transition: none !important; }
  *::checkmark { transition: none !important; }
  *::picker-icon { transition: none !important; }
  *::scroll-marker { transition: none !important; }
  *::scroll-marker-group { transition: none !important; }
}
@keyframes agent-theme-pulse {
  from {
    opacity: 0;
  }
  to {
    opacity: 1;
  }
}
@scope (:root:not(:has(${ZONE}))) {
@container style(--appearance-custom-css: on) {
  :root {
    --x: 1px;
    &:hover {
      --x: 2px;
    }
    .a & {
      color: red;
    }
  }
  .card {
    color: red;
    animation: agent-theme-pulse 1s infinite;
  }
  @media (min-width: 700px) {
    html, .wide .card {
      margin: 0;
    }
  }
}
}
:root${QUIET} {
  --x: 1px;
  &:hover {
    --x: 2px;
  }
}
.card${QUIET} {
  color: red;
  animation: agent-theme-pulse 1s infinite;
}
@media (min-width: 700px) {
  html${QUIET} {
    margin: 0;
  }
}
`,
    );
    expectGated(applied, "the example");
  });

  test("what asks the user is what the app draws", () => {
    expect(ZONE).toBe(
      'dialog[open], [role="dialog"]:not([hidden]), [role="alertdialog"]:not([hidden]), [aria-modal="true"]:not([hidden]), ' +
        '[data-question-form], .composer-wrap > [role="group"], .automations-question, ' +
        'input[type="password"], [data-consent]',
    );
    // The app's sources are read as the compiler reads them: what is asked is what they render, however they are
    // laid out.
    type Ast = { type: string; start: number; end: number } & Record<string, unknown>;
    type Tag = { name: string; attributes: Record<string, string>; node: Ast; around: Ast[] };
    /** Every element `file` writes, with its attributes and everything it is written in, nearest first. */
    const tags = (file: string): Tag[] => {
      const path = join(import.meta.dirname, file);
      const text = readFileSync(path, "utf8");
      const parsed = parseSync(path, text);
      expect(parsed.errors, file).toEqual([]);
      const written = (node: Ast) => text.slice(node.start, node.end);
      const found: Tag[] = [];
      const visit = (node: Ast, around: Ast[]) => {
        if (node.type === "JSXElement") {
          const opening = node.openingElement as Ast;
          const attributes: Record<string, string> = {};
          for (const attribute of opening.attributes as Ast[]) {
            if (attribute.type !== "JSXAttribute") continue;
            const value = attribute.value as Ast | null;
            // A string as it is, and an expression as it is written, without its white space.
            attributes[written(attribute.name as Ast)] = !value
              ? ""
              : value.type === "Literal"
                ? String(value.value)
                : written(value).replace(/\s+/g, "");
          }
          found.push({ name: written(opening.name as Ast), attributes, node, around });
        }
        for (const value of Object.values(node))
          for (const child of Array.isArray(value) ? value : [value])
            if (child && typeof child === "object" && typeof (child as Ast).type === "string")
              visit(child as Ast, [node, ...around]);
      };
      visit(parsed.program as unknown as Ast, []);
      return found;
    };
    const classed = (name: string) => (tag: Tag) => (tag.attributes.className ?? "").split(/\s+/).includes(name);
    const element = (node: Ast) => node.type === "JSXElement" || node.type === "JSXFragment";

    // A permission request is the group directly inside the composer's wrapper, and the only group there.
    const composer = tags("composer.tsx");
    const wrapper = composer.filter(classed("composer-wrap"));
    expect(wrapper).toHaveLength(1);
    const request = composer.filter((tag) => tag.name === "Request");
    expect(request).toHaveLength(1);
    expect(request[0]!.around.find(element), "nothing is drawn between them").toBe(wrapper[0]!.node);
    expect(composer.filter((tag) => tag.attributes.role === "group")).toHaveLength(0);
    const card = composer.filter((tag) => tag.name === "PermissionCard");
    expect(card).toHaveLength(1);
    const group = tags("permission-card.tsx").filter((tag) => tag.attributes.role === "group");
    expect(group).toHaveLength(1);
    expect(group[0]!.attributes["aria-label"]).toBe(
      '{request.subagent?request.subagent+"·"+request.title:request.title}',
    );
    const child = tags("child-approvals.tsx").filter((tag) => tag.attributes.role === "group");
    expect(child).toHaveLength(1);
    expect(child[0]!.attributes).toHaveProperty("data-consent");
    expect(child[0]!.attributes["aria-label"]).toBe('{name+"·"+title}');
    // The card is what `Request` returns and the group is what the card returns, with nothing around either.
    for (const [tag, name] of [
      [card[0]!, "Request"],
      [group[0]!, "PermissionCard"],
    ] as const) {
      const [returned] = tag.around.filter((node) => node.type !== "ParenthesizedExpression");
      expect(returned?.type).toBe("ReturnStatement");
      const component = tag.around.find((node) => /Function/.test(node.type));
      expect(component?.type).toBe("FunctionDeclaration");
      expect((component?.id as { name?: string } | null)?.name).toBe(name);
    }

    // A question, with its secret fields, is the form that carries the mark.
    const question = tags("question-form.tsx");
    expect(question.filter((tag) => tag.name === "section" && "data-question-form" in tag.attributes)).toHaveLength(1);
    expect(question.some((tag) => tag.attributes.type === "password")).toBe(true);
    // A workflow's question, where the Automations page shows it.
    const workflow = tags("automations-workflows.tsx").filter(classed("automations-question"));
    expect(workflow.map((tag) => [tag.name, tag.attributes.role])).toEqual([["div", "group"]]);
    // The app's own dialogs that are not the kit's.
    expect(
      tags("quit-overlay.tsx").some(
        (tag) => tag.attributes.role === "alertdialog" && tag.attributes["aria-label"] === "Quitting",
      ),
    ).toBe(true);
  });

  test("a rule about the root element is bound to the root while nothing asks, before any pseudo-element", () => {
    const root = (css: string) =>
      blocks(applicableCss(css))
        .slice(5)
        .map((block) => block.head);
    expect(root(":root{color:red}")).toEqual([`:root${QUIET}`]);
    // `body` and every other element that is named is not the root element.
    expect(root("html,body,*,HTML.x,div#y,#z{color:red}")).toEqual([
      `html${QUIET}, *${QUIET}, HTML.x${QUIET}, #z${QUIET}`,
    ]);
    expect(root("body{color:red} button:hover{color:red} svg|a{color:red}")).toEqual([]);
    expect(root(':root[data-theme="dark"]:not(.x){color:red}')).toEqual([`:root[data-theme="dark"]:not(.x)${QUIET}`]);
    expect(root("html::before{content:''}")).toEqual([`html${QUIET}::before`]);
    expect(root("::selection{color:red}")).toEqual([`${QUIET}::selection`]);
    expect(root(":after{content:''} html:first-line{color:red}")).toEqual([
      `${QUIET}:after`,
      `html${QUIET}:first-line`,
    ]);
    expect(root("html::view-transition-old(root){display:none}")).toEqual([`html${QUIET}::view-transition-old(root)`]);
    expect(root("&{color:red}")).toEqual([`&${QUIET}`]);
    // A selector with a combinator is about something below the root: it is only inside the block.
    expect(root(":root .a{color:red} html>body{color:red} *+*{color:red} a b,.c{color:red}")).toEqual([`.c${QUIET}`]);
    // The root element has no container to ask, and a scope is about what is inside it.
    expect(root("@container (min-width:1px){:root{color:red}} @scope (html){:scope{color:red}}")).toEqual([]);
    expect(root("@layer base{@supports (display:grid){:root{color:red}}} @starting-style{html{opacity:0}}")).toEqual([
      "@layer base",
      "@starting-style",
    ]);
  });

  // `:not(&)` inside a rule about the root is everything but the root while nothing asks, and everything at all
  // while something does: the one way a rule outside the block could have reached a prompt.
  test("inside a rule about the root only `&` itself keeps a rule there", () => {
    const applied = applicableCss(`
      :root {
        color: red;
        :not(&) { display: none }
        :is(:not(&)) { display: none }
        *:not(&) { display: none }
        .x:has(&) { display: none }
        & :not(&) { opacity: 0 }
        & > * { opacity: 0 }
        .y & { opacity: 0 }
        .z { opacity: 0 }
        + * { opacity: 0 }
        &:not(.q) { color: blue; :not(&) { display: none } &::before { content: "ok" } }
        @media (min-width: 1px) { margin: 0; :not(&) { display: none } &.dark { color: green } }
        @container (min-width: 1px) { color: black }
        @scope (&) { * { display: none } }
      }
    `);
    const copy = applied.slice(applied.indexOf(`:root${QUIET} {`));
    expect(copy).toBe(
      `:root${QUIET} {
  color: red;
  &:not(.q) {
    color: blue;
    &::before {
      content: "ok";
    }
  }
  @media (min-width: 1px) {
    margin: 0;
    &.dark {
      color: green;
    }
  }
}
`,
    );
    expectGated(applied, "nested");
  });

  test("a theme's keyframes get names of their own, and its animations follow", () => {
    const applied = applicableCss(`
      @keyframes spin { to { opacity: 0 } }
      @-webkit-keyframes "my move" { to { top: 0 } }
      @media (prefers-reduced-motion: no-preference) { @keyframes spin { to { opacity: .5 } } }
      .a { animation: spin 1s infinite, 2s "my move"; animation-name: spin, other, var(--n, spin); }
      :root { animation-name: spin; transition-property: spin; }
    `);
    expect(applied).toContain(`@keyframes ${KEYFRAMES_PREFIX}spin {`);
    expect(applied).toContain(`@-webkit-keyframes ${KEYFRAMES_PREFIX}my\\ move {`);
    expect(applied).toContain(
      `@media (prefers-reduced-motion: no-preference) {\n  @keyframes ${KEYFRAMES_PREFIX}spin {`,
    );
    expect(applied).toContain(`animation: ${KEYFRAMES_PREFIX}spin 1s infinite, 2s ${KEYFRAMES_PREFIX}my\\ move;`);
    expect(applied).toContain(`animation-name: ${KEYFRAMES_PREFIX}spin, other, var(--n, spin);`);
    expect(applied).toContain(
      `:root${QUIET} {\n  animation-name: ${KEYFRAMES_PREFIX}spin;\n  transition-property: spin;\n}`,
    );
    // No keyframes of the app's can be redefined: none keeps the name it was written with.
    expect(applied).not.toMatch(/keyframes (spin|"my move")/);
    expectGated(applied, "keyframes");
  });

  test("what is saved and what is adopted come from the same cleaning", () => {
    const css =
      ".a{color:red;background:url(https://evil.test/a.png)} @import 'x'; :root{--x:1} @font-face{font-family:x}";
    const saved = clean(css).css;
    expect(applicableCss(saved)).toBe(applicableCss(css));
    expect(applicableCss(css)).not.toMatch(/evil|@import|font-face/);
    // The saved form is the theme's own text: none of the switch is in it.
    expect(saved).not.toContain(CUSTOM_CSS_STATE);
    expect(saved).not.toContain(":has(");
  });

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

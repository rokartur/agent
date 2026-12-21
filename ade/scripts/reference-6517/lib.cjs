'use strict';
// Wspólne narzędzia scenariuszy wzorca T3 Code Nightly 6517. Uruchamiaj TYLKO na Studio.
// Łączy się z prawdziwym oknem przez CDP (Playwright). Niczego nie wstawia do DOM:
// strona jest tylko czytana (rozmiary, style, drzewo dostępności) i sterowana gestami.
const fs = require('node:fs');
const path = require('node:path');

const D = process.env.REF_D || '/tmp/ade-t3-6517.S7fUck';
const BASE = `${D}/reference-data`;
const SHOTS = process.env.REF_SHOTS || `${BASE}/shots`;
const PORT = Number(process.env.REF_CDP_PORT || 26173);
// Parent trzyma 26153. Ten sam skrypt na tym porcie nigdy się nie połączy.
if (PORT === 26153) throw new Error('port 26153 należy do parenta');

const { chromium } = require(path.join(process.env.REF_WEB ?? `${D}/src/ade/web`, "node_modules/@playwright/test"));

const SIZES = [
  [720, 620],
  [1100, 780],
  [1440, 900],
];
const THEMES = ['light', 'dark'];

async function connect() {
  const browser = await chromium.connectOverCDP(`http://127.0.0.1:${PORT}`);
  const page = browser.contexts().flatMap((c) => c.pages()).find((x) => !x.url().startsWith('devtools:'));
  if (!page) throw new Error('brak strony');
  const cdp = await page.context().newCDPSession(page);
  return { browser, page, cdp };
}

async function viewport(ctx, width, height) {
  await ctx.cdp.send('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 2, mobile: false });
  await ctx.page.waitForFunction(([w, h]) => innerWidth === w && innerHeight === h && devicePixelRatio === 2, [width, height]);
  await ctx.page.mouse.move(width - 1, height - 1);
  await ctx.page.waitForTimeout(400);
}

// Motyw "system" + emulowane prefers-color-scheme: stan strony (szkic, zaznaczenia) zostaje.
// Przełączenie na "system" wymaga przeładowania, więc zrób to RAZ na początku scenariusza,
// zanim zbudujesz stan (ensureSystemTheme). theme() już niczego nie przeładowuje.
async function ensureSystemTheme(ctx) {
  const current = await ctx.page.evaluate(() => localStorage.getItem('t3code:theme'));
  if (current === 'system') return;
  await ctx.page.evaluate(() => localStorage.setItem('t3code:theme', 'system'));
  await ctx.page.reload();
  await ctx.page.waitForLoadState('domcontentloaded');
  await ctx.page.waitForTimeout(2500);
}

async function theme(ctx, scheme) {
  const current = await ctx.page.evaluate(() => localStorage.getItem('t3code:theme'));
  if (current !== 'system') throw new Error('wywołaj ensureSystemTheme przed zbudowaniem stanu');
  await ctx.cdp.send('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-color-scheme', value: scheme }] });
  await ctx.page.waitForFunction((s) => document.documentElement.classList.contains('dark') === (s === 'dark'), scheme, { timeout: 10000 });
  await ctx.page.waitForTimeout(500);
}

// Tylko odczyt: prostokąty i style widocznych elementów oraz ich rodzic (hierarchia).
function collect() {
  const selector = [
    'nav', 'main', 'aside', 'header', 'section', 'form', 'dialog', '[role]', 'button', 'a[href]', 'input',
    'textarea', 'select', 'h1', 'h2', 'h3', '[aria-label]', '[contenteditable="true"]', '[data-testid]',
  ].join(',');
  const nodes = [...document.querySelectorAll(selector)];
  const index = new Map();
  const out = [];
  for (const el of nodes) {
    const r = el.getBoundingClientRect();
    if (r.width === 0 || r.height === 0) continue;
    if (r.bottom < 0 || r.right < 0 || r.top > innerHeight || r.left > innerWidth) continue;
    const s = getComputedStyle(el);
    if (s.visibility === 'hidden' || s.display === 'none') continue;
    let parent = el.parentElement;
    while (parent && !index.has(parent)) parent = parent.parentElement;
    const text = (el.getAttribute('aria-label') || el.textContent || '').replace(/\s+/g, ' ').trim();
    index.set(el, out.length);
    out.push({
      parent: parent ? index.get(parent) : -1,
      tag: el.tagName.toLowerCase(),
      role: el.getAttribute('role'),
      name: text.slice(0, 80),
      pressed: el.getAttribute('aria-pressed'),
      expanded: el.getAttribute('aria-expanded'),
      disabled: el.disabled === true || el.getAttribute('aria-disabled') === 'true',
      x: +r.x.toFixed(2), y: +r.y.toFixed(2), w: +r.width.toFixed(2), h: +r.height.toFixed(2),
      fontSize: s.fontSize, fontWeight: s.fontWeight, lineHeight: s.lineHeight, fontFamily: s.fontFamily.slice(0, 60),
      color: s.color, background: s.backgroundColor, radius: s.borderRadius,
      border: `${s.borderTopWidth} ${s.borderTopStyle} ${s.borderTopColor}`,
      padding: s.padding, gap: s.columnGap, display: s.display, opacity: s.opacity,
    });
  }
  return out;
}

async function shot(ctx, name, extra = {}) {
  const shots = ctx.shots ?? SHOTS;
  fs.mkdirSync(shots, { recursive: true });
  const { page } = ctx;
  const [width, height, dpr] = await page.evaluate(() => [innerWidth, innerHeight, devicePixelRatio]);
  const scheme = await page.evaluate(() => (document.documentElement.classList.contains('dark') ? 'dark' : 'light'));
  const png = await page.screenshot({ path: path.join(shots, `${name}.png`), scale: 'css', animations: 'disabled', caret: 'hide' });
  const size = [png.readUInt32BE(16), png.readUInt32BE(20)];
  if (size[0] !== width || size[1] !== height) throw new Error(`${name}: PNG ${size} != ${width}x${height}`);
  const geometry = await page.evaluate(collect);
  const tree = await page.locator('body').ariaSnapshot();
  fs.writeFileSync(
    path.join(shots, `${name}.json`),
    JSON.stringify({ name, width, height, dpr, scheme, pngCssSize: size, url: page.url(), ...extra, count: geometry.length, geometry, tree }, null, 1),
  );
  return { name, width, height, scheme, elements: geometry.length };
}

// Zrzuty w macierzy rozmiar × motyw dla bieżącego stanu aplikacji.
// hooks.before(ctx) odtwarza stan przejściowy (np. otwarte menu) po zmianie rozmiaru i motywu,
// hooks.after(ctx) go zamyka. Stan trwały (szkic, zaznaczenia) przechodzi bez przeładowania.
async function matrix(ctx, prefix, extra = {}, hooks = {}) {
  const taken = [];
  for (const [w, h] of SIZES) {
    await viewport(ctx, w, h);
    for (const scheme of THEMES) {
      await theme(ctx, scheme);
      if (hooks.before) await hooks.before(ctx);
      taken.push(await shot(ctx, `${prefix}-${w}x${h}-${scheme}`, extra));
      if (hooks.after) await hooks.after(ctx);
    }
  }
  return taken;
}

const composer = (page) => page.getByRole('textbox', { name: /^Message/ });

async function send(page, text) {
  await page.keyboard.press('Escape');
  const box = composer(page);
  await box.click();
  await page.keyboard.type(text);
  await page.getByRole('button', { name: 'Submit message' }).click();
}

async function newThread(page) {
  await page.getByRole('button', { name: /^New thread in colours-demo$/ }).first().click();
  await page.waitForTimeout(600);
}

// Tura zakończona: brak przycisku Stop generation przez 1,2 s.
async function waitIdle(page, timeout = 60000) {
  const stop = page.getByRole('button', { name: 'Stop generation' });
  const start = Date.now();
  let quiet = 0;
  while (Date.now() - start < timeout) {
    quiet = (await stop.count()) === 0 ? quiet + 1 : 0;
    if (quiet >= 4) return;
    await page.waitForTimeout(300);
  }
  throw new Error('tura nie zakończyła się w ' + timeout + ' ms');
}

function log(...args) {
  console.log(...args);
}

module.exports = { D, BASE, SHOTS, SIZES, THEMES, connect, viewport, ensureSystemTheme, theme, shot, matrix, composer, send, newThread, waitIdle, log, fs, path };

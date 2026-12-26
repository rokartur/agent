import { execFileSync, spawnSync } from "node:child_process";
import { mkdirSync, readFileSync, writeFileSync, readdirSync, existsSync, copyFileSync, rmSync, appendFileSync } from "node:fs";
import { homedir } from "node:os";
import { join, basename } from "node:path";
import { randomBytes } from "node:crypto";
import { crc32 } from "node:zlib";
import { setTimeout as delay } from "node:timers/promises";
import { chromium } from "playwright-core";

const APP = process.env.AGENT_APP, OUT = process.env.OUT, HELPER = process.env.HELPER, PORT = 29000;
const ID = "com.rokartur.agent";
const only = (process.env.PHASES ?? "").split(",").filter(Boolean);
mkdirSync(OUT, { recursive: true });
const log = (...parts) => {
  const line = parts.map((p) => (typeof p === "string" ? p : JSON.stringify(p))).join(" ");
  console.log(line);
  appendFileSync(join(OUT, "trial.log"), line + "\n");
};
const sh = (cmd, ...args) => {
  const r = spawnSync(cmd, args, { encoding: "utf8", timeout: 30_000 });
  return `${r.stdout ?? ""}${r.stderr ?? ""}`.trim();
};

// -- TCC ------------------------------------------------------------------
const USER_DB = join(homedir(), "Library/Application Support/com.apple.TCC/TCC.db");
const SYSTEM_DB = "/Library/Application Support/com.apple.TCC/TCC.db";
const SYSTEM = new Set(["kTCCServiceScreenCapture", "kTCCServiceAccessibility", "kTCCServicePostEvent", "kTCCServiceListenEvent"]);
const NAMES = { mic: "kTCCServiceMicrophone", speech: "kTCCServiceSpeechRecognition", screen: "kTCCServiceScreenCapture", ax: "kTCCServiceAccessibility" };
const sql = (db, text) => sh("sudo", "sqlite3", db, text);
function permissions(wanted) {
  log("tccutil:", sh("tccutil", "reset", "All", ID));
  sh("sudo", "tccutil", "reset", "All", ID);
  for (const [name, value] of Object.entries(wanted)) {
    const service = NAMES[name];
    const db = SYSTEM.has(service) ? SYSTEM_DB : USER_DB;
    const out = sql(db, `INSERT OR REPLACE INTO access (service,client,client_type,auth_value,auth_reason,auth_version,indirect_object_identifier_type,indirect_object_identifier,flags) VALUES ('${service}','${ID}',0,${value === "allow" ? 2 : 0},3,1,0,'UNUSED',0);`);
    if (out) log("sqlite:", out);
  }
  sh("sudo", "killall", "tccd");
  rows();
}
function rows() {
  for (const db of [USER_DB, SYSTEM_DB]) log("tcc:", sql(db, `SELECT service,auth_value,auth_reason FROM access WHERE client='${ID}';`).replaceAll("\n", " ; ") || "(none)");
}

// -- the app ----------------------------------------------------------------
function seed() {
  const app = join(homedir(), ".agents", "app");
  mkdirSync(app, { recursive: true });
  const payload = Buffer.from(JSON.stringify({ id: "trial", title: "Trial", cwd: homedir(), updated: 1, command: [join(APP, "Contents/MacOS/ade-tauri"), "--fake-agent"] }));
  const head = Buffer.alloc(8);
  head.writeUInt32LE(payload.length, 0);
  head.writeUInt32LE(crc32(payload), 4);
  writeFileSync(join(app, "index.log"), Buffer.concat([head, payload]));
}
const pids = () => sh("pgrep", "-f", `${APP}/Contents/MacOS/ade-tauri`).split("\n").filter(Boolean);
let shots = 0;
const shot = (name) => sh("screencapture", "-x", join(OUT, `${String(++shots).padStart(2, "0")}-${name}.png`));
async function start() {
  rmSync(join(homedir(), ".agents", "app"), { recursive: true, force: true });
  seed();
  const err = join(OUT, "app.stderr");
  log("open:", sh("open", "-n", APP, "--env", "ADE_ONBOARDING=off", "--env", "ADE_ALL_PROVIDERS=on", "--stderr", err, "--args", `--remote-debugging-port=${PORT}`) || "ok");
  let endpoint;
  for (let i = 0; i < 60 && !endpoint; i++) {
    await delay(500);
    endpoint = existsSync(err) ? /DevTools listening on (\S+)/g.exec(readFileSync(err, "utf8").split("\n").reverse().join("\n"))?.[1] : undefined;
  }
  if (!endpoint) throw new Error("no DevTools endpoint: " + (existsSync(err) ? readFileSync(err, "utf8") : ""));
  const browser = await chromium.connectOverCDP(endpoint);
  let page;
  for (let i = 0; i < 60 && !page; i++) {
    page = browser.contexts().flatMap((c) => c.pages()).find((p) => /tauri\.localhost|tauri:\/\/localhost/.test(p.url()));
    if (!page) await delay(500);
  }
  page.setDefaultTimeout(15_000);
  await page.getByRole("textbox", { name: "Message", exact: true }).waitFor();
  const pid = Number(sh("lsof", "-ti", `tcp:${PORT}`, "-sTCP:LISTEN").split("\n")[0]);
  log("agent pid", pid, "responsible:", sh("sudo", "launchctl", "procinfo", String(pid)).split("\n").find((l) => l.includes("responsible")) ?? "?");
  return { page, pid, async quit() {
    await Promise.race([invoke(page, "quit").catch(() => {}), delay(3000)]);
    await browser.close().catch(() => {});
    for (let i = 0; i < 20 && pids().length; i++) await delay(500);
    if (pids().length) { log("still running, killed"); sh("pkill", "-9", "-f", `${APP}/Contents/`); await delay(1000); }
    rmSync(err, { force: true });
  } };
}
const invoke = (page, command, args = {}) => page.evaluate(([c, a]) => window.__TAURI_INTERNALS__.invoke(c, a), [command, args]);
const prompt = (what) => sh("osascript", "prompt.applescript", what);
async function answer(button, name, tries = 20) {
  for (let i = 0; i < tries; i++) {
    const seen = prompt("list");
    if (seen.includes("[")) {
      shot(`prompt-${name}`);
      log("system prompt:", seen);
      log("answer:", prompt(button));
      return seen;
    }
    await delay(500);
  }
  shot(`noprompt-${name}`);
  log("no system prompt for", name, "last:", prompt("list"));
}
const voice = async (page) => ({
  phase: await page.locator("[data-voice]").first().getAttribute("data-voice", { timeout: 500 }).catch(() => "no controls"),
  mic: await page.getByRole("button", { name: /voice input$/ }).count(),
  alerts: await page.getByRole("alert").evaluateAll((all) => all.map((one) => [one.textContent, one.title, [...one.querySelectorAll("button")].map((b) => b.textContent || b.ariaLabel)])),
  pill: await page.getByRole("group", { name: "Voice input" }).allTextContents(),
  draft: await page.getByRole("textbox", { name: "Message", exact: true }).inputValue(),
});
/** Follows the composer for `ms` and logs each change. */
async function follow(page, ms, tag) {
  let last = "";
  const end = Date.now() + ms;
  while (Date.now() < end) {
    const now = JSON.stringify(await voice(page)).replace(/\d:\d\d/g, "T");
    if (now !== last) log(`[${tag}]`, (last = now));
    await delay(250);
  }
}
const status = async (page) => {
  const all = await invoke(page, "voice_status");
  log("voice_status:", { engine: all.engine, engines: all.engines.filter((e) => ["apple", "whisper"].includes(e.id)).map(({ id, available, reason }) => ({ id, available, reason })) }, "available:", await invoke(page, "dictation_available"));
  log("media_permissions:", await invoke(page, "media_permissions", { detailed: true }));
};
const mic = (page) => page.getByRole("button", { name: "Start voice input", exact: true });
const stop = (page) => page.getByRole("button", { name: "Stop voice input", exact: true });

const one = (...all) => all[randomBytes(1)[0] % all.length];
const sentence = () =>
  `The ${one("purple", "orange", "silver", "yellow")} ${one("elephant", "tiger", "rabbit", "monkey")} carries ${one("seven", "eleven", "forty", "ninety")} ${one("lanterns", "umbrellas", "pianos", "bottles")} across the ${one("frozen", "quiet", "golden", "empty")} ${one("river", "desert", "airport", "mountain")}.`;
const words = (text) => text.toLowerCase().replace(/[^a-z0-9 ]/g, "").trim();
async function hangs(page, tag) {
  const began = Date.now();
  await mic(page).click({ timeout: 10_000 }).then(() => log(`[${tag}] the click came back in ${Date.now() - began} ms`), () => log(`[${tag}] THE WINDOW HANGS: no answer to the click in 10 s`));
}
async function openSettings(page, tag) {
  sh("killall", "System Settings");
  const button = page.getByRole("alert").getByRole("button", { name: "Open settings" });
  if (!(await button.count())) return log(`[${tag}] no Open settings button`);
  await button.click();
  await delay(6000);
  shot(`${tag}-system-settings`);
  log(`[${tag}] System Settings shows:`, sh("osascript", "-e", 'tell application "System Events" to tell process "System Settings" to name of window 1'));
  sh("killall", "System Settings");
}
async function dictate(page, tag) {
  const SENTENCE = sentence();
  await mic(page).click();
  await delay(1500);
  const say = sh("say", "-r", "150", SENTENCE);
  if (say) log("say:", say);
  await delay(1500);
  log(`[${tag} heard live]`, await voice(page));
  shot(`${tag}-live`);
  if (await stop(page).count()) await stop(page).click();
  await follow(page, 4000, tag);
  shot(`${tag}-draft`);
  const draft = (await voice(page)).draft;
  log(`RESULT ${tag}: said=${JSON.stringify(SENTENCE)} draft=${JSON.stringify(draft)} same words=${words(draft) === words(SENTENCE)}`);
  return draft;
}
async function voiceCommand(page, tag) {
  const draft = page.getByRole("textbox", { name: "Message", exact: true });
  await draft.fill("/voice");
  await delay(700);
  await draft.press("Enter");
  await delay(2500);
  shot(`${tag}-command`);
  log(`[${tag} /voice]`, (await page.locator("body").ariaSnapshot()).split("\n").filter((l) => /voice|allow|speech|microphone|whisper|install|ffmpeg|alert/i.test(l)).slice(0, 12));
  await page.keyboard.press("Escape");
  await draft.fill("");
}

// -- the other app -----------------------------------------------------------
let marker = "", textedit = 0;
async function openTextEdit() {
  sh("killall", "TextEdit");
  await delay(500);
  marker = `marker-${randomBytes(6).toString("hex")}`;
  const file = join(OUT, "known-text.txt");
  writeFileSync(file, `Shopping list for the lighthouse.\n${marker}\nThird line.\n`);
  sh("open", "-F", "-a", "TextEdit", file);
  await delay(3000);
  textedit = Number(sh("pgrep", "-x", "TextEdit").split("\n")[0]);
  log("TextEdit pid", textedit, "marker", marker);
}
const blobs = (suffix) => {
  const dir = join(homedir(), ".agents/app/blobs");
  return existsSync(dir) ? readdirSync(dir, { recursive: true }).filter((p) => p.endsWith(suffix)).map((p) => join(dir, p)) : [];
};
async function draftFiles(page, tag) {
  await delay(1500);
  const names = await page.getByRole("button", { name: /^Remove snapshot-/ }).evaluateAll((all) => all.map((b) => b.ariaLabel));
  log(`RESULT ${tag}: attached=${JSON.stringify(names)}`);
  for (const path of [...blobs(".md"), ...blobs(".png")]) {
    copyFileSync(path, join(OUT, `${tag}-${basename(path)}`));
    if (path.endsWith(".md")) {
      const text = readFileSync(path, "utf8");
      log(`note holds marker: ${text.includes(marker)}\n${text.slice(0, 1500)}`);
    } else log("picture:", sh("sips", "-g", "pixelWidth", "-g", "pixelHeight", path).replaceAll("\n", " "));
  }
}
async function pickWindow(page, tag) {
  await page.getByRole("button", { name: "Add files and more" }).click();
  await page.getByRole("menuitem", { name: "Attach a window snapshot", exact: true }).click();
  const dialog = page.getByRole("dialog", { name: "Attach a window snapshot" });
  await dialog.waitFor();
  await delay(1500);
  shot(`${tag}-dialog`);
  log(`[${tag} dialog]`, await dialog.innerText());
  const button = dialog.getByRole("button", { name: /^TextEdit/ }).first();
  if (!(await button.count())) return log("TextEdit is not listed"), page.keyboard.press("Escape");
  await button.click();
  if (tag === "snap-button") await answer("Allow", tag, 8);
  await delay(3500);
  log(`[${tag} after]`, { open: await dialog.count(), alerts: await page.getByRole("alert").allInnerTexts(), said: (await page.getByRole("status").allInnerTexts()).filter(Boolean) });
  log("prompt:", prompt("list"));
  shot(`${tag}-after`);
  if (await dialog.count()) await page.keyboard.press("Escape");
  await draftFiles(page, tag);
}
async function shortcut(page, pid, tag) {
  await page.keyboard.press("Meta+Comma");
  const settings = page.getByRole("region", { name: "Settings" });
  await settings.getByRole("navigation", { name: "Settings pages" }).getByRole("button", { name: "SnapShots", exact: true }).click();
  const enable = settings.getByRole("switch", { name: "Enable SnapShots" });
  await enable.click();
  await delay(1500);
  await settings.getByRole("button", { name: "Check access", exact: true }).click();
  await delay(1000);
  log(`[${tag} settings]`, { on: await enable.getAttribute("aria-checked"), alerts: await settings.getByRole("alert").allInnerTexts(), prompt: prompt("list") });
  shot(`${tag}-settings`);
  log((await settings.innerText()).split("\n").filter((l) => /access|granted|denied|allow/i.test(l)));
  await settings.getByRole("button", { name: "Done", exact: true }).click();
  if ((await enable.count()) && false) return;
  log("chord:", sh(HELPER, "chord", String(textedit), "56", "60"));
  await delay(5000);
  shot(`${tag}-after`);
  log("frontmost is Agent:", sh(HELPER, "frontmost") === String(pid));
  log(`[${tag} after]`, { alerts: await page.getByRole("alert").allInnerTexts(), said: (await page.getByRole("status").allInnerTexts()).filter(Boolean) });
  await draftFiles(page, tag);
}

const phases = {
  // First, while macOS has never been asked for the screen: does the settings page alone make it ask?
  "snapshot-shortcut-none": async () => {
    permissions({});
    const app = await start();
    await openTextEdit();
    await shortcut(app.page, app.pid, "short-none");
    rows();
    await app.quit();
  },
  "mic-refused-at-prompt": async () => {
    permissions({});
    const app = await start();
    await status(app.page);
    await hangs(app.page, "first use");
    await answer("Don’t Allow", "mic");
    await answer("Don’t Allow", "speech", 6);
    await follow(app.page, 8000, "refused at prompt");
    shot("mic-refused-at-prompt");
    if (await stop(app.page).count()) { await stop(app.page).click(); await follow(app.page, 4000, "stopped"); }
    rows();
    await status(app.page);
    if (await mic(app.page).count()) { await mic(app.page).click(); await follow(app.page, 3000, "second click"); shot("mic-second-click"); await openSettings(app.page, "mic-refused"); }
    await app.quit();
  },
  "discard-while-asked": async () => {
    permissions({ speech: "allow" });
    const app = await start();
    await hangs(app.page, "asked");
    await app.page.getByRole("button", { name: "Discard recording" }).click({ timeout: 5000 }).catch(() => log("NO DISCARD"));
    log("[discarded, still asked]", await voice(app.page));
    await answer("Allow", "discarded");
    await follow(app.page, 3000, "allowed after discard");
    rows();
    await dictate(app.page, "after-discard");
    await app.quit();
  },
  silence: async () => {
    permissions({ mic: "allow", speech: "allow" });
    const app = await start();
    await mic(app.page).click();
    await delay(4000);
    await stop(app.page).click();
    await follow(app.page, 4000, "silence");
    log(`RESULT silence: draft=${JSON.stringify((await voice(app.page)).draft)}`);
    await app.quit();
  },
  "mic-only-refused-at-prompt": async () => {
    permissions({ speech: "allow" });
    const app = await start();
    await hangs(app.page, "mic only");
    await answer("Don’t Allow", "mic");
    await follow(app.page, 5000, "mic refused");
    shot("mic-only-refused");
    if (await stop(app.page).count()) { await stop(app.page).click(); await follow(app.page, 4000, "stopped"); shot("mic-only-refused-stopped"); }
    await app.quit();
  },
  "speech-refused-at-prompt": async () => {
    permissions({ mic: "allow" });
    const app = await start();
    await mic(app.page).click();
    await answer("Don’t Allow", "speech");
    await follow(app.page, 5000, "speech refused");
    shot("speech-refused");
    await openSettings(app.page, "speech-refused");
    await app.page.getByRole("alert").getByRole("button", { name: "Dismiss" }).click();
    await delay(12_000);
    log("[12 s after the dismissal]", await voice(app.page));
    await app.quit();
  },
  "mic-denied": async () => {
    permissions({ mic: "deny", speech: "allow" });
    const app = await start();
    await status(app.page);
    await mic(app.page).click();
    await follow(app.page, 3000, "mic denied");
    shot("mic-denied");
    await app.quit();
  },
  "speech-denied": async () => {
    permissions({ mic: "allow", speech: "deny" });
    const app = await start();
    await status(app.page);
    log("[speech denied]", await voice(app.page));
    shot("speech-denied");
    if (await mic(app.page).count()) { await mic(app.page).click(); await follow(app.page, 3000, "speech denied"); shot("speech-denied-click"); }
    await app.quit();
  },
  "dictation-prompts": async () => {
    permissions({});
    const app = await start();
    const SENTENCE = sentence();
    await hangs(app.page, "prompts");
    await answer("Allow", "mic-allow");
    await answer("Allow", "speech-allow");
    await delay(1000);
    log("say:", sh("say", "-r", "150", SENTENCE) || "ok");
    await delay(1500);
    log("[prompts heard live]", await voice(app.page));
    if (await stop(app.page).count()) await stop(app.page).click();
    await follow(app.page, 4000, "prompts");
    const { draft } = await voice(app.page);
    log(`RESULT dictation-prompts: said=${JSON.stringify(SENTENCE)} draft=${JSON.stringify(draft)} same words=${words(draft) === words(SENTENCE)}`);
    rows();
    await app.quit();
  },
  dictation: async () => {
    permissions({ mic: "allow", speech: "allow" });
    const app = await start();
    await status(app.page);
    await dictate(app.page, "dictation");
    await app.quit();
  },
  "snapshot-none": async () => {
    permissions({});
    const app = await start();
    await openTextEdit();
    await pickWindow(app.page, "snap-none");
    await app.quit();
  },
  "snapshot-no-accessibility": async () => {
    permissions({ screen: "allow", ax: "deny" });
    const app = await start();
    await openTextEdit();
    await pickWindow(app.page, "snap-noax");
    await shortcut(app.page, app.pid, "short-noax");
    await app.quit();
  },
  "snapshot-no-screen": async () => {
    permissions({ screen: "deny", ax: "allow" });
    const app = await start();
    await openTextEdit();
    await pickWindow(app.page, "snap-noscreen");
    await app.quit();
  },
  "snapshot-button": async () => {
    permissions({ screen: "allow", ax: "allow" });
    const app = await start();
    await openTextEdit();
    await pickWindow(app.page, "snap-button");
    await app.quit();
  },
  "snapshot-shortcut": async () => {
    permissions({ screen: "allow", ax: "allow" });
    const app = await start();
    await openTextEdit();
    await shortcut(app.page, app.pid, "snap-shortcut");
    await app.quit();
  },
};
for (const [name, run] of Object.entries(phases)) {
  if (only.length && !only.includes(name)) continue;
  log(`\n===== ${name}`);
  try {
    await run();
  } catch (error) {
    shot(`${name}-error`);
    log("FAILED", name, String(error?.stack ?? error).slice(0, 1200));
    sh("pkill", "-9", "-f", `${APP}/Contents/`);
    await delay(1000);
    rmSync(join(OUT, "app.stderr"), { force: true });
  }
  sh("killall", "UserNotificationCenter", "universalAccessAuthWarn", "TextEdit");
  await delay(1000);
}
process.exit(0);

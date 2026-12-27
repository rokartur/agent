// What the page looks like when the keyboard tests start: size, open dialogs, inert regions and the state of the toolbar's buttons,
// with a screenshot. For finding out why a scenario cannot reach a control; it asserts nothing.
//   node test-linux-window-probe.mjs [wm]      (run under Xvfb by `test-linux-window.sh sh`)
import { launchApp, mkdirSync, pageState, sleep, stamp, windowManager, writeFileSync } from "./test-linux-window-lib.mjs";

const wm = process.argv[2] ?? "none";
const out = process.env.ADE_LW_OUT ?? "/tmp";
const home = `${process.env.HOME}/probe-${wm}`;
mkdirSync(out, { recursive: true });
const manager = windowManager(wm, process.env.HOME);
await sleep(wm === "none" ? 0 : 1500);
const { app, page, browser } = await launchApp({ exe: process.env.ADE_APP, port: 9333, home, log: `${out}/probe-app-${wm}.log` });
await sleep(3000);
const report = await pageState(page);
await page.screenshot({ path: `${out}/probe-${wm}.png` }).catch((error) => (report.screenshot = String(error)));
writeFileSync(`${out}/probe-${wm}.json`, JSON.stringify(report, null, 1));
console.log(stamp(), JSON.stringify(report, null, 1));
await browser.close().catch(() => {});
app.kill();
manager?.kill();
process.exit(0);

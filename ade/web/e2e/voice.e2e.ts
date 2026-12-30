// The Voice page of Settings, raw audio recordings and read-aloud (plans/ade-t3-evidence/media.md: VS-02…VS-07 for
// CMD-20, SET-14 and SET-15; VO-09; RA-01…RA-06). Everything is made up. The engine is the fake of
// ADE_FAKE_DICTATION; the models are a few bytes in the test's own home; "curl" is a shell script in the folder of
// ADE_MEDIA_TOOLS that writes down what it was asked and fetches nothing (under the fake the app runs no other curl,
// so no test reaches the network); the voice that reads aloud is `src/e2e/voice.rs`, which makes no sound.
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import type { Locator, Page } from "@playwright/test";
import { expect, invoke, newHome, seedIndex, test } from "./app";
import { attached, fakeTools, removeFakeTools } from "./media-fixtures";

test.afterEach(removeFakeTools);

const WORDS = "made-up words";
const PREFS_KEY = "agent.media.prefs.v1";
const session = (home: string, command: string[] = [process.env.ADE_APP!, "--fake-agent"]) => ({
  id: "voice",
  title: "Voice",
  cwd: home,
  updated: 1,
  command,
});
const agents = (home: string) => join(home, ".agents");
const modelFile = (home: string, name: string) => join(agents(home), "models", name);
const settingsFile = (home: string) => join(agents(home), "settings.json");
const settingsOf = (home: string): Record<string, unknown> => JSON.parse(readFileSync(settingsFile(home), "utf8"));

/** Opens Settings at its Voice page, as its place in the list of pages does. */
async function openVoicePage(page: Page) {
  await expect(page.getByTestId("chat")).toHaveAttribute("data-thread", "voice");
  await page.keyboard.press("ControlOrMeta+Comma");
  const settings = page.getByRole("region", { name: "Settings" });
  const pages = settings.getByRole("navigation", { name: "Settings pages" });
  await pages.getByRole("button", { name: "Voice", exact: true }).click();
  await expect(settings.locator("[data-voice-settings]")).toBeVisible();
  return settings;
}

/** The names of a row's buttons, as a screen reader says them. */
const buttonsOf = (row: Locator) =>
  row.getByRole("button").evaluateAll((buttons) => buttons.map((button) => button.getAttribute("aria-label")));

const savedPrefs = (page: Page) =>
  page.evaluate((key) => JSON.parse(localStorage.getItem(key) ?? "null") as Record<string, unknown> | null, PREFS_KEY);

const MODEL = "tiny-q5_1";
const MODEL_URL = `https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-${MODEL}.bin`;
/** What every transfer is asked: https only, also after a redirect, and an end to a dead connection. */
const ALWAYS =
  "--fail --location --silent --show-error --proto =https --proto-redir =https --connect-timeout 30 --speed-limit 1 --speed-time 60";
/** A `curl` that fetches nothing: it writes down what it was asked, then does what the file `mode` beside it says. */
const CURL = `dir="$(dirname "$0")"
echo "$*" >> "$dir/curl-asked"
out=
while [ $# -gt 0 ]; do
  case "$1" in
    --output) out=$2; shift ;;
  esac
  shift
done
case "$(cat "$dir/mode" 2>/dev/null)" in
  cut) printf hello >> "$out"; echo "curl: (18) transfer closed with 41 bytes remaining" >&2; exit 18 ;;
  hang) echo $$ > "$dir/curl.pid"; exec sleep 120 ;;
  *) printf 'not the model' > "$out" ;;
esac
`;

function runs(pid: number) {
  try {
    process.kill(pid, 0);
    return true;
  } catch {
    return false;
  }
}

test("a model is fetched by curl alone: a cut transfer keeps its part, a cancel removes it, wrong bytes never land", async ({
  launch,
}) => {
  test.skip(process.platform === "win32", "the fake curl is a sh script");
  const home = newHome();
  const tools = fakeTools();
  seedIndex(home, [session(home)]);
  const { page, quit } = await launch(home, { ADE_FAKE_DICTATION: WORDS, ADE_MEDIA_TOOLS: tools.dir });
  const settings = await openVoicePage(page);
  const whisper = settings.getByRole("region", { name: "Local models", exact: true });
  const row = whisper.getByRole("listitem", { name: MODEL, exact: true });
  const state = row.locator("[data-model-state]");
  const button = (label: string) => row.getByRole("button", { name: `${label} ${MODEL}`, exact: true });
  const refused = settings.locator("[data-voice-settings] > [role=alert]");
  const part = modelFile(home, `ggml-${MODEL}.bin.part`);
  const asked = () => {
    const log = join(tools.dir, "curl-asked");
    return existsSync(log) ? readFileSync(log, "utf8").split("\n").filter(Boolean) : [];
  };

  // Without a curl in the test's folder nothing is fetched, whatever this machine has installed.
  await button("Download").click();
  await expect(refused).toHaveText("Downloading a model needs curl, and this device has none.");
  expect(existsSync(part)).toBe(false);

  // A transfer that is cut says why in its row and keeps what arrived for the next try.
  tools.tool("curl", CURL);
  tools.file("mode", "cut");
  await row.press("Enter");
  await expect(row.getByRole("alert")).toHaveText(
    `The download of ${MODEL} stopped: (18) transfer closed with 41 bytes remaining. Download it again to go on from where it stopped.`,
  );
  await expect(refused).toHaveCount(0);
  await expect(state).toHaveText("Paused at 0% · 0 of 32 MB");
  expect(await buttonsOf(row)).toEqual([`Resume ${MODEL}`, `Delete ${MODEL}`]);
  expect(readFileSync(part, "utf8")).toBe("hello");
  const first = `${ALWAYS} --output ${part} ${MODEL_URL}`;
  expect(asked()).toEqual([first]);

  // The next try goes on from the part. While it runs the row says so and offers only to cancel it.
  tools.file("mode", "hang");
  await row.press("Enter");
  await expect(state).toHaveText("Downloading 0% · 0 of 32 MB");
  await expect(row.getByRole("alert")).toHaveCount(0);
  await expect.poll(asked).toEqual([first, `${ALWAYS} --continue-at 5 --output ${part} ${MODEL_URL}`]);
  expect(await buttonsOf(row)).toEqual([`Cancel ${MODEL}`]);
  await expect.poll(() => existsSync(join(tools.dir, "curl.pid"))).toBe(true);
  const pid = Number(readFileSync(join(tools.dir, "curl.pid"), "utf8"));
  expect(runs(pid)).toBe(true);
  // What is on its way is neither deleted nor fetched a second time.
  await expect(invoke(page, "voice_model_delete", { name: MODEL })).rejects.toThrow(
    /is being downloaded\. Cancel the download first\./,
  );
  await invoke(page, "voice_model_download", { name: MODEL });

  // A cancel ends the transfer and removes its part; it is what the user asked for, so the row shows no problem.
  await row.press("Control+d");
  await expect(whisper.getByText(`Press Ctrl+D again to cancel the download of ${MODEL}.`)).toBeVisible();
  expect(runs(pid)).toBe(true);
  await row.press("Control+d");
  await expect(button("Download")).toBeVisible();
  await expect(state).toHaveCount(0);
  await expect(row.getByRole("alert")).toHaveCount(0);
  expect(existsSync(part)).toBe(false);
  await expect.poll(() => runs(pid)).toBe(false);
  expect(asked()).toHaveLength(2);

  // Bytes that are not the published model are deleted: nothing but the model itself ever takes its place.
  tools.file("mode", "");
  await button("Download").click();
  await expect(row.getByRole("alert")).toHaveText(
    `The download of ${MODEL} does not match its published size and SHA-256, so it was deleted.`,
  );
  await expect(button("Download")).toBeVisible();
  expect(existsSync(part)).toBe(false);
  expect(existsSync(modelFile(home, `ggml-${MODEL}.bin`))).toBe(false);
  expect(asked()).toEqual([first, expect.stringContaining("--continue-at 5"), first]);
  // No download ended with the model, so the model in use is the one it was.
  await expect(whisper.getByText(/^Model in use: ./)).toHaveText("Model in use: large-v3-turbo-q5_0");
  expect(existsSync(settingsFile(home)) ? settingsOf(home) : {}).not.toHaveProperty("voice_model");
  await quit();
});

test("a click on the microphone starts it through the tooltip of the agent under it", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [session(home)]);
  const { page, quit } = await launch(home, { ADE_FAKE_DICTATION: WORDS });
  await page.getByRole("button", { name: /^Agent: / }).hover();
  const tooltip = page.getByRole("tooltip", { name: "Agent", exact: true });
  await expect(tooltip).toBeVisible();
  const [over, microphone] = [
    (await tooltip.boundingBox())!,
    (await page.getByRole("button", { name: "Start voice input", exact: true }).boundingBox())!,
  ];
  const [left, right] = [
    Math.max(over.x, microphone.x),
    Math.min(over.x + over.width, microphone.x + microphone.width),
  ];
  expect(right - left, "the tooltip lies over the microphone").toBeGreaterThan(4);
  await page.mouse.click((left + right) / 2, microphone.y + microphone.height / 2);
  await expect(page.locator("[data-voice]")).toHaveAttribute("data-voice", "recording");
  await quit();
});

for (const profile of ["acp", "text-only", "apiKey", "chatgpt"]) {
  test("VOX-02: opt-in recording for " + profile + " respects both model and provider", async ({ launch }) => {
    const home = newHome(),
      log = join(home, "voice-command.jsonl"),
      codex = profile === "apiKey" || profile === "chatgpt";
    const program = join(home, codex ? "codex.cjs" : "voice.cjs");
    writeFileSync(log, "");
    writeFileSync(
      program,
      String.raw`
const send=message=>process.stdout.write(JSON.stringify({jsonrpc:"2.0",...message})+"\n");
const account=process.argv[3],model="sound",threadId="sound",sessionId="sound";
let turn=0;
require("node:readline").createInterface({input:process.stdin}).on("line",line=>{
 const {id,method,params}=JSON.parse(line);
 if(method==="initialize")return send({id,result:{userAgent:"ade/0.174.0",agentInfo:{name:"Agent",version:"1"},protocolVersion:1,agentCapabilities:{promptCapabilities:{audio:true}}}});
 if(method==="thread/start")return send({id,result:{thread:{id:threadId},model}});
 if(method==="model/list")return send({id,result:{data:[{model,displayName:"Sound",inputModalities:["text","audio"]}],nextCursor:null}});
 if(method==="account/read")return send({id,result:{account:{type:account}}});
 if(method==="session/new")return send({id,result:{sessionId,configOptions:[{id:"model",category:"model",type:"select",name:"Model",currentValue:model,options:[{name:"Sound",value:model,_meta:{supportsAudioInput:account==="acp"}}]}]}});
 if(method==="session/prompt"||method==="turn/start"){
   require("node:fs").appendFileSync(process.argv[2],JSON.stringify(params.prompt??params.input)+"\n");
   const item={id:"t"+(++turn),status:"inProgress"};
   if(method==="session/prompt"){
    send({method:"session/update",params:{sessionId,update:{sessionUpdate:"agent_message_chunk",content:{type:"text",text:"Reply "+turn}}}});
    return send({id,result:{stopReason:"end_turn"}});
   }
   send({id,result:{turn:item}});
   send({method:"item/agentMessage/delta",params:{threadId,turnId:item.id,delta:"Reply "+turn}});
   return send({method:"turn/completed",params:{threadId,turn:{id:item.id,status:"completed"}}});
 }
 if(id!==undefined)send({id,result:{}});
});`,
    );
    seedIndex(home, [session(home, [process.execPath, program, log, profile, ...(codex ? ["app-server"] : [])])]);
    const { page, quit } = await launch(home, { ADE_FAKE_DICTATION: WORDS });
    try {
      const draft = page.getByRole("textbox", { name: "Message", exact: true });
      await draft.fill("hello");
      await draft.press("Enter");
      await expect(page.getByText("Reply 1", { exact: true })).toBeVisible();
      const settings = await openVoicePage(page);
      const raw = settings.getByRole("switch", { name: "Raw audio", exact: true });
      await expect(raw).not.toBeChecked();
      await raw.click();
      await expect.poll(() => savedPrefs(page)).toMatchObject({ rawAudio: true });
      await settings.getByRole("button", { name: "Done", exact: true }).click();
      await expect(settings).toHaveCount(0);
      const accepts = profile === "acp" || profile === "apiKey";
      await draft.fill("Listen");
      await page.getByRole("button", { name: "Start voice input", exact: true }).click();
      await expect(
        page.getByRole("group", { name: accepts ? "Audio recording" : "Voice input", exact: true }),
      ).toBeVisible();
      await page.getByRole("button", { name: "Stop voice input", exact: true }).click();
      if (!accepts) {
        await expect(draft).toHaveValue("Listen " + WORDS);
        await expect(attached(page, /voice-\d{8}-\d{6}\.wav/)).toHaveCount(0);
        return;
      }
      await expect(attached(page, /voice-\d{8}-\d{6}\.wav/)).toHaveCount(1);
      await expect(draft).toHaveValue("Listen");
      await expect(page.locator('[data-slot="attachment"][data-state="done"]')).toHaveCount(1);
      await draft.press("Enter");
      await expect(page.getByText("Reply 2", { exact: true })).toBeVisible();
      const blocks = JSON.parse(readFileSync(log, "utf8").trim().split("\n").at(-1)!) as {
        type: string;
        data: string;
        path: string;
      }[];
      const audio = blocks.find((b) => b.type === (codex ? "localAudio" : "audio"))!;
      expect(audio).toBeDefined();
      const bytes = codex ? readFileSync(audio.path) : Buffer.from(audio.data, "base64");
      expect(bytes.subarray(0, 12).toString("latin1")).toMatch(/^RIFF.{4}WAVE$/s);
    } finally {
      await quit();
    }
  });
}

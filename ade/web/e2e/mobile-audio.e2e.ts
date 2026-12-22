import { expect, pair, test } from "./mobile-fixtures";

test("VOX-02: the paired browser records locally and only a confirmed WAV reaches the host", async ({ page, host }) => {
  const session = host.sessions[0]!;
  session.command = ["sound", "acp"];
  session.records.push({
    seq: session.records.length + 1,
    at: Date.now(),
    event: {
      type: "config",
      options: [
        {
          id: "model",
          name: "Model",
          category: "model",
          current: "sound",
          via_mode: false,
          choices: [{ value: "sound", name: "Sound", description: "", audio_input: true }],
        },
      ],
    },
  });
  await pair(page, host);
  await page.goto(host.origin + "/mobile.html#/settings/voice");
  const raw = page.getByRole("switch", { name: "Raw audio", exact: true });
  await expect(raw).not.toBeChecked();
  await raw.click();
  await expect(raw).toBeChecked();
  await page.goto(host.origin + "/mobile.html#/session/session-alpha");
  await page.evaluate(() => {
    Object.defineProperty(navigator.mediaDevices, "getUserMedia", {
      value: async () => {
        const ctx = new AudioContext(),
          tone = ctx.createOscillator(),
          output = ctx.createMediaStreamDestination();
        tone.connect(output);
        tone.start();
        await ctx.resume();
        return output.stream;
      },
    });
  });

  await expect(page.getByText("Answer in Release notes.")).toBeVisible();
  const expand = page.getByRole("button", { name: "Expand composer" });
  if (await expand.isVisible()) await expand.click();
  const start = page.getByRole("button", { name: "Start voice input", exact: true });
  await start.click();
  await expect(page.getByRole("group", { name: "Audio recording", exact: true })).toContainText("Listening…");
  await page.getByRole("button", { name: "Discard recording" }).click();
  await expect(start).toBeVisible();
  expect(host.uploads).toEqual([]);
  await start.click();
  await expect(page.getByRole("group", { name: "Audio recording", exact: true })).toContainText("0:01");
  await page.getByRole("button", { name: "Stop voice input", exact: true }).click();
  await expect.poll(() => host.uploads.length).toBe(1);
  expect(host.uploads[0]?.name).toMatch(/^voice-.*\.wav$/);
  expect(host.uploads[0]?.size).toBeGreaterThan(44);
  expect(host.callsOf("send_prompt")).toHaveLength(0);
  expect(host.callsOf("dictation_start")).toHaveLength(0);
});

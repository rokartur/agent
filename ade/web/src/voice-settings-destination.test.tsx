// What the Voice page says under "Transcribe with" for each place away from this device. The answers are made up; no
// command is called.
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, test } from "vitest";
import type { CloudVoice, VoiceEngine } from "./media-ipc";
import { VoiceDestination } from "./voice-settings-destination";

const cloud = (key: "none" | "saved" | "reference", locked: string | null = null): CloudVoice => ({
  providers: [
    { id: "openai", label: "OpenAI", company: "OpenAI", key },
    { id: "xai", label: "Grok", company: "xAI", key },
    { id: "openrouter", label: "OpenRouter", company: "OpenRouter", key },
    { id: "elevenlabs", label: "ElevenLabs", company: "ElevenLabs", key },
  ],
  locked,
  onepassword: false,
});
const studio: VoiceEngine = {
  id: "environment:up",
  kind: "environment",
  label: "Studio",
  available: true,
  live: false,
  reason: null,
};

function read(engine: string, answer?: CloudVoice) {
  const client = new QueryClient();
  if (answer) client.setQueryData(["voice-cloud"], answer);
  client.setQueryData(["voice-cloud-models"], [{ id: "nvidia/parakeet", name: "Parakeet" }]);
  const html = renderToStaticMarkup(
    <QueryClientProvider client={client}>
      <VoiceDestination engine={engine} engines={[studio]} />
    </QueryClientProvider>,
  );
  return html
    .replace(/<[^>]+>/g, " ")
    .replaceAll("&#x27;", "'")
    .replace(/\s+/g, " ")
    .trim();
}

describe("where a recording goes (VOX-01)", () => {
  test("this device's own engines need nothing here", () => {
    for (const engine of ["auto", "off", "apple", "whisper", "fake"]) expect(read(engine)).toBe("");
  });

  test("a linked environment is named, and one that is gone says so", () => {
    expect(read("environment:up")).toContain("the recording goes to Studio");
    expect(read("environment:up")).toContain("If Studio does not answer, dictation ends with an error");
    expect(read("environment:gone")).toContain("no longer linked");
  });

  test("each provider names who gets the recording and whether it has a key", () => {
    const xai = read("xai", cloud("none"));
    expect(xai).toContain("sends your recording and vocabulary hints, including project names, to xAI.");
    expect(xai).toContain("There is no xAI API key yet");
    expect(xai).not.toContain("Remove key");
    expect(xai).not.toContain("OpenRouter");
    expect(read("openai", cloud("saved"))).toContain("The OpenAI API key is saved in the system keychain.");
    expect(read("openai", cloud("saved"))).toContain("Remove key");
    expect(read("elevenlabs", cloud("reference"))).toContain("read from your keychain or 1Password reference");
  });

  test("OpenRouter signs in, asks for zero retention and says when its model is gone", () => {
    const fresh = read("openrouter", cloud("none"));
    expect(fresh).toContain("Agent requests zero data retention");
    expect(fresh).toContain("Sign in with OpenRouter");
    // A model is chosen once there is an account to use it with.
    expect(fresh).not.toContain("OpenRouter model");
    expect(read("openrouter", cloud("saved"))).toContain("OpenRouter no longer lists openai/whisper-large-v3-turbo.");
  });

  test("a managed device says who keeps the keys", () => {
    const locked = read("openrouter", cloud("saved", "Acme locks the voice keys."));
    expect(locked).toContain("Acme locks the voice keys.");
    expect(locked).not.toContain("Sign in with OpenRouter");
  });
});

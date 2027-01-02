import { describe, expect, it } from "vitest";
import { interpolate } from "./internationalization";
import type { VoiceEngine, VoiceModel } from "./media-ipc";
import { engineChoices, modelRow, modelRows } from "./voice-settings-model";

const model = (name: string, part: Partial<VoiceModel> = {}) =>
  ({ name, state: "installed", bytes: 1, done: 0, accuracy: 3, speed: 3, languages: ["en"], ...part }) as VoiceModel;
const engine = (id: string, part: Partial<VoiceEngine> = {}) =>
  ({ id, label: id, kind: "local", available: true, ...part }) as VoiceEngine;

describe("engineChoices", () => {
  const engines = [engine("apple"), engine("groq", { kind: "cloud", available: false })];
  const labels = (chosen: string) =>
    engineChoices({ engines, engine: "apple" }, chosen, interpolate).map((choice) => choice.label);

  it("says which engine the automatic choice takes and why one cannot be used", () => {
    expect(labels("auto")).toEqual(["Automatic (apple)", "apple", "groq (not set up)", "Off"]);
  });

  it("keeps a choice this device does not have", () => {
    expect(labels("whisper").at(-1)).toBe("whisper (not on this device)");
    expect(labels("environment:studio").at(-1)).toBe("Environment no longer linked");
  });
});

describe("modelRows", () => {
  const models = [
    model("Whisper Large", { bytes: 3000, accuracy: 5, speed: 1, languages: [] }),
    model("Moonshine", { bytes: 100, accuracy: 2, speed: 5 }),
    model("Parakeet", { bytes: 600, accuracy: 4, speed: 4, languages: ["en", "pl"] }),
  ];
  const status = { models, model: "Parakeet", cli_model: "Moonshine" };
  const names = (...rest: [query: string, filter?: string, sort?: "size" | "accuracy" | "speed"]) =>
    modelRows(status, ...rest).map((row) => row.model.name);

  it("sorts, searches and keeps the models of a language", () => {
    expect(names("")).toEqual(["Whisper Large", "Moonshine", "Parakeet"]);
    expect(names("", "auto", "size")).toEqual(["Moonshine", "Parakeet", "Whisper Large"]);
    expect(names("", "auto", "speed")[0]).toBe("Moonshine");
    expect(names("", "pl", "accuracy")).toEqual(["Whisper Large", "Parakeet"]);
    expect(names("large whisper")).toEqual(["Whisper Large"]);
    expect(models[0]!.name).toBe("Whisper Large");
  });

  it("never offers to delete the model in use, or the one the CLI uses", () => {
    expect(modelRow(models[2]!, "Parakeet").actions).toEqual([]);
    expect(modelRow(models[1]!, "Parakeet", "Moonshine").actions).toEqual(["use"]);
    expect(modelRow(models[0]!, "Parakeet").actions).toEqual(["use", "delete"]);
  });
});

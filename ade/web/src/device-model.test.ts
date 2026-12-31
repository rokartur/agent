import { describe, expect, test } from "vitest";
import { parseLocation, pasteChord, sshDraftError, validAppId, validUrl } from "./device-model";

test("Ctrl+V and Shift+Insert paste over a screen, other chords do not", () => {
  const press = (key: string, held: object = {}) =>
    pasteChord({ key, metaKey: false, ctrlKey: false, altKey: false, shiftKey: false, ...held });
  expect(press("v", { ctrlKey: true })).toBe(true);
  expect(press("Insert", { shiftKey: true })).toBe(true);
  expect(press("v")).toBe(false);
  expect(press("Insert")).toBe(false);
  expect(press("c", { ctrlKey: true })).toBe(false);
  expect(press("v", { metaKey: true })).toBe(false);
  expect(press("v", { ctrlKey: true, altKey: true })).toBe(false);
});

describe("tools", () => {
  test("locations, app ids and links are checked before they are sent", () => {
    expect(parseLocation("37.77", "-122.41")).toEqual({ latitude: 37.77, longitude: -122.41 });
    expect(parseLocation("91", "0")).toBeNull();
    expect(parseLocation("", "1")).toBeNull();
    expect(parseLocation("north", "1")).toBeNull();
    expect(validAppId("com.example.app")).toBe(true);
    expect(validAppId("-rf")).toBe(false);
    expect(validAppId("a b")).toBe(false);
    expect(validUrl("https://example.com/a?b=c")).toBe(true);
    expect(validUrl("myapp://open/item")).toBe(true);
    expect(validUrl("javascript:alert(1)")).toBe(false);
    expect(validUrl("not a link")).toBe(false);
  });

  test("a new SSH source says what is wrong before it is tested", () => {
    const draft = { label: "Mac mini", target: "me@mini", port: "", identity: "" };
    expect(sshDraftError(draft)).toBeNull();
    expect(sshDraftError({ ...draft, target: "-oProxyCommand=x" })).toMatch(/SSH alias/);
    expect(sshDraftError({ ...draft, target: "mini; rm" })).toMatch(/SSH alias/);
    expect(sshDraftError({ ...draft, port: "70000" })).toMatch(/port/);
    expect(sshDraftError({ ...draft, identity: "id_ed25519" })).toMatch(/key file/);
    expect(sshDraftError({ ...draft, label: " " })).toMatch(/name/);
  });
});

import { describe, expect, test } from "vitest";
import {
  afterRefusal,
  sendFollowUp,
  enterIntent,
  followUp,
  isEditQueuedKey,
  isLostAttachment,
  isStashKey,
  primaryAction,
  requiresModifier,
  sendShortcutOf,
} from "./composer-send";

const key = (chord = "", more: { isComposing?: boolean; keyCode?: number; repeat?: boolean } = {}) => ({
  key: "Enter",
  shiftKey: chord.includes("shift"),
  altKey: chord.includes("alt"),
  metaKey: chord.includes("meta"),
  ctrlKey: chord.includes("ctrl"),
  ...more,
});
const state = (more: Partial<Parameters<typeof enterIntent>[1]> = {}) => ({
  shortcut: "enter" as const,
  prompt: "hello",
  working: false,
  pristine: false,
  coarse: false,
  mac: true,
  queued: 0,
  ...more,
});

describe("sendShortcutOf", () => {
  test("the setting wins, and without one Enter sends or mod+Enter does", () => {
    expect(sendShortcutOf("mod-enter-multiline", true)).toBe("mod-enter-multiline");
    expect(sendShortcutOf(undefined, true)).toBe("enter");
    expect(sendShortcutOf(undefined, false)).toBe("mod-enter");
  });
});

describe("requiresModifier", () => {
  test("only a multi-line prompt needs the modifier in the multi-line mode", () => {
    expect(requiresModifier("enter", "a\nb")).toBe(false);
    expect(requiresModifier("mod-enter", "a")).toBe(true);
    expect(requiresModifier("mod-enter-multiline", "a")).toBe(false);
    expect(requiresModifier("mod-enter-multiline", "a\nb")).toBe(true);
  });
});

describe("enterIntent", () => {
  test("KEY-43: Ctrl+Enter on macOS sends everything now during a served turn, elsewhere it keeps its own use", () => {
    const live = { working: true, live: true, queued: 2 };
    expect(enterIntent(key("ctrl"), state(live))).toBe("now");
    expect(enterIntent(key("ctrl"), state({ ...live, queued: 0, prompt: "" }))).toBe("now");
    expect(enterIntent(key("ctrl"), state({ ...live, live: false }))).toBe("steer-queued");
    expect(enterIntent(key("meta"), state(live))).toBe("alternate");
    expect(enterIntent(key("ctrl"), state({ ...live, mac: false }))).toBe("alternate");
    expect(enterIntent(key("ctrl", { repeat: true }), state(live))).toBe("swallow");
  });

  test("Enter sends, Shift+Enter is a new line, another key is not ours", () => {
    expect(enterIntent(key(), state())).toBe("send");
    expect(enterIntent(key("shift"), state())).toBe("newline");
    expect(enterIntent(key("alt"), state({ working: false }))).toBe("newline");
    expect(enterIntent(key("alt"), state({ working: true }))).toBe("alternate");
    expect(enterIntent(key("alt shift"), state())).toBeNull();
    expect(enterIntent({ ...key(), key: "j", ctrlKey: true }, state())).toBe("newline");
    expect(enterIntent({ ...key(), key: "a" }, state())).toBeNull();
  });

  test("an input method's Enter and a held Enter never send", () => {
    expect(enterIntent(key("", { isComposing: true }), state())).toBeNull();
    expect(enterIntent(key("", { keyCode: 229 }), state())).toBeNull();
    expect(enterIntent(key("", { repeat: true }), state())).toBe("swallow");
    expect(enterIntent(key("shift", { repeat: true }), state())).toBe("newline");
  });

  test("with mod+Enter to send, Enter is a new line and mod+Enter sends", () => {
    const needs = state({ shortcut: "mod-enter" });
    expect(enterIntent(key(), needs)).toBe("newline");
    expect(enterIntent(key("meta"), needs)).toBe("send");
    expect(enterIntent(key("ctrl"), { ...needs, mac: false })).toBe("send");
  });

  test("the multi-line mode sends on Enter until the prompt has a second line", () => {
    expect(enterIntent(key(), state({ shortcut: "mod-enter-multiline" }))).toBe("send");
    expect(enterIntent(key(), state({ shortcut: "mod-enter-multiline", prompt: "a\nb" }))).toBe("newline");
    expect(enterIntent(key("meta"), state({ shortcut: "mod-enter-multiline", prompt: "a\nb" }))).toBe("send");
  });

  test("a touch keyboard's Enter is a new line", () => {
    expect(enterIntent(key(), state({ coarse: true }))).toBe("newline");
    expect(enterIntent(key("meta"), state({ coarse: true }))).toBe("next");
  });

  test("mod+Enter is the other follow-up in a turn, the next session when idle, the background in a new session", () => {
    expect(enterIntent(key("meta"), state({ working: true }))).toBe("alternate");
    expect(enterIntent(key("meta"), state())).toBe("next");
    expect(enterIntent(key("meta"), state({ pristine: true }))).toBe("background");
    expect(enterIntent(key("meta"), state({ pristine: true, working: true }))).toBe("background");
  });

  test("mod+alt+Enter sends in the background from a new session, and opens a new one otherwise", () => {
    expect(enterIntent(key("meta alt"), state({ pristine: true }))).toBe("background");
    expect(enterIntent(key("meta alt"), state())).toBe("new");
    expect(enterIntent(key("meta alt"), state({ shortcut: "mod-enter" }))).toBe("new");
  });

  test("when mod+Enter sends, the other actions take Shift", () => {
    const needs = state({ shortcut: "mod-enter" });
    expect(enterIntent(key("meta shift"), { ...needs, working: true })).toBe("alternate");
    expect(enterIntent(key("meta shift"), needs)).toBe("next");
    expect(enterIntent(key("meta shift"), { ...needs, pristine: true })).toBe("background");
  });

  test("ctrl+Enter and mod+shift+Enter send the oldest queued message now", () => {
    expect(enterIntent(key("ctrl"), state({ queued: 2 }))).toBe("steer-queued");
    expect(enterIntent(key("meta shift"), state({ queued: 2 }))).toBe("steer-queued");
    // Off macOS ctrl is the modifier of the composer's own chords, so only an empty composer gives it away.
    expect(enterIntent(key("ctrl"), state({ queued: 2, mac: false }))).toBe("next");
    expect(enterIntent(key("ctrl"), state({ queued: 2, mac: false, prompt: " " }))).toBe("steer-queued");
    // With nothing queued the keys keep what they did before.
    expect(enterIntent(key("ctrl"), state())).toBe("next");
    expect(enterIntent(key("meta shift"), state())).toBeNull();
  });

  test("a held sending chord is swallowed", () => {
    expect(enterIntent(key("meta", { repeat: true }), state())).toBe("swallow");
    expect(enterIntent(key("ctrl", { repeat: true }), state({ queued: 1 }))).toBe("swallow");
  });
});

describe("followUp", () => {
  test("a served session steers or queues on its server", () => {
    expect(followUp({ setting: "steer", alternate: false, served: true, files: 0 })).toEqual({
      action: "steer",
      where: "server",
      notice: null,
    });
    expect(followUp({ setting: "steer", alternate: true, served: true, files: 0 })).toMatchObject({
      action: "queue",
      where: "server",
    });
    expect(followUp({ setting: "queue", alternate: true, served: true, files: 0 })).toMatchObject({ action: "steer" });
  });

  test("an adapter without steering queues in the window and says so", () => {
    expect(followUp({ setting: "steer", alternate: false, served: false, files: 0 })).toEqual({
      action: "queue",
      where: "window",
      notice: "This agent cannot be steered during a turn. The message was queued.",
    });
    expect(followUp({ setting: "queue", alternate: false, served: false, files: 0 })).toEqual({
      action: "queue",
      where: "window",
      notice: null,
    });
  });

  test("a message with attachments waits in the window, where its files are", () => {
    expect(followUp({ setting: "steer", alternate: false, served: true, files: 2 })).toEqual({
      action: "queue",
      where: "window",
      notice: "Attachments cannot join a running turn. The message was queued.",
    });
    expect(followUp({ setting: "queue", alternate: false, served: true, files: 1 })).toEqual({
      action: "queue",
      where: "window",
      notice: null,
    });
  });
});

describe("afterRefusal", () => {
  const ended = "The turn already ended. Send the message as a new prompt.";
  const waiting = "A message is already waiting. Queue this one to keep them in order.";

  test("a message that met the end of its turn waits in the window and starts the next one", () => {
    for (const action of ["steer", "queue", "follow_up", "alternate_follow_up"] as const)
      expect(afterRefusal(ended, action)).toBe("window");
  });

  test("a message sent while a command runs waits in the window for its end", () => {
    const command = "A command is running, not a turn. Send the message when it ends.";
    for (const action of ["steer", "queue"] as const) expect(afterRefusal(command, action)).toBe("window");
  });

  test("a message that would overtake one that waits is queued behind it", () => {
    expect(afterRefusal(waiting, "steer")).toBe("server");
    expect(afterRefusal(waiting, "follow_up")).toBe("server");
    expect(afterRefusal(waiting, "queue")).toBeNull();
  });

  test("no other error sends a message twice", () => {
    expect(afterRefusal("The connection closed.", "follow_up")).toBeNull();
  });
});

describe("sendFollowUp", () => {
  const send = async (...refusals: string[]) => {
    const calls: string[] = [];
    await sendFollowUp("steer", {
      server: async (action) => {
        calls.push(action);
        const reason = refusals.shift();
        if (reason) throw new Error(reason);
      },
      wait: () => calls.push("wait"),
      taken: () => calls.push("taken"),
    });
    return calls;
  };

  test("only a message the server took moves on to another session", async () => {
    expect(await send()).toEqual(["steer", "taken"]);
    expect(await send("A message is already waiting. Queue this one to keep them in order.")).toEqual([
      "steer",
      "queue",
      "taken",
    ]);
    expect(await send("The turn already ended. Send the message as a new prompt.")).toEqual(["steer", "wait"]);
    await expect(send("The connection closed.")).rejects.toThrow("The connection closed.");
  });
});

describe("other composer keys", () => {
  test("alt+ArrowUp edits the last queued message", () => {
    const up = { key: "ArrowUp", altKey: true, shiftKey: false, metaKey: false, ctrlKey: false };
    expect(isEditQueuedKey(up)).toBe(true);
    expect(isEditQueuedKey({ ...up, altKey: false })).toBe(false);
    expect(isEditQueuedKey({ ...up, metaKey: true })).toBe(false);
    expect(isEditQueuedKey({ ...up, isComposing: true })).toBe(false);
  });

  test("mod+S stashes, and Ctrl+S on macOS too, by the physical key on another layout", () => {
    const s = { key: "s", code: "KeyS", altKey: false, shiftKey: false, metaKey: true, ctrlKey: false };
    expect(isStashKey(s, true)).toBe(true);
    expect(isStashKey({ ...s, key: "ы" }, true)).toBe(true);
    expect(isStashKey({ ...s, metaKey: false, ctrlKey: true }, false)).toBe(true);
    expect(isStashKey({ ...s, metaKey: false, ctrlKey: true }, true)).toBe(true);
    expect(isStashKey({ ...s, ctrlKey: true }, true)).toBe(false);
    expect(isStashKey(s, false)).toBe(false);
    expect(isStashKey({ ...s, shiftKey: true }, true)).toBe(false);
    expect(isStashKey({ ...s, repeat: true }, true)).toBe(false);
  });
});

describe("primaryAction (CHAT-17, CHAT-18, CHAT-19)", () => {
  const at = (more: Partial<Parameters<typeof primaryAction>[0]> = {}) =>
    primaryAction({
      cloneReason: null,
      missingAgent: false,
      command: false,
      served: false,
      content: false,
      files: 0,
      editing: false,
      working: false,
      paused: false,
      queued: 0,
      followUp: "steer",
      ...more,
    });

  test("an idle composer sends", () => {
    expect(at({ content: true })).toEqual({ kind: "send", label: "Send message" });
    expect(at()).toEqual({ kind: "send", label: "Send message" });
  });

  test("an empty composer stops the running turn, or resumes a held queue", () => {
    expect(at({ working: true })).toEqual({ kind: "stop", label: "Stop" });
    expect(at({ paused: true, queued: 2 })).toEqual({ kind: "resume", label: "Resume thread" });
    // A turn that still runs is stopped first; a queue that is not held needs no button.
    expect(at({ working: true, paused: true, queued: 2 }).kind).toBe("stop");
    expect(at({ queued: 2 }).kind).toBe("send");
  });

  test("during a turn a message steers where the agent can be steered, and waits in the queue elsewhere", () => {
    expect(at({ working: true, content: true, served: true })).toEqual({ kind: "steer", label: "Steer message" });
    expect(at({ working: true, content: true, served: true, followUp: "queue" })).toEqual({
      kind: "queue",
      label: "Queue message",
    });
    expect(at({ working: true, content: true, served: false }).kind).toBe("queue");
    // Attachments are this window's: they cannot join a turn on the server.
    expect(at({ working: true, content: true, served: true, files: 1 }).kind).toBe("queue");
  });

  test("a command of a served session runs, it is not sent to the model", () => {
    expect(at({ content: true, served: true, command: true })).toEqual({ kind: "run", label: "Run command" });
    expect(at({ working: true, content: true, served: true, command: true }).kind).toBe("run");
    // With a file it is a message; another adapter's agent reads its own commands from the prompt.
    expect(at({ content: true, served: true, command: true, files: 1 }).kind).toBe("send");
    expect(at({ content: true, served: false, command: true }).kind).toBe("send");
  });

  test("a queued message open in the composer is updated, whatever else is going on", () => {
    expect(at({ editing: true, content: true, working: true })).toEqual({
      kind: "update",
      label: "Update queued message",
    });
    expect(at({ editing: true }).kind).toBe("update");
  });

  test("a project still cloning and a missing agent come first", () => {
    expect(at({ cloneReason: "The project is still cloning", content: true })).toEqual({
      kind: "unavailable",
      label: "The project is still cloning",
    });
    expect(at({ missingAgent: true, content: true })).toEqual({
      kind: "retry",
      label: "Retry connecting to Agent CLI",
    });
    // A command needs no agent.
    expect(at({ missingAgent: true, content: true, served: true, command: true }).kind).toBe("run");
  });
});

describe("a retry whose attachments are gone (CHAT-54)", () => {
  test("the app's refusals for a file that is missing are told from every other one", () => {
    // `validate_attachments` of the app, and a private draft's uploads.
    expect(
      isLostAttachment(
        "An attachment is missing or outside Agent storage. Your draft is unchanged. Attach the file again.",
      ),
    ).toBe(true);
    expect(
      isLostAttachment(
        new Error(
          "This attachment is no longer in the private draft. Attach it again. The rest of your draft is unchanged.",
        ),
      ),
    ).toBe(true);
    expect(isLostAttachment("The attachment is no longer available. Attach it again.")).toBe(true);
  });

  test("a turn that runs, a clone and a missing agent are not a lost file", () => {
    expect(isLostAttachment("A turn is running. Your draft is unchanged.")).toBe(false);
    expect(isLostAttachment("The project is still cloning. Your draft is still here.")).toBe(false);
    expect(isLostAttachment(new Error("Agent CLI is unavailable. Your draft is still here."))).toBe(false);
    expect(isLostAttachment("Attachments cannot join a running turn. The message was queued.")).toBe(false);
    expect(isLostAttachment(undefined)).toBe(false);
  });
});

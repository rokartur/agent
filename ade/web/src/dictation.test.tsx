// The presentational parts of voice input rendered to a string: the labels a screen reader and the e2e suite find.
import { createRef, type ComponentProps } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, test } from "vitest";
import {
  DictationControls,
  LevelMeter,
  VOICE_COMMAND_HINT,
  VoiceButton,
  VoiceNote,
  VoicePill,
  barHeight,
  cancelsByCopyKey,
  type DictationHandle,
} from "./dictation.tsx";
import { voiceError } from "./voice";
import { RecorderFace } from "./voice-recorder.tsx";

const noop = () => {};

/** The buttons of a rendered string: their attributes and their visible text, as the ui kit nests spans inside. */
function buttons(markup: string) {
  return [...markup.matchAll(/<button\b([^>]*)>([\s\S]*?)<\/button>/g)].map((found) => ({
    label: /aria-label="([^"]*)"/.exec(found[1] ?? "")?.[1] ?? (found[2] ?? "").replace(/<[^>]+>/g, ""),
    disabled: /\sdisabled=""/.test(found[1] ?? ""),
  }));
}

describe("the mic button (VO-01, VO-06)", () => {
  test("idle it starts voice input and names its shortcut", () => {
    const html = renderToStaticMarkup(<VoiceButton phase="idle" shortcut="Mod+Shift+D" onClick={noop} />);
    expect(html).toContain('type="button"');
    expect(html).toContain('aria-pressed="false"');
    expect(html).toMatch(/title="Start voice input \((⌘|Ctrl)\+Shift\+D\)"/);
    expect(buttons(html)).toEqual([{ label: "Start voice input", disabled: false }]);
  });

  test("without a shortcut the tooltip is the label alone", () => {
    const html = renderToStaticMarkup(<VoiceButton phase="idle" shortcut={false} onClick={noop} />);
    expect(html).toContain('title="Start voice input"');
  });

  test("while it records it is the stop button and says what Escape does", () => {
    for (const phase of ["preparing", "recording"] as const) {
      const html = renderToStaticMarkup(<VoiceButton phase={phase} onClick={noop} />);
      expect(html).toContain('aria-pressed="true"');
      expect(html).toContain("Esc discards the recording");
      expect(buttons(html)).toEqual([{ label: "Stop voice input", disabled: false }]);
    }
  });

  test("while it transcribes, or another thread records, it cannot be pressed", () => {
    const transcribing = renderToStaticMarkup(<VoiceButton phase="transcribing" onClick={noop} />);
    expect(buttons(transcribing)).toEqual([{ label: "Transcribing voice input", disabled: true }]);
    const busy = renderToStaticMarkup(<VoiceButton phase="idle" busy onClick={noop} />);
    expect(buttons(busy)).toEqual([{ label: "Start voice input", disabled: true }]);
    expect(busy).toContain("Voice input is recording in another thread");
  });

  test("after an error a click starts over", () => {
    const html = renderToStaticMarkup(<VoiceButton phase="error" onClick={noop} />);
    expect(buttons(html)).toEqual([{ label: "Start voice input", disabled: false }]);
  });

  test("it is T3 Code's 28 px button with the toolbar's 16 px microphone", () => {
    const html = renderToStaticMarkup(<VoiceButton phase="idle" onClick={noop} />);
    const button = /<button\b[^>]*\bclass="([^"]*)"/.exec(html)?.[1] ?? "";
    expect(button.split(" ")).toContain("size-7");
    expect(button.split(" ")).not.toContain("size-8");
    const glyph = /<span\b[^>]*\bclass="([^"]*)"/.exec(html)?.[1] ?? "";
    expect(glyph.split(" ")).toEqual(expect.arrayContaining(["toolbar-glyph", "size-4"]));
    expect(html).toContain("mask-image");
    // The glyph changes while it records; the button keeps its size.
    const recording = renderToStaticMarkup(<VoiceButton phase="recording" onClick={noop} />);
    expect((/<button\b[^>]*\bclass="([^"]*)"/.exec(recording)?.[1] ?? "").split(" ")).toContain("size-7");
    expect(recording).not.toContain("toolbar-glyph");
  });
});

describe("the recording pill (VO-04, VO-05)", () => {
  const pill = (state: ComponentProps<typeof VoicePill>["state"], elapsed: number) =>
    renderToStaticMarkup(<VoicePill state={state} elapsed={elapsed} onCancel={noop} />);

  test("says it listens, shows the time and offers to discard", () => {
    const html = pill({ phase: "recording", mode: "transcribe", partial: "", levels: [0.2, 0.9] }, 65);
    expect(html).toContain('role="group"');
    expect(html).toContain('aria-label="Voice input"');
    expect(html).toContain('<span role="status">Listening…</span>');
    expect(html).toContain("1:05");
    expect(buttons(html)).toEqual([{ label: "Discard recording", disabled: false }]);
  });

  test("shows the words heard so far without reading each change out", () => {
    const html = pill({ phase: "recording", mode: "transcribe", partial: "fix the parser", levels: [] }, 2);
    expect(html).toMatch(/aria-hidden="true"[^>]*><bdi>fix the parser<\/bdi>/);
    expect(html).toContain('<span role="status" class="sr-only">Listening…</span>');
  });

  test("in the message field it draws the voice, goes on from the draft and marks each word for the dots to find", () => {
    const html = renderToStaticMarkup(
      <VoicePill
        state={{ phase: "recording", mode: "transcribe", partial: "fix the parser", levels: [0.4] }}
        elapsed={2}
        look="dots"
        before="Please"
        onCancel={noop}
      />,
    );
    expect(html).toContain('data-look="dots"');
    expect(html).toContain("Please <bdi>");
    expect([...html.matchAll(/data-word="true">([^<]*)</g)].map((found) => found[1])).toEqual(["fix", "the", "parser"]);
    expect(html).not.toContain("height:");
    expect(html).toContain('<span role="status" class="sr-only">Listening…</span>');
  });

  test("before the microphone opens it says it starts, without a time", () => {
    const html = pill({ phase: "preparing", mode: "transcribe", partial: "", levels: [] }, 0);
    expect(html).toContain('<span role="status">Starting…</span>');
    expect(html).not.toContain("0:00");
    expect(buttons(html)).toEqual([{ label: "Discard recording", disabled: false }]);
  });

  test("while it transcribes there is nothing left to discard", () => {
    const html = pill({ phase: "transcribing", mode: "transcribe", partial: "", levels: [] }, 9);
    expect(html).toContain('<span role="status">Transcribing…</span>');
    expect(html).not.toContain("0:09");
    expect(buttons(html)).toEqual([]);
  });

  test("an audio recording is named as one", () => {
    const html = pill({ phase: "recording", mode: "audio", partial: "", levels: [] }, 1);
    expect(html).toContain('aria-label="Audio recording"');
  });

  test("the meter always has 24 bars, taller for louder sound, and a still mark for reduced motion", () => {
    const html = renderToStaticMarkup(<LevelMeter levels={[0, 1]} />);
    expect(html.match(/height:/g)).toHaveLength(24);
    expect(html.match(/height:12%/g)).toHaveLength(23);
    expect(html.match(/height:100%/g)).toHaveLength(1);
    expect(html).toContain('aria-hidden="true"');
    expect(html).toContain("motion-reduce:hidden");
    expect(html).toContain("motion-reduce:inline-block");
    const long = renderToStaticMarkup(<LevelMeter levels={Array.from({ length: 40 }, () => 1)} />);
    expect(long.match(/height:100%/g)).toHaveLength(24);
  });

  test("a bar is never shorter than 12% nor taller than 100%", () => {
    expect(barHeight(-1)).toBe(12);
    expect(barHeight(0)).toBe(12);
    expect(barHeight(5)).toBe(100);
    expect(barHeight(0.5)).toBeGreaterThan(barHeight(0.25));
  });
});

describe("the composer's /voice (CMD-20, KEY-17)", () => {
  test("the composer holds the controls by a typed ref and reads a refusal's sentence from the answer", () => {
    const handle = createRef<DictationHandle>();
    const element = <DictationControls ref={handle} shortcut={false} />;
    expect((element.props as { ref?: unknown }).ref).toBe(handle);
    // What the composer's command does with the handle; tsc checks these lines against the contract.
    const voiceCommand = async (controls: DictationHandle) => {
      const answer = await controls.start({ enter: "stop" });
      if (!answer.started) throw new Error(`${answer.reason}: ${answer.message}`);
      return controls.recording();
    };
    expect(voiceCommand).toBeTypeOf("function");
  });

  test("a recording started by the command names the key that ends it, until it transcribes", () => {
    const pill = (phase: "preparing" | "recording" | "transcribing", hint?: string) =>
      renderToStaticMarkup(
        <VoicePill
          state={{ phase, mode: "transcribe", partial: "", levels: [] }}
          elapsed={3}
          hint={hint}
          onCancel={noop}
        />,
      );
    expect(VOICE_COMMAND_HINT).toBe("Enter to finish");
    expect(pill("recording", VOICE_COMMAND_HINT)).toContain(">Enter to finish</span>");
    expect(pill("preparing", VOICE_COMMAND_HINT)).toContain(">Enter to finish</span>");
    expect(pill("transcribing", VOICE_COMMAND_HINT)).not.toContain("Enter to finish");
    // The mic button's own recording sends on Enter, so it shows no such line.
    expect(pill("recording")).not.toContain("Enter to finish");
  });

  test("Ctrl+C drops the recording as in the CLI, unless it is copying a selection", () => {
    const key = (change: Partial<Parameters<typeof cancelsByCopyKey>[0]> = {}) => ({
      key: "c",
      ctrlKey: true,
      metaKey: false,
      altKey: false,
      shiftKey: false,
      ...change,
    });
    const nothing = () => false;
    expect(cancelsByCopyKey(key(), nothing)).toBe(true);
    expect(cancelsByCopyKey(key({ key: "C" }), nothing)).toBe(true);
    expect(cancelsByCopyKey(key(), () => true)).toBe(false);
    // Copy on a Mac, and every other chord with C, are not the CLI's key.
    expect(cancelsByCopyKey(key({ ctrlKey: false, metaKey: true }), nothing)).toBe(false);
    expect(cancelsByCopyKey(key({ metaKey: true }), nothing)).toBe(false);
    expect(cancelsByCopyKey(key({ shiftKey: true }), nothing)).toBe(false);
    expect(cancelsByCopyKey(key({ altKey: true }), nothing)).toBe(false);
    expect(cancelsByCopyKey(key({ key: "v" }), nothing)).toBe(false);
    // The selection is looked at for a Ctrl+C only.
    let asked = 0;
    const counted = () => {
      asked += 1;
      return false;
    };
    cancelsByCopyKey(key({ key: "Enter", ctrlKey: false }), counted);
    cancelsByCopyKey(key({ key: "a" }), counted);
    expect(asked).toBe(0);
    cancelsByCopyKey(key(), counted);
    expect(asked).toBe(1);
  });
});

describe("the error note (VO-06)", () => {
  test("a blocked microphone names the label, keeps the instruction and opens settings", () => {
    const error = voiceError("microphone-blocked: Allow Microphone for Agent in System Settings.");
    const html = renderToStaticMarkup(<VoiceNote error={error} onRetry={noop} onSettings={noop} onDismiss={noop} />);
    expect(html).toContain('role="alert"');
    expect(html).toContain("Mic blocked");
    expect(html).toContain("Allow Microphone for Agent in System Settings.");
    expect(buttons(html).map((button) => button.label)).toEqual(["Open settings", "Dismiss"]);
  });

  test("a refused Speech Recognition is named in sight and opens settings", () => {
    const error = voiceError("speech-blocked: Allow Speech Recognition for Agent in System Settings.");
    const html = renderToStaticMarkup(<VoiceNote error={error} onRetry={noop} onSettings={noop} onDismiss={noop} />);
    expect(html).toContain(">Speech Recognition blocked</span>");
    expect(buttons(html).map((button) => button.label)).toEqual(["Open settings", "Dismiss"]);
  });

  test("without settings to open, a blocked microphone shows its instruction and no dead button", () => {
    const error = voiceError("microphone-blocked: Allow Agent to use the microphone in your system sound settings.");
    const html = renderToStaticMarkup(<VoiceNote error={error} explain onDismiss={noop} />);
    expect(html).toContain("<span>. Allow Agent to use the microphone in your system sound settings.</span>");
    expect(buttons(html).map((button) => button.label)).toEqual(["Dismiss"]);
  });

  test("a failed transcription offers Retry, other failures Try again", () => {
    const failed = voiceError("transcription-failed: whisper-server failed: busy");
    const retry = renderToStaticMarkup(<VoiceNote error={failed} onRetry={noop} onSettings={noop} onDismiss={noop} />);
    expect(buttons(retry).map((button) => button.label)).toEqual(["Retry", "Dismiss"]);
    const broken = voiceError("microphone-failed: The input device stopped.");
    const again = renderToStaticMarkup(<VoiceNote error={broken} onRetry={noop} onDismiss={noop} />);
    expect(buttons(again).map((button) => button.label)).toEqual(["Try again", "Dismiss"]);
  });

  test("a place away from this device that failed is named in sight (VOX-01)", () => {
    const away = voiceError("environment-failed: Studio did not answer at http://127.0.0.1:4000.");
    const named = renderToStaticMarkup(<VoiceNote error={away} onRetry={noop} onDismiss={noop} />);
    // Which computer did not take the recording is on the page, not only in a tooltip.
    expect(named).toContain("<span>. Studio did not answer at http://127.0.0.1:4000.</span>");
    expect(named).toContain(">Try again</button>");
  });

  test("no speech is a note with nothing to press but Dismiss", () => {
    const silent = voiceError({ code: "no-speech", message: "Heard nothing." });
    const html = renderToStaticMarkup(<VoiceNote error={silent} onRetry={noop} onSettings={noop} onDismiss={noop} />);
    expect(html).toContain("No speech heard");
    expect(buttons(html).map((button) => button.label)).toEqual(["Dismiss"]);
  });
});

describe("the audio recorder's dialog (VO-09)", () => {
  const face: ComponentProps<typeof RecorderFace> = {
    phase: "idle",
    levels: [],
    elapsed: 0,
    blocked: "",
    busy: false,
    error: null,
    onStart: noop,
    onStop: noop,
    onCancel: noop,
    onSettings: noop,
    onDismiss: noop,
  };

  test("nothing records before Start is pressed", () => {
    const html = renderToStaticMarkup(<RecorderFace {...face} />);
    expect(buttons(html)).toEqual([
      { label: "Cancel", disabled: false },
      { label: "Start recording", disabled: false },
    ]);
    expect(html).not.toContain("Recording…");
  });

  test("a device that cannot record says why and cannot start", () => {
    const html = renderToStaticMarkup(
      <RecorderFace {...face} blocked="Cannot run ffmpeg. Install it: brew install ffmpeg" />,
    );
    expect(html).toContain('<p role="alert">Cannot run ffmpeg. Install it: brew install ffmpeg</p>');
    expect(buttons(html)).toEqual([
      { label: "Cancel", disabled: false },
      { label: "Start recording", disabled: true },
    ]);
  });

  test("while dictation records elsewhere it waits", () => {
    const html = renderToStaticMarkup(<RecorderFace {...face} busy />);
    expect(html).toContain("Voice input is recording in another thread. Stop it to record audio.");
    expect(buttons(html).at(-1)).toEqual({ label: "Start recording", disabled: true });
  });

  test("while recording it shows the time and the two ways to end", () => {
    const html = renderToStaticMarkup(<RecorderFace {...face} phase="recording" levels={[0.4]} elapsed={12} />);
    expect(html).toContain('aria-label="Audio recording"');
    expect(html).toContain('<span role="status">Recording…</span>');
    expect(html).toContain("0:12");
    expect(buttons(html)).toEqual([
      { label: "Discard", disabled: false },
      { label: "Stop and attach", disabled: false },
    ]);
  });

  test("while it saves there is nothing to start", () => {
    const html = renderToStaticMarkup(<RecorderFace {...face} phase="transcribing" />);
    expect(html).toContain('<p role="status">Saving the recording…</p>');
    expect(buttons(html).at(-1)).toEqual({ label: "Start recording", disabled: true });
  });

  test("a failure shows its sentence under the label", () => {
    const error = voiceError("microphone-blocked: Allow Microphone for Agent in System Settings.");
    const html = renderToStaticMarkup(<RecorderFace {...face} phase="error" error={error} />);
    expect(html).toContain('<p class="text-sm text-secondary">Allow Microphone for Agent in System Settings.</p>');
    expect(buttons(html).map((button) => button.label)).toEqual([
      "Open settings",
      "Dismiss",
      "Cancel",
      "Start recording",
    ]);
  });
});

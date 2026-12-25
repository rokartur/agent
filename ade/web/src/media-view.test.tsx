// The thread's attachments rendered to a string: the picture viewer's controls, the audio player, and which view each
// kind of file gets. Nothing here reads a file or plays a sound: those paths run in audio.test.ts and the e2e suite.
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, test } from "vitest";
import type { AudioPlayerState } from "./audio";
import { AudioPlayerFace, AudioPlayerView } from "./audio-player.tsx";
import { FileChip, MediaAttachment, MediaImage, ViewerBar } from "./media-view.tsx";

const noop = () => {};

/** The buttons of a rendered string: their attributes and their visible text, as the ui kit nests spans inside. */
function buttons(markup: string) {
  return [...markup.matchAll(/<button\b([^>]*)>([\s\S]*?)<\/button>/g)].map((found) => ({
    label: /aria-label="([^"]*)"/.exec(found[1] ?? "")?.[1] ?? (found[2] ?? "").replace(/<[^>]+>/g, ""),
    disabled: /\sdisabled=""/.test(found[1] ?? ""),
  }));
}

describe("the picture viewer's controls (AT-03)", () => {
  test("a fitted picture can only be zoomed in, and can be copied", () => {
    const html = renderToStaticMarkup(<ViewerBar zoom={1} onZoom={noop} onCopy={noop} />);
    expect(html).toContain('role="toolbar"');
    expect(html).toContain('aria-label="Image viewer"');
    expect(html).toContain('<span role="status" class="w-12 text-center tabular-nums">100%</span>');
    expect(buttons(html)).toEqual([
      { label: "Zoom out", disabled: true },
      { label: "Zoom in", disabled: false },
      { label: "Fit", disabled: true },
      { label: "Copy image", disabled: false },
    ]);
  });

  test("at the largest size it can only go back", () => {
    const html = renderToStaticMarkup(<ViewerBar zoom={8} onZoom={noop} />);
    expect(html).toContain(">800%</span>");
    expect(buttons(html)).toEqual([
      { label: "Zoom out", disabled: false },
      { label: "Zoom in", disabled: true },
      { label: "Fit", disabled: false },
    ]);
  });

  test("the keys are named in the tooltips", () => {
    const html = renderToStaticMarkup(<ViewerBar zoom={1.5} onZoom={noop} />);
    expect(html).toContain('title="Zoom out (-)"');
    expect(html).toContain('title="Zoom in (+)"');
    expect(html).toContain(">150%</span>");
  });
});

describe("a file without a preview (AT-06)", () => {
  test("shows its name, whole in the tooltip", () => {
    const html = renderToStaticMarkup(<FileChip name="a-very-long-report-name.pdf" />);
    expect(html).toContain(
      '<span class="truncate" title="a-very-long-report-name.pdf">a-very-long-report-name.pdf</span>',
    );
    expect(html).toContain("mask-image");
  });

  test("a name is text, never markup", () => {
    const html = renderToStaticMarkup(<FileChip name={'<img src=x onerror="1">.txt'} />);
    expect(html).not.toContain("<img");
    expect(html).toContain("&lt;img src=x onerror=&quot;1&quot;&gt;.txt");
  });
});

describe("a picture in the thread (AT-02)", () => {
  test("is a button that opens the viewer, closed at first", () => {
    const html = renderToStaticMarkup(<MediaImage src="data:image/png;base64,AAAA" name="shot.png" />);
    expect(buttons(html)).toEqual([{ label: "Open shot.png", disabled: false }]);
    expect(html).toContain('<img src="data:image/png;base64,AAAA" alt="shot.png"');
    expect(html).not.toContain("Image viewer");
  });

  test("an unnamed picture is image.png", () => {
    const html = renderToStaticMarkup(<MediaImage src="data:image/png;base64,AAAA" />);
    expect(html).toContain('aria-label="Open image.png"');
  });
});

describe("the audio player (AT-04)", () => {
  const idle: AudioPlayerState = { status: "idle", duration: 0, position: 0, peaks: [], error: "" };
  const face = (state: AudioPlayerState) =>
    renderToStaticMarkup(<AudioPlayerFace name="voice.wav" state={state} onToggle={noop} onSeek={noop} />);

  test("before the first play it shows the name, a flat waveform and no time", () => {
    const html = face(idle);
    expect(html).toContain('role="group"');
    expect(html).toContain('aria-label="Audio voice.wav"');
    expect(buttons(html)).toEqual([{ label: "Play voice.wav", disabled: false }]);
    expect(html).toContain('role="slider"');
    expect(html).toContain('aria-label="Position in voice.wav"');
    expect(html).toContain('aria-valuetext="0:00 of 0:00"');
    expect(html).toContain('aria-disabled="true"');
    expect(html.match(/height:14%/g)).toHaveLength(48);
    expect(html).toContain("–:––");
  });

  test("while the file is decoded the button waits", () => {
    expect(buttons(face({ ...idle, status: "loading" }))).toEqual([{ label: "Play voice.wav", disabled: true }]);
  });

  test("while it plays it offers pause, and the slider and the bars follow the position", () => {
    const html = face({ status: "playing", duration: 10, position: 2.5, peaks: [0, 0.5, 1, 0.25], error: "" });
    expect(buttons(html)).toEqual([{ label: "Pause voice.wav", disabled: false }]);
    expect(html).toContain('aria-valuemin="0"');
    expect(html).toContain('aria-valuemax="10"');
    expect(html).toContain('aria-valuenow="3"');
    expect(html).toContain('aria-valuetext="0:02 of 0:10"');
    expect(html).toContain('aria-disabled="false"');
    expect(html).toContain("0:02 / 0:10");
    expect([...html.matchAll(/height:(\d+)%/g)].map((found) => found[1])).toEqual(["14", "57", "100", "36"]);
    expect(html.match(/bg-foreground/g)).toHaveLength(1);
    expect(html.match(/bg-secondary\/40/g)).toHaveLength(3);
  });

  test("a file that cannot be played says so", () => {
    const html = face({ ...idle, status: "error", error: "This audio could not be played." });
    expect(html).toContain('<span role="alert">This audio could not be played.</span>');
  });

  test("the view is the idle player until the page has made its player", () => {
    const html = renderToStaticMarkup(
      <AudioPlayerView name="voice.wav" load={() => Promise.reject(new Error("unused"))} />,
    );
    expect(buttons(html)).toEqual([{ label: "Play voice.wav", disabled: false }]);
  });
});

describe("an attachment of a sent prompt (AT-01, AT-04, AT-05, AT-06)", () => {
  const attachment = (path: string) =>
    renderToStaticMarkup(
      <QueryClientProvider client={new QueryClient()}>
        <MediaAttachment path={path} />
      </QueryClientProvider>,
    );

  test("every kind is the target of the same menu, named after the file", () => {
    for (const name of ["notes.txt", "voice.wav", "clip.mp4", "shot.png", "photo.heic"]) {
      const html = attachment(`/home/.agents/ade/blobs/ab/${name}`);
      expect(html).toContain(`aria-label="${name} attachment"`);
      expect(html).toContain('aria-haspopup="menu"');
    }
  });

  test("a recording is a player", () => {
    const html = attachment("/home/.agents/ade/blobs/ab/voice.wav");
    expect(html).toContain('aria-label="Audio voice.wav"');
    expect(buttons(html)).toEqual([{ label: "Play voice.wav", disabled: false }]);
  });

  test("a video is a tile that plays on request", () => {
    const html = attachment("/home/.agents/ade/blobs/ab/clip.mp4");
    expect(html).toContain('title="clip.mp4"');
    expect(buttons(html)).toEqual([{ label: "Play", disabled: false }]);
    expect(html).not.toContain("<video");
  });

  test("a picture is its name until its thumbnail has loaded, and so is one the webview cannot draw", () => {
    for (const name of ["shot.png", "photo.heic", "notes.txt"]) {
      const html = attachment(`/home/.agents/ade/blobs/ab/${name}`);
      expect(html).toContain(`<span class="truncate" title="${name}">${name}</span>`);
      expect(buttons(html)).toEqual([]);
      expect(html).not.toContain("<img");
    }
  });
});

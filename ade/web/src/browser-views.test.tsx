// The browser tab's views rendered to a string: the start page, a failed page and the rows over the page. The native
// page and its placement exist only in the app, where browser.e2e.ts drives them.
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, test } from "vitest";
import {
  NoticeBar,
  PickBar,
  ProblemView,
  RECENT_SHOWN,
  StartPage,
  problemCopy,
  replacesPage,
} from "./browser-views.tsx";

const noop = () => {};
const ENTITIES: Record<string, string> = { "&#x27;": "'", "&quot;": '"', "&lt;": "<", "&gt;": ">", "&amp;": "&" };
const text = (markup: string) =>
  markup
    .replace(/<[^>]+>/g, " ")
    .replace(/&#x27;|&quot;|&lt;|&gt;|&amp;/g, (entity) => ENTITIES[entity] ?? entity)
    .replace(/\s+/g, " ");
const labels = (markup: string) => [...markup.matchAll(/aria-label="([^"]*)"/g)].map((found) => found[1]);

describe("the start page (BRW-01, BRW-09)", () => {
  test("lists the worktree's servers and the recent pages, newest first, with a way to forget each", () => {
    const recent = Array.from({ length: RECENT_SHOWN + 2 }, (_, index) => ({
      url: `https://example.com/${index}`,
      title: index === 0 ? "" : `Page ${index}`,
      visited: 100 - index,
    }));
    const markup = renderToStaticMarkup(
      <StartPage recent={recent} servers={[{ port: 5173, command: "vite" }]} onOpen={noop} onForget={noop} />,
    );
    expect(text(markup)).toContain("localhost:5173 · vite");
    expect(text(markup)).toContain("Recently visited");
    expect(labels(markup)).toContain("Forget https://example.com/0");
    expect(labels(markup)).toContain("Forget Page 1");
    expect(labels(markup)).not.toContain(`Forget Page ${RECENT_SHOWN}`);
    expect(markup.match(/title="https:\/\/example\.com\//g)).toHaveLength(RECENT_SHOWN);
  });

  test("two start pages in one document name their sections by ids of their own (BTAB-05)", () => {
    const recent = [{ url: "https://example.com/", title: "Example", visited: 1 }];
    const page = <StartPage recent={recent} servers={[]} onOpen={noop} onForget={noop} />;
    const markup = renderToStaticMarkup(
      <>
        {page}
        {page}
      </>,
    );
    const ids = [...markup.matchAll(/ id="([^"]*)"/g)].map((found) => found[1]);
    expect(ids).toHaveLength(4);
    expect(new Set(ids).size).toBe(4);
    const named = [...markup.matchAll(/ aria-labelledby="([^"]*)"/g)].map((found) => found[1]);
    expect(named.toSorted()).toEqual(ids.toSorted());
  });

  test("says when it is still looking for servers, and when there are none", () => {
    const looking = renderToStaticMarkup(<StartPage recent={[]} servers={undefined} onOpen={noop} onForget={noop} />);
    expect(text(looking)).toContain("Looking for servers…");
    expect(text(looking)).not.toContain("Recently visited");
    const none = renderToStaticMarkup(<StartPage recent={[]} servers={[]} onOpen={noop} onForget={noop} />);
    expect(text(none)).toContain("No local servers found in this worktree.");
  });
});

describe("problems (BRW-05, BRW-06)", () => {
  test("a page that failed or crashed takes the page's place with a way to try again", () => {
    const failed = renderToStaticMarkup(
      <ProblemView problem={{ kind: "unreachable", url: "http://127.0.0.1:9/x" }} onRetry={noop} />,
    );
    expect(text(failed)).toContain("This page can't be reached");
    expect(text(failed)).toContain("127.0.0.1:9 did not answer");
    expect(text(failed)).toContain("Try again");
    const crashed = renderToStaticMarkup(
      <ProblemView problem={{ kind: "crashed", url: "http://127.0.0.1:9/" }} onRetry={noop} />,
    );
    expect(text(crashed)).toContain("This page stopped working");
    expect(text(crashed)).toContain("Reload");
    expect(replacesPage({ kind: "crashed", url: "" })).toBe(true);
    expect(replacesPage({ kind: "download", url: "" })).toBe(false);
    expect(replacesPage(null)).toBe(false);
  });

  test("a local file names its path, never a loopback address", () => {
    const copy = problemCopy({ kind: "unreachable", url: "file:///tmp/site/index%20page.html" });
    expect(copy.description).toContain("/tmp/site/index page.html");
    expect(copy.description).not.toContain("127.0.0.1");
  });

  test("a download offers the user's browser only for a web address", () => {
    const web = renderToStaticMarkup(
      <NoticeBar
        problem={{ kind: "download", url: "https://example.com/a.zip" }}
        onOpenOutside={noop}
        onDismiss={noop}
      />,
    );
    expect(text(web)).toContain("Download not saved");
    expect(text(web)).toContain("Open in your browser");
    expect(labels(web)).toContain("Dismiss");
    const blocked = renderToStaticMarkup(
      <NoticeBar problem={{ kind: "blocked", url: "tauri://localhost/" }} onOpenOutside={noop} onDismiss={noop} />,
    );
    expect(text(blocked)).toContain("Address not opened");
    expect(text(blocked)).not.toContain("Open in your browser");
  });
});

describe("picking (PICK-01)", () => {
  test("says what a click does and how to stop", () => {
    const markup = renderToStaticMarkup(<PickBar onCancel={noop} />);
    expect(markup).toContain('role="status"');
    expect(text(markup)).toContain("Click an element to attach it to the message. Escape cancels.");
    expect(text(markup)).toContain("Cancel");
  });
});

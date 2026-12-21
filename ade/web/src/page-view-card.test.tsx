// The row of a `Page` call rendered to a string.
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, test } from "vitest";
import { PageCard } from "./page-view-card.tsx";
import type { PageCall } from "./page-view";

const noop = () => {};
const text = (markup: string) => markup.replace(/<[^>]+>/g, " ").replace(/\s+/g, " ");
const page: PageCall = {
  title: "Plan",
  url: "http://127.0.0.1:41000/9f8e7d/1",
  saved: "/home/me/.agents/sessions/s/pages/1.html",
  mocks: [],
  waiting: false,
  answer: null,
  failed: null,
};

describe("the Page row (PAGE-01)", () => {
  test("offers the browser tab, the user's browser and the saved copy", () => {
    const markup = text(renderToStaticMarkup(<PageCard page={page} onOpen={noop} onOpenOutside={noop} />));
    expect(markup).toContain("Plan");
    expect(markup).toContain("Open in the browser tab");
    expect(markup).toContain("Open in your browser");
    expect(markup).toContain("Open the saved copy");
    expect(markup).toContain("Saved as /home/me/.agents/sessions/s/pages/1.html");
  });

  test("without a browser tab offers only the user's browser", () => {
    const markup = text(renderToStaticMarkup(<PageCard page={page} onOpenOutside={noop} />));
    expect(markup).not.toContain("Open in the browser tab");
    expect(markup).not.toContain("Open the saved copy");
    expect(markup).toContain("Open in your browser");
  });

  test("shows the wait, the choices, the answer and a failure", () => {
    const waiting = text(
      renderToStaticMarkup(
        <PageCard page={{ ...page, url: null, waiting: true, mocks: ["Dense", "Roomy"] }} onOpenOutside={noop} />,
      ),
    );
    expect(waiting).toContain("Waiting for the page to answer");
    expect(waiting).toContain("Choices: Dense, Roomy");
    const answered = renderToStaticMarkup(<PageCard page={{ ...page, answer: "Roomy" }} onOpenOutside={noop} />);
    expect(text(answered)).toContain("Answer Roomy");
    const failed = renderToStaticMarkup(
      <PageCard page={{ ...page, url: null, saved: null, failed: "No browser." }} onOpenOutside={noop} />,
    );
    expect(failed).toContain('role="alert"');
    expect(text(failed)).toContain("No browser.");
  });
});

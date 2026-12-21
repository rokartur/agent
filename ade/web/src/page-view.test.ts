import { describe, expect, it } from "vitest";
import { pageOfCall } from "./page-view";
import type { Call } from "./thread";

const text = (value: string) => ({ type: "content", content: { type: "text", text: value } });
/** What the CLI's Page tool returns once it sent the page, with the user's answer when it waited for one. */
const sentText = (url: string, saved: string, answer = "") =>
  text(`Sent ${url} to the user's browser, saved as ${saved}.${answer ? `\n${answer}` : ""}`);

const call = (overrides: Partial<Call>): Call => ({
  id: "t1",
  title: 'Page {"title":"Plan","html":"<p>hi</p>"}',
  kind: "other",
  status: "in_progress",
  input: { title: "Plan", html: "<p>hi</p>" },
  content: [],
  output: null,
  ...overrides,
});

describe("pageOfCall", () => {
  it("reads the page the agent sent and where it is saved", () => {
    expect(
      pageOfCall(
        call({
          status: "completed",
          content: [sentText("http://127.0.0.1:41000/9f8e7d/1", "/home/me/.agents/sessions/s/pages/1.html")],
        }),
      ),
    ).toEqual({
      title: "Plan",
      url: "http://127.0.0.1:41000/9f8e7d/1",
      saved: "/home/me/.agents/sessions/s/pages/1.html",
      mocks: [],
      waiting: false,
      answer: null,
      failed: null,
    });
  });

  it("waits for the page while the call runs, and shows the answer it returned", () => {
    const mocks = {
      title: "Which?",
      wait: true,
      mocks: [
        { name: "Dense", html: "<i>a</i>" },
        { name: "Roomy", html: "<i>b</i>" },
      ],
    };
    const running = pageOfCall(call({ title: `Page ${JSON.stringify(mocks).slice(0, 160)}…`, input: mocks }));
    expect(running).toMatchObject({ title: "Which?", url: null, mocks: ["Dense", "Roomy"], waiting: true });
    const progress = pageOfCall(
      call({ input: mocks, content: [text("waiting for http://100.64.0.2:41000/ab/2, Esc cancels")] }),
    );
    expect(progress).toMatchObject({ url: "http://100.64.0.2:41000/ab/2", waiting: true });
    const done = pageOfCall(
      call({
        input: mocks,
        status: "completed",
        content: [sentText("http://100.64.0.2:41000/ab/2", "/tmp/p/2.html", "The user picked mock B: Roomy.")],
      }),
    );
    expect(done).toMatchObject({ waiting: false, answer: "The user picked mock B: Roomy." });
  });

  it("reports a page that failed", () => {
    const failed = pageOfCall(call({ status: "failed", content: [text("Pass exactly one of html and mocks.")] }));
    expect(failed).toMatchObject({ failed: "Pass exactly one of html and mocks.", url: null });
  });

  it("is no page for other tools or a page link that is not a web address", () => {
    expect(pageOfCall(call({ title: "Read /tmp/a", input: { file_path: "/tmp/a" } }))).toBeNull();
    expect(pageOfCall(call({ title: "Page", input: { html: "<p>x</p>" } }))).toBeNull();
    const file = pageOfCall(call({ status: "completed", content: [sentText("file:///etc/passwd", "/x")] }));
    expect(file?.url).toBeNull();
  });
});

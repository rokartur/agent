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
  it("is no page for other tools or a page link that is not a web address", () => {
    expect(pageOfCall(call({ title: "Read /tmp/a", input: { file_path: "/tmp/a" } }))).toBeNull();
    expect(pageOfCall(call({ title: "Page", input: { html: "<p>x</p>" } }))).toBeNull();
    const file = pageOfCall(call({ status: "completed", content: [sentText("file:///etc/passwd", "/x")] }));
    expect(file?.url).toBeNull();
  });
});

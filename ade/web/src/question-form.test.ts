import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { expect, test } from "vitest";
import { QuestionForm } from "./question-form";

const onReply = () => Promise.resolve();
const html = (message: string, schema: unknown) =>
  renderToStaticMarkup(createElement(QuestionForm, { message, schema, onReply }));
/** Each opening tag of `name` in `markup`. */
const tags = (markup: string, name: string) => markup.match(new RegExp(`<${name}\\b[^>]*>`, "g")) ?? [];

test("a secret is typed into a masked field that never holds its value in the page", () => {
  const schema = {
    type: "object",
    properties: { token: { type: "string", title: "Token", writeOnly: true, default: "sk-default-do-not-show" } },
    required: ["token"],
  };
  const markup = html("Paste the deploy token.", schema);
  const [field] = tags(markup, "input");
  expect(field).toContain('type="password"');
  expect(field).toContain('autoComplete="off"');
  expect(field).toContain('aria-required="true"');
  expect(field).not.toContain("value=");
  expect(markup).not.toContain("sk-default-do-not-show");
  expect(markup).toContain("Hidden as you type");
  expect(markup).not.toContain("Attach files to answer");
});

test("a choice is asked over the field with nothing picked and nothing to send yet", () => {
  const markup = html("Which one?", {
    type: "object",
    properties: { size: { type: "string", title: "Size", enum: ["Small", "Large"] } },
    required: ["size"],
  });
  const options = tags(markup, "button").filter((tag) => tag.includes("aria-pressed="));
  expect(options.map((tag) => /aria-pressed="(\w+)" aria-keyshortcuts="(\d)"/.exec(tag)?.slice(1))).toEqual([
    ["false", "1"],
    ["false", "2"],
  ]);
  expect(markup).toContain("Choose an option above");
  expect(tags(markup, "button").find((tag) => tag.includes('aria-label="Submit answer"'))).toContain("disabled");
  expect(markup).toContain('aria-label="Dismiss question without answering"');
});

test("a message that is one of the questions is not repeated over the others", () => {
  const properties = {
    sizes: { type: "string", title: "Page sizes", description: "Which page sizes?", enum: ["20", "50"] },
    style: { type: "string", title: "Style", description: "How should it be split?", enum: ["Cursor", "Offset"] },
  };
  const repeated = html("How should it be split?", { type: "object", properties });
  expect(repeated).toContain("Which page sizes?");
  expect(repeated).not.toContain("How should it be split?");
  expect(html("Two choices first.", { type: "object", properties })).toContain("Two choices first.");
});

test("a question with a field it cannot show can be declined and not answered", () => {
  const markup = html("Where?", { type: "object", properties: { at: { type: "object", properties: {} } } });
  expect(markup).toContain("fields Agent cannot show");
  expect(markup).toContain('aria-label="More answer options"');
  expect(markup).not.toContain('aria-label="Submit');
});

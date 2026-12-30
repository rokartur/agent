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

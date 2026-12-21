import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, test } from "vitest";
import { QuestionForm } from "./question-form";

const onReply = () => Promise.resolve();
const html = (message: string, schema: unknown) =>
  renderToStaticMarkup(createElement(QuestionForm, { message, schema, onReply }));
/** Each opening tag of `name` in `markup`. */
const tags = (markup: string, name: string) => markup.match(new RegExp(`<${name}\\b[^>]*>`, "g")) ?? [];
/** The button whose text has `label`. */
const button = (markup: string, label: string) =>
  (markup.match(/<button\b[^>]*>.*?<\/button>/gs) ?? []).find((found) => found.includes(label));
/** Whether a button's opening tag has the `disabled` attribute; its classes name `disabled:` too. */
const disabled = (found: string | undefined) => /^<button\b[^>]*\sdisabled=""/.test(found ?? "");

const option = (label: string) => ({ const: label, title: label, description: `${label} described` });
const cli = {
  type: "object",
  properties: {
    q0: {
      type: "string",
      title: "Storage",
      description: "Which **database**?",
      oneOf: [option("Postgres"), option("SQLite")],
    },
    q0_typed: { type: "string", title: "Type something." },
    q1: { type: "array", title: "Parts", description: "Which parts?", items: { anyOf: [option("api"), option("ui")] } },
    q1_typed: { type: "string", title: "Type something." },
  },
};
const plan = {
  type: "object",
  properties: {
    next: {
      type: "string",
      title: "Next",
      oneOf: [
        { const: "implement", title: "Implement the plan" },
        { const: "keep", title: "Keep planning" },
      ],
    },
  },
  required: ["next"],
};

describe("the first question of the CLI's form", () => {
  const markup = html("Which **database**?\nWhich parts?", cli);

  test("offers its options unpressed, in a group the question names", () => {
    const options = tags(markup, "button").filter((tag) => tag.includes("aria-pressed"));
    expect(options).toHaveLength(2);
    expect(options.every((tag) => tag.includes('aria-pressed="false"'))).toBe(true);
    expect(options.map((tag) => /aria-keyshortcuts="([^"]+)"/.exec(tag)?.[1])).toEqual(["1", "2"]);
    const group = tags(markup, "div").find((tag) => tag.includes('role="group"'))!;
    const named = /aria-labelledby="([^"]+)"/.exec(group)![1];
    expect(markup).toContain(`id="${named}"`);
    expect(markup).toMatch(/<strong[^>]*>database<\/strong>/);
    expect(markup).toContain("Postgres described");
    expect(markup).toContain("1/2");
  });

  test("takes an answer of the user's own and can be skipped, declined or dismissed", () => {
    expect(tags(markup, "textarea")[0]).toContain(
      'placeholder="Type your own answer, or leave this blank to use the selected option"',
    );
    expect(disabled(button(markup, "Next question"))).toBe(false);
    expect(button(markup, "Decline")).toBeDefined();
    expect(markup).toContain('aria-label="Dismiss question without answering"');
    expect(markup).not.toContain("Previous");
  });

  test("puts the focus nowhere by itself", () => {
    expect(markup).not.toMatch(/autofocus/i);
  });
});

test("a plan decision shows the plan and cannot be sent before one of its options is picked", () => {
  const markup = html("The plan is ready.\n\n1. Read the code\n2. Fix it", plan);
  expect(markup).toContain("Read the code");
  expect(markup).toContain("Implement the plan");
  expect(markup).not.toContain('aria-pressed="true"');
  expect(tags(markup, "textarea")).toEqual([]);
  expect(markup).not.toContain("Attach files to answer");
  expect(disabled(button(markup, "Submit answer"))).toBe(true);
  expect(markup).not.toMatch(/autofocus/i);
});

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

test("the optional composer controls sit before Submit only while a nonsecret answer occupies the composer", () => {
  const withControls = (schema: unknown) =>
    renderToStaticMarkup(
      createElement(QuestionForm, { message: "Choose a database.", schema, onReply, controlsSlot: () => {} }),
    );
  const rendered = withControls(cli);
  expect(rendered).toContain('data-question-controls=""');
  expect(rendered.indexOf("data-question-controls")).toBeLessThan(rendered.indexOf("Next question"));
  expect(html("Choose a database.", cli)).not.toContain("data-question-controls");
  expect(withControls(plan)).not.toContain("data-question-controls");
  expect(withControls({ type: "object", properties: { secret: { type: "string", writeOnly: true } } })).not.toContain(
    "data-question-controls",
  );
});

test("the paperclip accepts files only for an open editable answer on a connection offering uploads", () => {
  const form = (schema: unknown, requestKey: string) =>
    renderToStaticMarkup(
      createElement(QuestionForm, {
        owner: "fixture",
        requestKey,
        message: "Choose a database.",
        schema,
        onReply,
      }),
    );
  const offered = { _meta: { agent: { questionAttachments: { private: false, maxTotalBytes: 268435456 } } } };
  const key = JSON.stringify("question-1");
  for (const markup of [form(cli, key), form({ ...cli, ...offered }, "1")]) {
    expect(markup).not.toContain('type="file"');
    expect(button(markup, "Attach files to answer")).toContain('aria-disabled="true"');
  }
  const enabled = form({ ...cli, ...offered }, key);
  const attach = button(enabled, "Attach files to answer");
  expect(attach).toBeDefined();
  expect(disabled(attach)).toBe(false);
  expect(attach).not.toContain('aria-disabled="true"');
  expect(tags(enabled, "input").filter((field) => field.includes('type="file"'))).toHaveLength(1);
  expect(form({ ...plan, ...offered }, key)).not.toContain("Attach files to answer");
  const secret = { ...offered, properties: { q0: cli.properties.q0, q0_typed: { type: "string", writeOnly: true } } };
  expect(form(secret, key)).not.toContain("Attach files to answer");
});

test("a consent is offered as Yes and No with neither picked, whatever default the agent names", () => {
  const schema = {
    type: "object",
    properties: { share: { type: "boolean", title: "Share", description: "Share crash reports?", default: true } },
    required: ["share"],
  };
  const markup = html("Telemetry", schema);
  expect(tags(markup, "button").filter((tag) => tag.includes('aria-pressed="false"'))).toHaveLength(2);
  expect(markup).not.toContain('aria-pressed="true"');
  expect(disabled(button(markup, "Submit answer"))).toBe(true);
  // The message is not the question here, so it stays above it.
  expect(markup).toContain("Telemetry");
});

test("a form without fields is confirmed only by a press of Accept", () => {
  const markup = html("Delete the branch `old`?", { type: "object", properties: {} });
  expect(markup).toMatch(/<code[^>]*>old<\/code>/);
  expect(disabled(button(markup, "Accept"))).toBe(false);
  expect(button(markup, "Decline")).toBeDefined();
  expect(markup).not.toMatch(/autofocus/i);
});

test("a form with a field that cannot be shown can only be declined", () => {
  const schema = { type: "object", properties: { address: { type: "object" }, name: { type: "string" } } };
  const markup = html("Where to?", schema);
  expect(markup).toContain("address (object)");
  expect(button(markup, "Decline")).toBeDefined();
  expect(button(markup, "Accept")).toBeUndefined();
  expect(button(markup, "Submit answer")).toBeUndefined();
  expect(tags(markup, "input")).toEqual([]);
});

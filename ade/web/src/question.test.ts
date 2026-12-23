import { describe, expect, test } from "vitest";
import {
  answered,
  answerFailure,
  ask,
  CANCEL,
  DECLINE,
  emptyDraft,
  pick,
  problem,
  reply,
  restore,
  summary,
  write,
  type Draft,
  type Question,
} from "./question";

test("a missing acknowledgement does not claim failure or encourage a blind retry", () => {
  const failed = "Your answer was not sent.";
  for (const reason of [
    "The connection was lost before the agent confirmed your answer. Check whether the question is still open before trying again.",
    "Agent did not confirm the answer in time. Check whether the question is still open before trying again.",
    "The agent did not confirm your answer. Check the connection and the attached files.",
  ]) {
    expect(answerFailure(failed, reason, false)).toBe(`${reason} Your answers are kept.`);
    expect(answerFailure(failed, new Error(reason), true)).toBe(`${reason} Your answers are kept.`);
    expect(answerFailure(failed, `${reason} private value`, true)).toBe(`${failed} Your answers are kept. Try again.`);
  }
  const offline = "The session is offline. Reconnect and try again.";
  expect(answerFailure(failed, new Error(offline), false)).toBe(
    `${failed} ${offline} Your answers are kept. Try again.`,
  );
});

/** `question_form` of cli/src/acp.rs for the four questions of its own test. */
const cli = {
  type: "object",
  properties: {
    q0: { type: "string", title: "One", description: "One?", oneOf: [option("A", "first"), option("B")] },
    q0_typed: { type: "string", title: "Type something." },
    q1: { type: "array", title: "Many", description: "Many?", items: { anyOf: [option("X"), option("Y")] } },
    q1_typed: { type: "string", title: "Type something." },
    q2: { type: "string", title: "Own", description: "Own?", oneOf: [option("C"), option("D")] },
    q2_typed: { type: "string", title: "Type something." },
    q3: { type: "string", title: "Skip", description: "Skip?", oneOf: [option("E"), option("F")] },
    q3_typed: { type: "string", title: "Type something." },
  },
};
const cliMessage = "One?\nMany?\nOwn?\nSkip?";

/** `approve_plan` of cli/src/acp.rs. */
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

function option(label: string, description = "") {
  return { const: label, title: label, description };
}

/** The drafts of `questions` after `steps` ran on the question each one names. */
function fill(questions: Question[], steps: [string, (question: Question, draft: Draft) => Draft][]) {
  const drafts: Record<string, Draft> = {};
  for (const question of questions) drafts[question.id] = emptyDraft(question);
  for (const [id, step] of steps) {
    const question = questions.find((question) => question.id === id)!;
    drafts[id] = step(question, drafts[id]);
  }
  return drafts;
}

const picks =
  (...values: string[]) =>
  (question: Question, draft: Draft) =>
    values.reduce((draft, value) => pick(question, draft, value), draft);
const types = (text: string) => (question: Question, draft: Draft) => write(question, draft, text);

describe("the CLI's AskUserQuestion form", () => {
  const { questions, context, unsupported } = ask(cliMessage, cli);

  test("is one question per pick, with its `_typed` field as the answer of the user's own", () => {
    expect(unsupported).toEqual([]);
    expect(questions.map((question) => [question.id, question.kind, question.header, question.text])).toEqual([
      ["q0", "choice", "One", "One?"],
      ["q1", "multi", "Many", "Many?"],
      ["q2", "choice", "Own", "Own?"],
      ["q3", "choice", "Skip", "Skip?"],
    ]);
    expect(questions.map((question) => question.typed)).toEqual(["q0_typed", "q1_typed", "q2_typed", "q3_typed"]);
    expect(questions[0].choices).toEqual([
      { value: "A", label: "A", description: "first" },
      { value: "B", label: "B", description: "" },
    ]);
    expect(questions.every((question) => !question.required && !question.secret)).toBe(true);
    // The message only repeats the questions, so it is not shown a second time.
    expect(context).toBe("");
  });

  test("sends what `form_answers` reads: a pick, picks with typed text, typed text over a pick, nothing for a skip", () => {
    const drafts = fill(questions, [
      ["q0", picks("B")],
      ["q1", picks("Y", "X")],
      ["q1", types(" Z ")],
      ["q2", picks("C")],
      ["q2", types("mine")],
    ]);
    expect(reply(questions, drafts)).toEqual({
      action: "accept",
      content: { q0: "B", q1: ["X", "Y"], q1_typed: "Z", q2_typed: "mine" },
    });
    // The review shows the same answers in words.
    expect(questions.map((question) => summary(question, drafts[question.id]!))).toEqual(["B", "X, Y, Z", "mine", ""]);
  });

  test("every question can be skipped, and nothing answered is an accept of no content, which the CLI reads as declined", () => {
    const drafts = fill(questions, []);
    expect(questions.map((question) => answered(question, drafts[question.id]))).toEqual([false, false, false, false]);
    expect(questions.map((question) => problem(question, drafts[question.id]))).toEqual([null, null, null, null]);
    expect(reply(questions, drafts)).toEqual({ action: "accept", content: {} });
  });

  test("a second press of a multi-select option takes it back, and of a single choice keeps it", () => {
    const [one, many] = questions;
    expect(picks("X", "Y", "X")(many, emptyDraft(many)).picked).toEqual(["Y"]);
    expect(picks("A", "A")(one, emptyDraft(one)).picked).toEqual(["A"]);
    expect(picks("A", "B")(one, emptyDraft(one)).picked).toEqual(["B"]);
    // An option the question never offered is not an answer.
    expect(picks("Z")(one, emptyDraft(one)).picked).toEqual([]);
  });

  test("typed text and a single pick replace each other, and the replaced text can be taken back", () => {
    const one = questions[0];
    const typed = write(one, pick(one, emptyDraft(one), "A"), "my own");
    expect(typed).toMatchObject({ picked: [], text: "my own" });
    const picked = pick(one, typed, "B");
    expect(picked).toMatchObject({ picked: ["B"], text: "", aside: "my own" });
    expect(restore(picked)).toMatchObject({ picked: [], text: "my own", aside: "" });
    // Blank text is no answer, so it leaves the pick alone.
    expect(write(one, pick(one, emptyDraft(one), "A"), "  ").picked).toEqual(["A"]);
  });
});

describe("a plan decision", () => {
  const message = "The plan is ready.\n\n1. Read the code\n2. Fix it";
  const { questions, context } = ask(message, plan);

  test("shows the plan as the question and takes only one of its two options", () => {
    expect(questions).toHaveLength(1);
    expect(questions[0]).toMatchObject({ id: "next", kind: "choice", header: "Next", text: message, typed: null });
    expect(questions[0].required).toBe(true);
    expect(context).toBe("");
  });

  test("is never answered by default", () => {
    const draft = emptyDraft(questions[0]);
    expect(draft.picked).toEqual([]);
    expect(answered(questions[0], draft)).toBe(false);
    expect(problem(questions[0], draft)).toBe("Choose an option to continue.");
  });

  test("sends the picked decision", () => {
    expect(reply(questions, fill(questions, [["next", picks("implement")]]))).toEqual({
      action: "accept",
      content: { next: "implement" },
    });
    expect(reply(questions, fill(questions, [["next", picks("keep")]]))).toEqual({
      action: "accept",
      content: { next: "keep" },
    });
  });
});

test("declining and dismissing are ACP's two refusals", () => {
  expect(DECLINE).toEqual({ action: "decline" });
  expect(CANCEL).toEqual({ action: "cancel" });
});

describe("Codex's questions, as ade-core folds them", () => {
  const schema = {
    type: "object",
    properties: {
      color_typed: { type: "string" },
      color: { type: "string", title: "Color", description: "Which color?", oneOf: [option("red", "warm")] },
      token: { type: "string", writeOnly: true, title: "Token", description: "Paste the token." },
      pin: { type: "string", writeOnly: true, title: "PIN", description: "PIN?", oneOf: [option("skip")] },
      pin_typed: { type: "string", writeOnly: true },
    },
  };
  const { questions, context } = ask("Codex asks 3 questions.", schema);

  test("keep the order of the questions, whichever side their typed field is on", () => {
    expect(questions.map((question) => [question.id, question.kind, question.typed, question.secret])).toEqual([
      ["color", "choice", "color_typed", false],
      ["token", "text", "token", true],
      ["pin", "choice", "pin_typed", true],
    ]);
    expect(context).toBe("Codex asks 3 questions.");
  });

  test("a secret is sent as typed, spaces included, and no message repeats it", () => {
    const drafts = fill(questions, [
      ["token", types(" s3cret value ")],
      ["pin", types("0042")],
    ]);
    expect(reply(questions, drafts)).toEqual({
      action: "accept",
      content: { token: " s3cret value ", pin_typed: "0042" },
    });
    expect(questions.map((question) => summary(question, drafts[question.id]!))).toEqual(["", "Hidden", "Hidden"]);
    const short = { ...questions[1], minLength: 40 };
    expect(problem(short, drafts.token)).toBe("Use at least 40 characters.");
  });
});

describe("an MCP or ACP form", () => {
  const schema = {
    type: "object",
    properties: {
      email: { type: "string", title: "Email", format: "email" },
      site: { type: "string", title: "Site", format: "uri" },
      day: { type: "string", title: "Day", format: "date" },
      at: { type: "string", title: "At", format: "date-time" },
      name: { type: "string", title: "Name", minLength: 2, maxLength: 5, default: "Ada" },
      seats: { type: "integer", title: "Seats", minimum: 1, maximum: 10 },
      ratio: { type: "number", title: "Ratio", description: "Between 0 and 1.", minimum: 0, maximum: 1 },
      share: { type: "boolean", title: "Share", description: "Share crash reports?", default: true },
      tier: { type: "string", title: "Tier", enum: ["free", "pro"], enumNames: ["Free", "Pro"], default: "pro" },
      tags: {
        type: "array",
        title: "Tags",
        minItems: 1,
        maxItems: 2,
        default: ["a"],
        items: {
          anyOf: [
            { const: "a", title: "Alpha" },
            { const: "b", title: "Beta" },
            { const: "c", title: "Gamma" },
          ],
        },
      },
      langs: { type: "array", title: "Langs", items: { type: "string", enum: ["rust", "ts"] } },
      key: { type: "string", title: "API key", format: "password", default: "never shown" },
    },
    required: ["email", "seats", "share", "tags"],
  };
  const { questions, context, unsupported } = ask("Set up the workspace.", schema);
  const by = (id: string) => questions.find((question) => question.id === id)!;

  test("is one question per field, headed by its title and asked with the message", () => {
    expect(unsupported).toEqual([]);
    expect(questions.map((question) => [question.id, question.kind])).toEqual([
      ["email", "text"],
      ["site", "text"],
      ["day", "text"],
      ["at", "text"],
      ["name", "text"],
      ["seats", "number"],
      ["ratio", "number"],
      ["share", "boolean"],
      ["tier", "choice"],
      ["tags", "multi"],
      ["langs", "multi"],
      ["key", "text"],
    ]);
    expect(by("email")).toMatchObject({ header: "Email", text: "Set up the workspace.", required: true });
    expect(by("ratio").text).toBe("Between 0 and 1.");
    // A described field no longer shows the message, so the form keeps it above the question.
    expect(context).toBe("Set up the workspace.");
    expect(by("tier").choices).toEqual([
      { value: "free", label: "Free", description: "" },
      { value: "pro", label: "Pro", description: "" },
    ]);
    expect(by("share").choices.map((choice) => [choice.value, choice.label])).toEqual([
      ["true", "Yes"],
      ["false", "No"],
    ]);
    expect(by("key").secret).toBe(true);
    // Only its own values answer a field without a typed companion.
    expect(by("tier").typed).toBeNull();
  });

  test("a default never answers a choice, a consent or a secret; it only fills plain text", () => {
    expect(emptyDraft(by("name")).text).toBe("Ada");
    expect(emptyDraft(by("share")).picked).toEqual([]);
    expect(emptyDraft(by("tier")).picked).toEqual([]);
    expect(emptyDraft(by("tags")).picked).toEqual([]);
    expect(emptyDraft(by("key")).text).toBe("");
    expect(answered(by("share"), emptyDraft(by("share")))).toBe(false);
  });

  test("a default the field cannot show is not sent unseen", () => {
    const { questions } = ask("When?", {
      type: "object",
      properties: {
        at: { type: "string", format: "date-time", default: "2026-01-31T10:00:00Z" },
        day: { type: "string", format: "date", default: "tomorrow" },
        mail: { type: "string", format: "email", default: "ada@example.com" },
      },
    });
    // The browser's date fields show an empty box for a value they cannot parse.
    expect(questions.map((question) => emptyDraft(question).text)).toEqual(["", "", "ada@example.com"]);
    expect(reply(questions, {})).toEqual({ action: "accept", content: { mail: "ada@example.com" } });
  });

  test("names what is wrong with an answer", () => {
    const wrong = (id: string, text: string) => problem(by(id), write(by(id), emptyDraft(by(id)), text));
    expect(wrong("email", "")).toBe("Answer this question to continue.");
    expect(wrong("email", "ada")).toBe("Enter an email address, such as name@example.com.");
    expect(wrong("email", "ada@example.com")).toBeNull();
    expect(wrong("site", "example")).toBe("Enter a full URL, such as https://example.com.");
    expect(wrong("site", "https://example.com/a")).toBeNull();
    expect(wrong("site", "")).toBeNull();
    expect(wrong("day", "31.01.2026")).toBe("Enter a date as YYYY-MM-DD.");
    expect(wrong("day", "2026-02-30")).toBe("Enter a date as YYYY-MM-DD.");
    expect(wrong("day", "2026-01-31")).toBeNull();
    expect(wrong("at", "tomorrow")).toBe("Enter a date and time.");
    expect(wrong("at", "2026-01-31T14:30")).toBeNull();
    expect(wrong("name", "A")).toBe("Use at least 2 characters.");
    expect(wrong("name", "Adabel")).toBe("Use at most 5 characters.");
    expect(wrong("seats", "")).toBe("Answer this question to continue.");
    expect(wrong("seats", "two")).toBe("Enter a number.");
    expect(wrong("seats", "2.5")).toBe("Enter a whole number.");
    expect(wrong("seats", "0")).toBe("Enter 1 or more.");
    expect(wrong("seats", "11")).toBe("Enter 10 or less.");
    expect(wrong("seats", "7")).toBeNull();
    expect(wrong("ratio", "1.5")).toBe("Enter 1 or less.");
    expect(wrong("ratio", "0.25")).toBeNull();
    expect(problem(by("share"), emptyDraft(by("share")))).toBe("Choose an option to continue.");
    expect(problem(by("tags"), emptyDraft(by("tags")))).toBe("Choose at least 1 option.");
    expect(problem(by("tags"), picks("a", "b", "c")(by("tags"), emptyDraft(by("tags"))))).toBe(
      "Choose at most 2 options.",
    );
    expect(problem(by("langs"), emptyDraft(by("langs")))).toBeNull();
  });

  test("sends each answer in the type its field declares and leaves skipped fields out", () => {
    const drafts = fill(questions, [
      ["email", types("ada@example.com")],
      ["day", types("2026-01-31")],
      ["at", types("2026-01-31T14:30")],
      ["name", types("")],
      ["seats", types(" 7 ")],
      ["ratio", types("0.25")],
      ["share", picks("false")],
      ["tier", picks("pro")],
      ["tags", picks("c", "a")],
      ["key", types("hunter2")],
    ]);
    const sent = reply(questions, drafts);
    expect(sent.action).toBe("accept");
    const { at, ...rest } = sent.content;
    expect(rest).toEqual({
      email: "ada@example.com",
      day: "2026-01-31",
      seats: 7,
      ratio: 0.25,
      share: false,
      tier: "pro",
      tags: ["a", "c"],
      key: "hunter2",
    });
    // The local time the field shows, as the RFC 3339 instant the schema's format asks for.
    expect(at).toBe(new Date("2026-01-31T14:30").toISOString());
  });
});

describe("forms that cannot be asked as questions", () => {
  test("a form without fields is a confirmation of the message", () => {
    const { questions, context, unsupported } = ask("Delete the branch?", { type: "object", properties: {} });
    expect(questions).toEqual([]);
    expect(unsupported).toEqual([]);
    expect(context).toBe("Delete the branch?");
    expect(reply(questions, {})).toEqual({ action: "accept", content: {} });
  });

  test("a field the form cannot show is named, never answered for the user", () => {
    const schema = {
      type: "object",
      properties: {
        who: { type: "string", title: "Who" },
        address: { type: "object", properties: { city: { type: "string" } } },
        tags: { type: "array", items: { type: "object" } },
        level: { type: "string", enum: [] },
      },
    };
    expect(ask("Fill in.", schema).unsupported).toEqual(["address (object)", "tags (array)", "level (string)"]);
  });

  test.each([null, undefined, "text", 7, [], { properties: 3 }])("a schema of %j has no fields", (schema) => {
    expect(ask("Go on?", schema)).toEqual({ questions: [], context: "Go on?", unsupported: [] });
  });

  test("a field named like a typed companion stays its own question when no choice owns it", () => {
    const schema = { type: "object", properties: { note_typed: { type: "string" }, a_other: { type: "string" } } };
    expect(ask("Notes", schema).questions.map((question) => [question.id, question.header])).toEqual([
      ["note_typed", "Question 1"],
      ["a_other", "Question 2"],
    ]);
  });
});

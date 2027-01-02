// An agent's question (`elicitation/create` in form mode) as the questions the composer asks one at a time, and the
// answers as the content the agent reads. The schemas are the ones `agent acp` and `agent serve` send for
// AskUserQuestion and a plan decision (cli/src/acp.rs), the ones ade-core folds Codex's questions into
// (ade/core/src/agents/codex.rs), and MCP's and ACP's flat forms. The mapping follows T3 Code's
// packages/provider-acp/src/server/elicitationForm.ts.
import { interpolate, msg, type Translate } from "./internationalization";

export type Choice = { value: string; label: string; description: string; preview?: string };

export type Question = {
  /** The schema property the answer goes to. */
  id: string;
  kind: "choice" | "multi" | "boolean" | "text" | "number";
  /** The field's title, or nothing. */
  header: string;
  /** Markdown. */
  text: string;
  choices: Choice[];
  /** The property typed text goes to: the field itself, a choice's `<id>_typed` companion, or null when only the
   * offered choices answer. */
  typed: string | null;
  /** Typed text is masked, kept out of the page's state and stored by ade-core as a placeholder. */
  secret: boolean;
  required: boolean;
  format: "email" | "uri" | "date" | "date-time" | null;
  integer: boolean;
  minLength: number | null;
  maxLength: number | null;
  minimum: number | null;
  maximum: number | null;
  minItems: number | null;
  maxItems: number | null;
  /** The schema's default for plain text and numbers. A default never picks a choice, fills a secret or a date. */
  initial: string;
};

export type Asked = {
  questions: Question[];
  /** The agent's message, when no question shows it as its own text. */
  context: string;
  /** The fields the form cannot show, each as `name (type)`: such a form is declined, never answered. */
  unsupported: string[];
};

/** One question's answer while the user works on it. `aside` is typed text a pick replaced, until it is restored. */
export type Draft = { picked: string[]; text: string; aside: string };

export type Reply = { action: "accept"; content: Record<string, unknown> } | { action: "decline" | "cancel" };

export const unconfirmedAttachmentAnswer = msg(
  "The agent did not confirm your answer. Check the connection and the attached files.",
);

// Only these complete local messages are safe to display when an answer contains a secret. A provider can echo
// private input even in an error. A lost acknowledgement also means the agent may already have the answer.
const unconfirmed = new Set([
  msg(
    "The connection was lost before the agent confirmed your answer. Check whether the question is still open before trying again.",
  ),
  msg("Agent did not confirm the answer in time. Check whether the question is still open before trying again."),
  unconfirmedAttachmentAnswer,
]);

export function answerFailure(failed: string, reason: unknown, secret: boolean, t: Translate): string {
  const message = reason instanceof Error ? reason.message : typeof reason === "string" ? reason : "";
  if (unconfirmed.has(message)) return `${t(message)} ${t("Your answers are kept.")}`;
  const why = secret ? "" : t(message);
  return `${failed}${why ? ` ${why.replace(/[.\s]*$/, ".")}` : ""} ${t("Your answers are kept. Try again.")}`;
}

/** The user refused to answer. */
export const DECLINE: Reply = { action: "decline" };
/** The user closed the question without a decision. */
export const CANCEL: Reply = { action: "cancel" };

type Property = Record<string, unknown>;

/** The optional text field a choice `<id>` takes an answer of the user's own in: `agent`'s and ade-core's `_typed`,
 * and the two names T3 Code folds. */
const COMPANIONS = ["_typed", "__other", "_other"];

/** A form's fields in the order the agent asks them. Rust sorts an object's keys, so ade-core lists them apart, in
 * `x-ade-order` (ade/core/src/agents/rpc.rs). */
export function fieldsOf(schema: unknown): [string, unknown][] {
  const form = record(schema);
  const fields = Object.entries(record(form?.properties) ?? {});
  const order = form?.["x-ade-order"];
  if (!Array.isArray(order)) return fields;
  const place = (name: string) => (order.includes(name) ? order.indexOf(name) : order.length);
  return fields.toSorted(([a], [b]) => place(a) - place(b));
}

export function ask(message: string, schema: unknown): Asked {
  const properties = fieldsOf(schema);
  const listed = record(schema)?.required;
  const required = new Set(Array.isArray(listed) ? listed.filter((name) => typeof name === "string") : []);
  const plain = (name: string) => {
    const property = record(properties.find(([id]) => id === name)?.[1]);
    return property && fieldKind(property) === "text" && !required.has(name) ? property : undefined;
  };
  // A choice's companion is part of its question, wherever the schema lists it.
  const companions = new Map<string, string>();
  for (const [id, value] of properties) {
    const kind = fieldKind(record(value) ?? {});
    if (kind !== "choice" && kind !== "multi") continue;
    const companion = COMPANIONS.map((suffix) => id + suffix).find(plain);
    if (companion) companions.set(id, companion);
  }
  const folded = new Set(companions.values());

  const questions: Question[] = [];
  const unsupported: string[] = [];
  for (const [id, value] of properties) {
    if (folded.has(id)) continue;
    const property = record(value) ?? {};
    const kind = fieldKind(property);
    const choices = kind === null ? null : choicesOf(kind, property);
    if (kind === null || choices === null) {
      unsupported.push(`${id} (${typeof property.type === "string" ? property.type : "unknown"})`);
      continue;
    }
    const companion = companions.get(id);
    const typed = kind === "text" || kind === "number" ? id : (companion ?? null);
    const secret = isSecret(property) || (companion !== undefined && isSecret(plain(companion) ?? {}));
    const fallback = property.default;
    const format = formatOf(property);
    questions.push({
      id,
      kind,
      header: text(property.title),
      text: text(property.description) || message,
      choices,
      typed,
      secret,
      required: required.has(id),
      format,
      integer: property.type === "integer",
      minLength: count(property.minLength),
      maxLength: count(property.maxLength),
      minimum: number(property.minimum),
      maximum: number(property.maximum),
      minItems: count(property.minItems),
      maxItems: count(property.maxItems),
      initial:
        // A date field shows an empty box for a default it cannot parse, which would then be sent unseen.
        secret || (kind !== "text" && kind !== "number") || format === "date" || format === "date-time"
          ? ""
          : typeof fallback === "string" || typeof fallback === "number"
            ? String(fallback)
            : "",
    });
  }
  const intro = message.trim();
  const texts = questions.map((question) => question.text.trim());
  return { questions, context: texts.includes(intro) || intro === texts.join("\n") ? "" : message, unsupported };
}

export function emptyDraft(question: Question): Draft {
  return { picked: [], text: question.initial, aside: "" };
}

/** `draft` after a press on the option `value`: a multi-select toggles it, a single choice takes it in place of
 * typed text, which is set aside. A value the question does not offer changes nothing. */
export function pick(question: Question, draft: Draft, value: string): Draft {
  if (!question.choices.some((choice) => choice.value === value)) return draft;
  if (question.kind === "multi") {
    const picked = draft.picked.includes(value)
      ? draft.picked.filter((other) => other !== value)
      : [...draft.picked, value];
    return { ...draft, picked };
  }
  return { picked: [value], text: "", aside: draft.text.trim() ? draft.text : draft.aside };
}

/** `draft` with `text` typed. Text of the user's own replaces a single choice's pick, as the CLI reads it. */
export function write(question: Question, draft: Draft, text: string): Draft {
  if (question.typed === null) return draft;
  if (question.kind === "choice" && text.trim()) return { picked: [], text, aside: "" };
  return { ...draft, text };
}

/** `draft` with the text a pick set aside back as the answer. */
export function restore(draft: Draft): Draft {
  return { picked: [], text: draft.aside, aside: "" };
}

export function answered(question: Question, draft: Draft) {
  return draft.picked.length > 0 || typedValue(question, draft) !== "";
}

/** A required question still has no answer: the form does not move past it. */
export function missing(question: Question, draft: Draft) {
  // A required list without a minimum is answered by picking nothing.
  if (question.kind === "multi" && !question.minItems) return false;
  return question.required && !answered(question, draft);
}

/** What stops `draft` from being sent, as a sentence for the user; null when it can go. It never quotes the answer. */
export function problem(question: Question, draft: Draft, t: Translate = interpolate): string | null {
  const { kind, minItems, maxItems } = question;
  if (missing(question, draft)) {
    if (kind === "multi") return atLeast(minItems ?? 1, t);
    return kind === "text" || kind === "number"
      ? t("Answer this question to continue.")
      : t("Choose an option to continue.");
  }
  if (!answered(question, draft)) return null;
  if (kind === "multi") {
    // The CLI's multi-select also takes typed text alone.
    if (minItems !== null && draft.picked.length < minItems && (draft.picked.length > 0 || question.required))
      return atLeast(minItems, t);
    if (maxItems !== null && draft.picked.length > maxItems)
      return maxItems === 1 ? t("Choose at most 1 option.") : t("Choose at most {count} options.", { count: maxItems });
    return null;
  }
  const value = typedValue(question, draft);
  if (value === "" || question.typed !== question.id) return null;
  return kind === "number" ? numberProblem(question, value, t) : textProblem(question, value, t);
}

/** The answers as the content of an accepted form. A question left empty has no entry. */
export function reply(questions: Question[], drafts: Record<string, Draft>) {
  const entries: [string, unknown][] = [];
  for (const question of questions) {
    const draft = drafts[question.id] ?? emptyDraft(question);
    const typed = typedValue(question, draft);
    const picked = question.choices.map((choice) => choice.value).filter((value) => draft.picked.includes(value));
    switch (question.kind) {
      case "boolean":
        if (picked.length > 0) entries.push([question.id, picked[0] === "true"]);
        break;
      case "choice":
        if (typed !== "" && question.typed) entries.push([question.typed, typed]);
        else if (picked.length > 0) entries.push([question.id, picked[0]]);
        break;
      case "multi":
        if (picked.length > 0 || question.required) entries.push([question.id, picked]);
        if (typed !== "" && question.typed) entries.push([question.typed, typed]);
        break;
      case "number":
        if (typed !== "") entries.push([question.id, Number(typed)]);
        break;
      case "text":
        if (typed !== "")
          entries.push([question.id, question.format === "date-time" ? new Date(typed).toISOString() : typed]);
        break;
    }
  }
  // Own properties for every name, `__proto__` too.
  return { action: "accept" as const, content: Object.fromEntries(entries) as Record<string, unknown> };
}

/** The typed answer as it is sent: a secret exactly as typed, anything else without the spaces around it. */
function typedValue(question: Question, draft: Draft) {
  if (question.typed === null) return "";
  return question.secret ? draft.text : draft.text.trim();
}

function atLeast(count: number, t: Translate) {
  return count === 1 ? t("Choose at least 1 option.") : t("Choose at least {count} options.", { count });
}

function textProblem({ format, minLength, maxLength }: Question, value: string, t: Translate) {
  const length = [...value].length;
  if (minLength !== null && length < minLength)
    return minLength === 1
      ? t("Use at least 1 character.")
      : t("Use at least {count} characters.", { count: minLength });
  if (maxLength !== null && length > maxLength)
    return maxLength === 1 ? t("Use at most 1 character.") : t("Use at most {count} characters.", { count: maxLength });
  switch (format) {
    case "email":
      return /^[^\s@]+@[^\s@]+\.[^\s@]+$/.test(value) ? null : t("Enter an email address, such as name@example.com.");
    case "uri":
      return URL.canParse(value) ? null : t("Enter a full URL, such as https://example.com.");
    case "date": {
      const day = /^\d{4}-\d{2}-\d{2}$/.test(value) ? new Date(`${value}T00:00:00Z`) : null;
      // 2026-02-30 parses as March 2.
      const real = day !== null && !Number.isNaN(day.getTime()) && day.toISOString().startsWith(value);
      return real ? null : t("Enter a date as YYYY-MM-DD.");
    }
    case "date-time":
      return /^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}/.test(value) && !Number.isNaN(Date.parse(value))
        ? null
        : t("Enter a date and time.");
    default:
      return null;
  }
}

function numberProblem({ integer, minimum, maximum }: Question, value: string, t: Translate) {
  const parsed = /^[+-]?(\d+\.?\d*|\.\d+)(e[+-]?\d+)?$/i.test(value) ? Number(value) : Number.NaN;
  if (!Number.isFinite(parsed)) return t("Enter a number.");
  // Past 2^53 a JSON number no longer holds the integer that was typed.
  if (integer && !Number.isSafeInteger(parsed)) return t("Enter a whole number.");
  if (minimum !== null && parsed < minimum) return t("Enter {minimum} or more.", { minimum });
  if (maximum !== null && parsed > maximum) return t("Enter {maximum} or less.", { maximum });
  return null;
}

/** How a schema property is asked; null for one the form cannot show. */
function fieldKind(property: Property): Question["kind"] | null {
  const offers = property.oneOf ?? property.anyOf ?? property.enum;
  switch (property.type ?? (offers === undefined ? undefined : "string")) {
    case "string":
      return offers === undefined || offers === null ? "text" : "choice";
    case "array":
      return "multi";
    case "boolean":
      return "boolean";
    case "number":
    case "integer":
      return "number";
    default:
      return null;
  }
}

/** A field's options; null when it should have some and any of them cannot be offered. */
function choicesOf(kind: Question["kind"], property: Property): Choice[] | null {
  if (kind === "boolean")
    return [
      { value: "true", label: msg("Yes"), description: "" },
      { value: "false", label: msg("No"), description: "" },
    ];
  if (kind === "text" || kind === "number") return [];
  // A list's options are its items': plain values in `enum`, titled ones in `anyOf`.
  const source = kind === "multi" ? (record(property.items) ?? {}) : property;
  const titled = source.oneOf ?? source.anyOf;
  const names = Array.isArray(source.enumNames) ? source.enumNames : [];
  const entries: Property[] = Array.isArray(titled)
    ? titled.map((entry) => record(entry) ?? {})
    : Array.isArray(source.enum)
      ? source.enum.map((value, ix) => ({ const: value, title: names[ix] }))
      : [];
  const choices: Choice[] = [];
  for (const entry of entries) {
    if (typeof entry.const !== "string") return null;
    const label = text(entry.title) || entry.const.trim() || JSON.stringify(entry.const);
    const description = text(entry.description);
    const preview = text(entry["x-agent-preview"]);
    choices.push({
      value: entry.const,
      label,
      description: description === label ? "" : description,
      ...(preview && { preview }),
    });
  }
  return choices.length > 0 ? choices : null;
}

/** `writeOnly` is how ade-core marks Codex's secret questions, and the field its log redacts. */
function isSecret(property: Property) {
  return property.writeOnly === true || property.format === "password";
}

function formatOf(property: Property): Question["format"] {
  const { format } = property;
  return format === "email" || format === "uri" || format === "date" || format === "date-time" ? format : null;
}

function record(value: unknown): Property | undefined {
  return typeof value === "object" && value !== null && !Array.isArray(value) ? (value as Property) : undefined;
}

function text(value: unknown) {
  return typeof value === "string" ? value.trim() : "";
}

function number(value: unknown) {
  return typeof value === "number" && Number.isFinite(value) ? value : null;
}

function count(value: unknown) {
  const whole = number(value);
  return whole !== null && Number.isInteger(whole) && whole >= 0 ? whole : null;
}

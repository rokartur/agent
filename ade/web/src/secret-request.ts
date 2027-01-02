import { msg } from "./internationalization";

/** The card Agent's `request_secret` tool asks for, read from the question it comes as. */
export type SecretField = { name: string; label: string; placeholder: string; secret: boolean; optional: boolean };
export type SecretRequest = {
  label: string;
  url: string;
  fields: SecretField[];
  /** One value, labelled by the card's title. */
  single: boolean;
  /** The value may be given as a 1Password reference. */
  references: boolean;
};

const text = (value: unknown) => (typeof value === "string" ? value : "");

/** The card of a question; null for any other question. */
export function secretRequest(schema: unknown): SecretRequest | null {
  const asked = (schema as { "x-ade-secret"?: Partial<Record<keyof SecretRequest, unknown>> } | null)?.["x-ade-secret"];
  if (!asked || !Array.isArray(asked.fields) || !asked.fields.length) return null;
  return {
    label: text(asked.label),
    url: /^https?:\/\//i.test(text(asked.url)) ? text(asked.url) : "",
    fields: (asked.fields as Partial<Record<keyof SecretField, unknown>>[]).map((field) => ({
      name: text(field.name),
      label: text(field.label),
      placeholder: text(field.placeholder),
      secret: field.secret !== false,
      optional: field.optional === true,
    })),
    single: asked.single === true,
    references: asked.references === true,
  };
}

/** How a card that is closed reads in the transcript. */
export function secretOutcome(answer: string | null) {
  if (answer?.startsWith("answered")) return msg("Saved securely");
  return answer === "declined" ? msg("Declined") : msg("Request ended");
}

/** A label that names an environment variable, which the field repeats before the value; empty for any other. */
export const variableName = (label: string) => (/^[A-Z_][A-Z0-9_]{0,47}$/.test(label) ? label : "");

type Fill = (value: string) => boolean;
const open = new Map<string, Fill>();

/** Registers the open card of `session` as a target for a pasted key. */
export function acceptPastedKey(session: string, fill: Fill) {
  open.set(session, fill);
  return () => {
    if (open.get(session) === fill) open.delete(session);
  };
}

/** Puts a pasted key into the first empty hidden field of the session's open card; false when there is none. */
export const fillSecretRequest = (session: string, value: string) => open.get(session)?.(value) ?? false;

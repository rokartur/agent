// What a mention in a prompt stands for, once the window knows the session's files, skills, sessions, models and
// machines: the chip it becomes, or nothing when it is only a word that starts with `@` or `$`.
import { mentionRanges, removeMention, type MentionKind } from "./composer-tokens";
import { translate } from "./internationalization";

export type ChipKind = "project" | "file" | "thread" | "pull-request" | "skill" | "model" | "environment" | "secret";

export type Chip = {
  kind: ChipKind;
  /** What the chip shows. */
  label: string;
  /** The path, session id, pull request number, skill, model or machine it names. */
  value: string;
  /** The whole of a shortened label, for a tooltip. */
  title?: string;
  /** A session the window cannot find: the chip opens nothing. */
  unavailable?: boolean;
};

/** What the window knows. A list left out is not checked: every `$name` is then a skill, every session has no title. */
export type KnownMentions = {
  projects?: ReadonlyMap<string, string>;
  files?: ReadonlySet<string>;
  /** The names of the session's skills, without `skill:`. */
  skills?: ReadonlySet<string>;
  /** Session id to title. */
  sessions?: ReadonlyMap<string, string>;
  /** Model id to label. */
  models?: ReadonlyMap<string, string>;
  /** Machine id to label. */
  environments?: ReadonlyMap<string, string>;
};

const baseName = (path: string) => {
  const trimmed = path.replace(/\/+$/u, "");
  return trimmed.slice(trimmed.lastIndexOf("/") + 1) || path;
};

/** A path has a folder or an extension; `@alice` is a name, not a file, unless the session lists such a file. */
const looksLikePath = (value: string) => /[/.]/u.test(value);

export function chipOf(
  mention: { kind: MentionKind; text: string; value: string },
  known: KnownMentions = {},
): Chip | null {
  const { value } = mention;
  switch (mention.kind) {
    case "thread": {
      const title = known.sessions?.get(value);
      if (title !== undefined) return { kind: "thread", label: title || translate("Untitled thread"), value };
      return { kind: "thread", label: translate("Thread"), value, unavailable: known.sessions ? true : undefined };
    }
    case "secret":
      return { kind: "secret", label: mention.text.slice(0, mention.text.indexOf(" ")), value };
    case "pull-request":
      return { kind: "pull-request", label: `#${value}`, value };
    case "skill":
      // `/skill:name` is the command itself; `$name` may as well be a shell variable.
      if (mention.text.startsWith("$") && known.skills && !known.skills.has(value)) return null;
      return { kind: "skill", label: value, value };
    case "file": {
      if (value.startsWith("attachment:")) {
        try {
          const label = decodeURIComponent(value.slice("attachment:".length));
          return label ? { kind: "file", value, label } : null;
        } catch {
          return null;
        }
      }
      const folder = known.projects?.get(value);
      if (folder !== undefined) return { kind: "project", label: folder || baseName(value), value, title: value };
      const model = known.models?.get(value);
      if (model !== undefined) return { kind: "model", label: model || value, value };
      const machine = known.environments?.get(value);
      if (machine !== undefined) return { kind: "environment", label: machine || value, value };
      if (!looksLikePath(value) && !known.files?.has(value)) return null;
      const label = baseName(value);
      return { kind: "file", label, value, title: label === value ? undefined : value };
    }
  }
}

/** The chips of a prompt's parts, each mention once, in the order they are written. */
export function chipsOf(
  parts: readonly ({ kind: "text"; text: string } | { kind: MentionKind; text: string; value: string })[],
  known: KnownMentions = {},
): Chip[] {
  const chips: Chip[] = [];
  for (const part of parts) {
    if (part.kind === "text") continue;
    const chip = chipOf(part, known);
    if (chip && !chips.some((seen) => seen.kind === chip.kind && seen.value === chip.value)) chips.push(chip);
  }
  return chips;
}

/** The prompt without every mention that stands for `chip`, each with one of the spaces that set it apart. */
export function withoutChip(text: string, chip: Pick<Chip, "kind" | "value">, known: KnownMentions = {}) {
  let next = text;
  // From the end, so the places of the mentions before stay true.
  for (const range of mentionRanges(text, known.projects).reverse()) {
    const found = chipOf({ kind: range.kind, text: text.slice(range.start, range.end), value: range.value }, known);
    if (found?.kind === chip.kind && found.value === chip.value) next = removeMention(next, range);
  }
  return next;
}

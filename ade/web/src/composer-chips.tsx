// Mentions drawn as chips: the row over the message field, the collapsed composer's preview, and a sent prompt in the
// thread, after T3 Code's `ContextChip.tsx` and `CollapsedComposerPromptPreview.tsx` at 3f4e5a2.
import { useMemo } from "react";
import type { IconName } from "../icons";
import { chipOf, chipsOf, type Chip, type ChipKind, type KnownMentions } from "./composer-mentions";
import { promptParts } from "./composer-tokens";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";

const ICONS: Record<ChipKind, IconName> = {
  project: "folder",
  file: "file",
  thread: "inbox",
  "pull-request": "git-pull-request",
  skill: "book-open",
  model: "bot",
  environment: "hard-drive",
};

const NAMES: Record<ChipKind, string> = {
  project: "project",
  file: "file",
  thread: "session",
  "pull-request": "pull request",
  skill: "skill",
  model: "model",
  environment: "machine",
};

/** A draft longer than this shows no chips, as it shows no styles. */
const CHIPS_LIMIT = 20_000;

type ChipProps = {
  chip: Chip;
  /** Opens what the chip names. Without it, and for a session the window cannot find, the chip is not a button. */
  onOpen?: (chip: Chip) => void;
  /** Takes the mention out of the draft. */
  onRemove?: (chip: Chip) => void;
};

export function MentionChip({ chip, onOpen, onRemove }: ChipProps) {
  const t = useTranslation();
  const face = (
    <>
      <Icon name={ICONS[chip.kind]} className="size-3.5 shrink-0" />
      <span className="min-w-0 truncate">{chip.label}</span>
    </>
  );
  const title = chip.unavailable ? t("This session is not in this window") : chip.title;
  return (
    <span
      data-chip={chip.kind}
      data-unavailable={chip.unavailable ? "" : undefined}
      title={title}
      className="composer-chip inline-flex h-6 max-w-56 min-w-0 items-center gap-1 rounded-full border border-border px-2 align-middle text-xs text-secondary"
    >
      {onOpen && !chip.unavailable ? (
        <button
          type="button"
          aria-label={`Open ${NAMES[chip.kind]} ${chip.label}`}
          className="inline-flex min-w-0 items-center gap-1 hover:text-foreground"
          onClick={() => onOpen(chip)}
        >
          {face}
        </button>
      ) : (
        face
      )}
      {onRemove && (
        <button
          type="button"
          aria-label={`Remove ${NAMES[chip.kind]} ${chip.label}`}
          className="-me-1 inline-flex size-4 shrink-0 items-center justify-center rounded-full hover:bg-surface-muted hover:text-foreground"
          onClick={() => onRemove(chip)}
        >
          <Icon name="close" className="size-3" />
        </button>
      )}
    </span>
  );
}

/** The chips of the draft, over the field: each mention once, in the order it is written. */
export function ChipsRow({
  text,
  known,
  onOpen,
  onRemove,
}: {
  text: string;
  known: KnownMentions;
  onOpen?: (chip: Chip) => void;
  onRemove?: (chip: Chip) => void;
}) {
  const t = useTranslation();
  const chips = useMemo(
    () => (text.length > CHIPS_LIMIT ? [] : chipsOf(promptParts(text, known.projects), known)),
    [text, known],
  );
  if (chips.length === 0) return null;
  return (
    <ul
      data-slot="composer-chips"
      aria-label={t("Mentions")}
      className="order-first flex min-w-0 basis-full flex-wrap gap-1 px-1 pb-1"
    >
      {chips.map((chip) => (
        <li key={`${chip.kind}:${chip.value}`} className="flex min-w-0">
          <MentionChip
            chip={chip}
            onOpen={
              (chip.kind === "file" && !chip.value.startsWith("attachment:")) ||
              ["thread", "project", "model", "environment"].includes(chip.kind)
                ? onOpen
                : undefined
            }
            onRemove={onRemove}
          />
        </li>
      ))}
    </ul>
  );
}

/**
 * A prompt as its text with the mentions drawn as chips, for a sent message and for the collapsed composer. Code is
 * never a chip, and a session the window does not list is drawn as unavailable.
 */
export function PromptText({
  text,
  sessions,
  known,
  onOpen,
}: {
  text: string;
  /** Session id to title, for the chips of `@thread:<id>` and session links. */
  sessions?: ReadonlyMap<string, string>;
  /** The rest of what the window knows; `sessions` is added to it. */
  known?: KnownMentions;
  onOpen?: (chip: Chip) => void;
}) {
  const all = useMemo(() => (sessions ? { ...known, sessions } : (known ?? {})), [known, sessions]);
  const parts = useMemo(() => promptParts(text, known?.projects), [text, known?.projects]);
  return (
    <>
      {parts.map((part, index) => {
        if (part.kind === "text") return part.text;
        const chip = chipOf(part, all);
        // The parts of one text never reorder: the index is each one's place.
        return chip ? <MentionChip key={index} chip={chip} onOpen={onOpen} /> : part.text;
      })}
    </>
  );
}

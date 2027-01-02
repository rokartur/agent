// The composer's side of prompt links, after T3 Code's `apps/web/src/components/promptLinks/linkedPrompt.ts` at
// 3f4e5a2. A prompt from a link goes into the draft of its session and nowhere else: it is never sent, and a draft
// that already holds something is replaced only after the person says so.
//
// Mounted inside the composer's `<PromptInput>`, beside `<DraftBridge>`. It also tells the rest of the window what
// the composer holds, so "Copy prompt link" can read the draft.
import { usePromptInput } from "@rokartur/ui/prompt-input";
import { useEffect, useEffectEvent, useLayoutEffect, useRef, useState, useSyncExternalStore } from "react";
import { notify } from "./add-project-toasts";
import { modelChoiceFor, modelNote, pendingPrompts, type PendingPrompt } from "./desktop-links";
import type { LinkedPrompt } from "./desktop-prompt-link";
import { msg, translate } from "./internationalization";
import { setOption, type ConfigOption } from "./ipc";

/** What a composer holds, for the commands that copy it. */
export type ComposerDraft = {
  text: string;
  /** The session's agent, as the agent picker names it; null when it is none of the listed ones. */
  provider: string | null;
  /** The model picker's current value; null when the agent has no model picker. */
  model: string | null;
};

const composers = new Map<string, () => ComposerDraft>();

/** The draft of session `id`'s composer; null while that composer is not on screen. */
export function composerDraft(id: string): ComposerDraft | null {
  return composers.get(id)?.() ?? null;
}

/** Stands in for a mounted composer; returns the function that takes it away. For tests and for `LinkedPromptInbox`. */
export function registerComposer(id: string, read: () => ComposerDraft): () => void {
  composers.set(id, read);
  return () => {
    if (composers.get(id) === read) composers.delete(id);
  };
}

/**
 * Whether a linked prompt goes straight into the draft: only over an empty draft, or over one that already is that
 * prompt, and only when nothing else is attached to it.
 */
export function placesAtOnce(draft: { text: string; attachments: number }, prompt: string): boolean {
  return (draft.text.trim().length === 0 || draft.text === prompt) && draft.attachments === 0;
}

/** T3 Code's warning for a prompt that carried characters nobody can see. */
export function hiddenCharactersNotice(prompt: LinkedPrompt) {
  const count = prompt.hiddenCharacters;
  return {
    type: "warning" as const,
    title: translate("This prompt had hidden characters, it may be malicious"),
    description:
      count === 1
        ? translate("Agent removed 1 hidden character. Read the prompt before you send it.")
        : translate("Agent removed {count} hidden characters. Read the prompt before you send it.", { count }),
    duration: Infinity,
  };
}

export const placedNotice = (notes: readonly string[]) => ({
  type: "info" as const,
  title: translate("Prompt added from a link"),
  description: [translate("Read it before you send."), ...notes].join(" "),
});

export const REPLACE_TITLE = msg("Linked prompt ready");
export const REPLACE_QUESTION = msg("This thread already has a draft. Replace it with the linked prompt?");
export const REPLACE_ACTION = msg("Replace draft");

type Props = {
  /** The session this composer writes to. */
  id: string;
  /** The session's agent command, and the agents the picker offers. */
  agent: readonly string[];
  agents: readonly { name: string; command: readonly string[] }[];
  /** The agent's pickers; the one of category `model` is the only one a link may change. */
  config: readonly ConfigOption[];
  /** How many attachments the stored draft has: they load after the composer mounts, and count from the start. */
  stored: number;
};

export function LinkedPromptInbox({ id, agent, agents, config, stored }: Props) {
  const input = usePromptInput();
  const provider = agents.find((choice) => choice.command.join(" ") === agent.join(" "))?.name ?? null;
  const model = config.find((option) => option.category === "model")?.current ?? null;
  const held = useRef<ComposerDraft>({ text: input.text, provider, model });
  useLayoutEffect(() => {
    held.current = { text: input.text, provider, model };
  });
  useEffect(() => registerComposer(id, () => held.current), [id]);

  // The stored attachments arrive a moment after the mount; until one has, the draft still counts them.
  const [restored, setRestored] = useState(false);
  if (!restored && input.files.length > 0) setRestored(true);
  const attachments = input.files.length + input.mentions.length + (restored ? 0 : stored);

  const [modelAsked, setModelAsked] = useState<{ model: string; provider: string } | null>(null);

  const place = useEffectEvent((waiting: PendingPrompt) => {
    const { prompt } = waiting;
    if (prompt.hiddenCharacters > 0) notify(hiddenCharactersNotice(prompt));
    const put = () => {
      input.setText(prompt.text);
      notify(placedNotice(waiting.notes));
      if (waiting.model !== null && waiting.provider !== null) {
        setModelAsked({ model: waiting.model, provider: waiting.provider });
      }
    };
    if (placesAtOnce({ text: input.text, attachments }, prompt.text)) return put();
    notify({
      type: "info",
      title: translate(REPLACE_TITLE),
      description: translate(REPLACE_QUESTION),
      duration: Infinity,
      action: {
        label: REPLACE_ACTION,
        onClick: () => {
          for (const file of input.files) input.removeFile(file.id);
          for (const mention of input.mentions) input.removeMention(mention.id);
          put();
        },
      },
    });
  });

  const waiting = useSyncExternalStore(pendingPrompts.subscribe, () => pendingPrompts.peek(id));
  useEffect(() => {
    if (waiting === undefined) return;
    const taken = pendingPrompts.take(id);
    if (taken) place(taken);
  }, [waiting, id]);

  // The model a link asked for is picked once the agent has said which models it offers. Only the model picker is
  // touched: a link never changes the permission mode.
  const pickModel = useEffectEvent((asked: { model: string; provider: string }) => {
    const picker = config.find((option) => option.category === "model");
    const choice = picker ? modelChoiceFor(asked.model, picker.choices) : null;
    if (!picker || !choice) {
      notify({
        type: "info",
        title: translate("The link's model is not used"),
        description: modelNote(asked.model, asked.provider),
      });
      return;
    }
    if (choice.value === picker.current) return;
    setOption(id, picker, choice.value).catch((error: unknown) =>
      notify({
        type: "error",
        title: translate("Could not pick the link's model"),
        description: `${String(error)} ${translate("The thread keeps the model it had.")}`,
      }),
    );
  });
  const offered = config.length > 0;
  useEffect(() => {
    if (modelAsked === null || !offered) return;
    setModelAsked(null);
    pickModel(modelAsked);
  }, [modelAsked, offered]);

  return null;
}

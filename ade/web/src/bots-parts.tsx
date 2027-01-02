// The parts the bots' pages share.
import { Button } from "@rokartur/ui/button";
import { Markdown, MarkdownLink } from "@rokartur/ui/markdown";
import { SelectControl, SelectPopup, SelectRoot, SelectTrigger } from "@rokartur/ui/select";
import { useQueryClient } from "@tanstack/react-query";
import { AnimatePresence, motion } from "motion/react";
import { useCallback, useState, type ComponentProps, type ReactNode } from "react";
import { errorText } from "./automations-model";
import { followSessionLink } from "./bots-events";
import { Figure } from "./bots-figure";
import { BOTS_KEY, changeBots, type Bot, type BotChange, type BotsView } from "./bots-ipc";
import type { BotPlace } from "./bots-model";
import { useTranslation } from "./internationalization";
import { rise } from "./motion";

/** What every page gets: the view, where to go, and changes with their error shown on the page. */
export type PageProps = {
  view: BotsView;
  now: number;
  go: (place: BotPlace) => void;
  close: () => void;
  openSession: (id: string, intent?: "new") => void;
  acts: Acts;
};

export type Acts = {
  /** The key of the change that runs. */
  busy: string;
  error: string;
  note: string;
  dismiss: () => void;
  /** Makes a change; resolves to the id of what it made, or null when it failed. One change runs at a time. */
  change: (change: BotChange, note?: string, key?: string) => Promise<string | null>;
  /** Runs any other command and reads the view again. */
  run: <T>(work: () => Promise<T>, note?: string, key?: string) => Promise<T | null>;
};

export function useActs(): Acts {
  const client = useQueryClient();
  const [busy, setBusy] = useState("");
  const [error, setError] = useState("");
  const [note, setNote] = useState("");
  const run = useCallback(async <T,>(work: () => Promise<T>, said = "", key = "run"): Promise<T | null> => {
    setBusy(key);
    setError("");
    setNote("");
    try {
      const made = await work();
      setNote(said);
      return made;
    } catch (failure) {
      setError(errorText(failure));
      return null;
    } finally {
      setBusy("");
    }
  }, []);
  return {
    busy,
    error,
    note,
    dismiss: () => {
      setError("");
      setNote("");
    },
    run: async (work, said, key) => {
      const made = await run(work, said, key);
      void client.invalidateQueries({ queryKey: BOTS_KEY });
      return made;
    },
    change: (change, said, key) => run(() => changeBots(client, change), said, key ?? change.type),
  };
}

export function Choice({
  label,
  value,
  options,
  onChange,
  hideLabel,
  disabled,
}: {
  label: string;
  value: string;
  options: [value: string, label: string][];
  onChange: (value: string) => void;
  hideLabel?: boolean;
  disabled?: boolean;
}) {
  // A value the list no longer has, such as a deleted project, still shows.
  const listed = options.some(([one]) => one === value) ? options : [...options, [value, value] as [string, string]];
  return (
    <div className="bots-field">
      {!hideLabel && <span aria-hidden>{label}</span>}
      <SelectRoot
        label={label}
        // The kit's select has no empty value.
        options={listed.map(([one, text]) => ({ value: one || "-", label: text }))}
        value={value || "-"}
        onValueChange={(next) => onChange(next === "-" ? "" : next)}
      >
        <SelectControl disabled={disabled}>
          <SelectTrigger aria-label={label} />
          <SelectPopup />
        </SelectControl>
      </SelectRoot>
    </div>
  );
}

export function PageHead({ title, note, children }: { title: ReactNode; note?: ReactNode; children?: ReactNode }) {
  return (
    <header className="bots-head">
      <div className="min-w-0 flex-1">
        <h1>{title}</h1>
        {note && <p>{note}</p>}
      </div>
      {children}
    </header>
  );
}

export function Notices({ acts }: { acts: Acts }) {
  const t = useTranslation();
  const said = acts.error || acts.note;
  return (
    <AnimatePresence initial={false}>
      {said && (
        <motion.p
          {...rise}
          role={acts.error ? "alert" : "status"}
          className="bots-notice"
          data-tone={acts.error ? "danger" : undefined}
        >
          <span className="flex-1">{said}</span>
          <Button variant="ghost" size="sm" onClick={acts.dismiss}>
            {t("Dismiss")}
          </Button>
        </motion.p>
      )}
    </AnimatePresence>
  );
}

export function Empty({ title, children }: { title: string; children?: ReactNode }) {
  return (
    <div className="bots-empty" role="status">
      <p>{title}</p>
      {children}
    </div>
  );
}

const LINKS = {
  a: (props: ComponentProps<"a">) => (
    <MarkdownLink {...props} onClick={(event) => followSessionLink(props.href, event)} />
  ),
};

/** What a bot wrote, or was told. */
export function Text({ text }: { text: string }) {
  if (!text.trim()) return null;
  return (
    <div className="bots-text">
      <Markdown components={LINKS}>{text}</Markdown>
    </div>
  );
}

/** A bot's figure and name in a line of text. */
export function BotName({ bot, onOpen }: { bot: Bot | undefined; onOpen?: () => void }) {
  const t = useTranslation();
  if (!bot) return <span className="bots-quiet">{t("A removed bot")}</span>;
  const inner = (
    <>
      <Figure avatar={bot.avatar} size={14} />
      <span className="truncate">{bot.name}</span>
    </>
  );
  return onOpen ? (
    <button type="button" className="bots-name" onClick={onOpen}>
      {inner}
    </button>
  ) : (
    <span className="bots-name">{inner}</span>
  );
}

export const botOptions = (view: BotsView, first: [string, string]): [string, string][] => [
  first,
  ...view.bots.filter((bot) => bot.state !== "archived").map((bot) => [bot.id, bot.name] as [string, string]),
];

import { Button } from "@rokartur/ui/button";
import { Popover, PopoverContent, PopoverTrigger } from "@rokartur/ui/popover";
import { useQueryClient } from "@tanstack/react-query";
import { useLayoutEffect, useRef, useState } from "react";
import { flushSync } from "react-dom";
import { flushDrafts, type Draft } from "./drafts";
import { matchesFreshPrompt } from "./fresh-session";
import { Icon, ToolbarGlyph } from "./icon";
import { useTranslation } from "./internationalization";
import {
  openCliSession,
  saveDraft,
  sendPrompt,
  sessionAction,
  sessionRecords,
  warmSession,
  type SessionReply,
} from "./ipc";
import { connected, onRecords } from "./live";

type FreshStart = {
  command?: string;
  destination?: { host: string | null; session: string };
};

function NoticeText({ title = false }: { title?: boolean }) {
  const t = useTranslation();
  const freshTitle = t("Your next message starts a fresh session");
  const freshDescription = t("The agent won't see earlier messages in this thread.");
  const text = useRef<HTMLSpanElement>(null);
  const trigger = useRef<HTMLButtonElement>(null);
  const [details, setDetails] = useState(false);
  const content = title ? freshTitle : freshDescription;
  const label = title
    ? t("Show full title: {title}", { title: freshTitle })
    : t("Show details: {title}", { title: freshTitle });
  useLayoutEffect(() => {
    const node = text.current!;
    const range = document.createRange();
    const measure = () => {
      // Measure the line as it would appear without its disclosure control.
      // Otherwise the button itself keeps the text truncated after a resize.
      const gap = trigger.current ? parseFloat(getComputedStyle(node.parentElement!).columnGap) || 0 : 0;
      const room = node.getBoundingClientRect().width + (trigger.current?.offsetWidth ?? 0) + gap;
      range.selectNodeContents(node);
      setDetails(getComputedStyle(node).position === "absolute" || range.getBoundingClientRect().width > room + 0.01);
    };
    measure();
    const resize = new ResizeObserver(measure);
    resize.observe(node);
    resize.observe(node.parentElement!);
    return () => resize.disconnect();
  }, []);
  return (
    <>
      <span
        ref={text}
        className={
          title
            ? "min-w-0 truncate font-medium leading-6"
            : "min-w-0 grow basis-0 truncate text-secondary @max-[400px]:sr-only"
        }
      >
        {content}
      </span>
      {details && (
        <Popover openOnHover>
          <PopoverTrigger
            ref={trigger}
            type="button"
            aria-label={label}
            className="flex size-6 shrink-0 items-center justify-center self-center rounded-md text-secondary hover:bg-hover hover:text-foreground"
          >
            <Icon name="info" className="size-3.5" />
          </PopoverTrigger>
          <PopoverContent
            side="top"
            align="end"
            aria-label={t("Notice details")}
            className="max-w-[min(30rem,calc(100vw-2rem))] text-xs"
          >
            {content}
          </PopoverContent>
        </Popover>
      )}
    </>
  );
}

function confirmation(reply: SessionReply) {
  if (
    !("defer_clear" in reply && reply.defer_clear) ||
    reply.started ||
    reply.session ||
    reply.draft !== null ||
    reply.panel ||
    reply.document
  )
    return;
  return reply.choices.find(
    (choice) => choice.label === "Start a fresh conversation" && /^\/clear confirm \d+$/.test(choice.command),
  )?.command;
}

// send_prompt normally returns when the entire turn ends. Open the destination as soon
// as its first user event arrives so the user can answer questions and approvals there.
async function submitFirstMessage(id: string, draft: Draft) {
  const { promise, resolve } = Promise.withResolvers<void>();
  const stop = onRecords(id, (records) => {
    if (records.some(({ event }) => matchesFreshPrompt(draft, event))) resolve();
  });
  try {
    await Promise.race([promise, sendPrompt(id, draft.text, draft.paths)]);
  } finally {
    stop();
  }
}

/** One connection owns the single-use command. Only the decision to start fresh
 * survives leaving this composer. A new connection must ask for confirmation again. */
export function useFreshStart(
  id: string,
  initial: boolean,
  onSession: ((id: string, fresh?: boolean) => void) | undefined,
  focus: () => void,
  report: (error: unknown) => void,
) {
  const t = useTranslation();
  const client = useQueryClient();
  const [armed, setArmed] = useState(initial);
  const [held, setHeld] = useState<Draft>();
  const phase = useRef<FreshStart | null>(initial ? {} : null);
  const waiting = useRef(false);
  const confirming = useRef(false);
  const revision = useRef(0);
  useLayoutEffect(
    () => () => {
      revision.current++;
    },
    [id],
  );

  const change = (next: FreshStart | null) => {
    phase.current = next;
    setArmed(!!next);
    const current = ++revision.current;
    requestAnimationFrame(() => {
      if (revision.current === current) focus();
    });
  };
  const arm = (command: string, reply: SessionReply) => {
    if (command.trim() !== "/clear" || !onSession || waiting.current) return false;
    const confirm = confirmation(reply);
    if (!confirm) return false;
    change({ command: confirm });
    return true;
  };
  // A queued /clear leaves the queue before its reply reaches the composer. During
  // that gap, never route a second prompt to the original session as a follow-up.
  const track = async (command: string, run: (command: string) => Promise<void>) => {
    if (command.trim() !== "/clear") return run(command);
    if (confirming.current) throw new Error(t("Wait for the current /clear request to finish."));
    confirming.current = true;
    try {
      await run(command);
    } finally {
      confirming.current = false;
    }
  };
  const pending = () => confirming.current || waiting.current || armed !== !!phase.current;
  const send = async (text: string, paths: string[]) => {
    const start = phase.current;
    if (!start || waiting.current || !onSession) throw new Error(t("Reopen the original conversation before sending."));
    waiting.current = true;
    const current = ++revision.current;
    const active = () => revision.current === current;
    const check = () => {
      if (!active()) throw new Error(t("The conversation changed. Reopen the original draft to continue."));
    };
    const draft = { text, paths, fresh: true };
    const renew = async (): Promise<never> => {
      const request = await sessionAction(id, "command", "/clear");
      check();
      start.command = confirmation(request);
      if (!start.command) throw new Error(t("Cannot verify a fresh session. Reconnect and try /clear again."));
      throw new Error(t("Send again to confirm a fresh session. Your message has not been sent."));
    };
    let next: string;
    try {
      flushSync(() => setHeld(draft));
      await flushDrafts();
      check();
      if (!start.destination) {
        if (!start.command) return await renew();
        const command = start.command;
        // A lost response is ambiguous. Never replay a confirmation automatically.
        start.command = undefined;
        let reply: SessionReply;
        try {
          reply = await sessionAction(id, "command", command);
        } catch (error) {
          check();
          if (String(error).includes("confirmation expired")) return await renew();
          throw error;
        }
        check();
        if (!reply.session) throw new Error(t("The new session was not confirmed. Your draft is unchanged."));
        start.destination = { host: reply.host, session: reply.session };
      }
      const { host, session } = start.destination;
      next = await openCliSession(host === "local" ? null : host, session, id);
      check();
      if (next === id) throw new Error(t("The session did not change. Your message has not been sent."));
      await connected();
      check();
      await warmSession(next);
      check();
      const target = await sessionRecords(next);
      check();
      if (
        target.previous_session !== id ||
        !target.served ||
        target.command.includes("--no-session") ||
        target.working ||
        target.records.some(({ event }) => event.type === "user")
      )
        throw new Error(t("Could not verify an empty new session. Your draft is unchanged."));
      await submitFirstMessage(next, draft);
    } catch (error) {
      // PromptInput restores rejected messages after the rejection reaches it. Until
      // then a concurrent quit must still flush the submitted draft, never an empty one.
      requestAnimationFrame(() => {
        if (!active()) return;
        waiting.current = false;
        setHeld(undefined);
        requestAnimationFrame(() => {
          if (active()) focus();
        });
      });
      throw error;
    }

    // The host accepted the message. An unrelated refresh failure must never restore
    // it in the old composer or send it again. Respect a concurrent edit in another window.
    if (active()) {
      phase.current = null;
      waiting.current = false;
      flushSync(() => {
        setArmed(false);
        setHeld(undefined);
      });
      await flushDrafts().catch(report);
    } else {
      await saveDraft(id, "", [], text, paths, { previous: true, value: false }).catch(report);
    }
    await Promise.all(
      ["sidebar", "sessions", "activity", "cli-sessions"].map((key) => client.invalidateQueries({ queryKey: [key] })),
    ).catch(report);
    if (active()) onSession(next, true);
  };

  const banner = !armed ? null : (
    <div
      className="@container mx-[22px] -mb-[25px] flex shrink-0 items-center gap-1 rounded-t-surface border border-b-0 border-[var(--composer-outline)] bg-surface-raised px-[3px] pt-1 pb-[22px] text-xs/4"
      data-composer-banner-stack
    >
      <span className="flex size-6 shrink-0 items-center justify-center">
        <Icon name="eraser" className="size-3 text-secondary" />
      </span>
      <div role="status" className="flex min-w-0 flex-1 items-baseline gap-1 whitespace-nowrap">
        <NoticeText title />
        <NoticeText />
      </div>
      <div className="flex w-12 shrink-0 justify-end">
        <Button
          variant="ghost"
          size="icon-xs"
          type="button"
          aria-label={t("Keep the current session")}
          title={t("Keep the current session")}
          className="size-6 min-h-0! shrink-0 rounded-panel p-0 text-secondary"
          disabled={!!held}
          onClick={() => change(null)}
        >
          <ToolbarGlyph name="x" className="size-3.5" />
        </Button>
      </div>
    </div>
  );
  return { arm, armed, pending, track, send, banner, held };
}

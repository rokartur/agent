// The messages an outside app, or this computer's own command line, left for a session to take when its turn ends
// (`ade/host/src/client_access/queue.rs`). The app sends them whether or not this window is open; here the person
// sees whose they are, sends one on, or takes it out. The composer's own queue is another one and goes first.
import { Button } from "@rokartur/ui/prompt-input";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useEffect, useRef, useState } from "react";
import type { QueuedMessage } from "./client-access-bindings";
import { QueuedBubble, QueuedItem, QueueTool } from "./composer-queue-list";
import { errorText } from "./desktop-ipc";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";

/** The app's event when the messages of a session, its payload, changed. */
export const QUEUED_EVENT = "queued-messages";

export function HostQueueList({
  messages,
  error,
  onSend,
  onCancel,
}: {
  messages: QueuedMessage[];
  /** Why the last action did nothing; empty when it did. */
  error: string;
  onSend: (id: string) => void;
  onCancel: (id: string) => void;
}) {
  const t = useTranslation();
  const canceled = useRef<string>(null);
  if (messages.length === 0) return null;
  const waiting = t("{count} waiting from outside", { count: messages.length });
  return (
    <section aria-label={waiting} data-host-queue="" className="relative flex min-w-0 flex-col gap-2 pb-4">
      <span className="sr-only" aria-live="polite">
        {waiting}
      </span>
      {messages.some((message) => message.held) && <p className="pe-1 text-end text-xs text-muted">{t("Paused")}</p>}
      <ol aria-label={t("Messages waiting from outside")} className="flex min-w-0 flex-col items-end gap-3">
        {messages.map((message) => (
          <QueuedItem
            key={message.id}
            sent={() => canceled.current !== message.id}
            data-failed={message.error ? "" : undefined}
            className="flex w-full flex-col items-end gap-1"
          >
            <QueuedBubble
              error={message.error ?? undefined}
              controls={
                <>
                  <span className="px-1 wrap-anywhere">{t("From {name}", { name: message.from })}</span>
                  <Button
                    size="xs"
                    variant="ghost"
                    aria-label={t("Send the message from {name} now", { name: message.from })}
                    title={t("Into the turn that runs, or as the next one")}
                    onClick={() => onSend(message.id)}
                  >
                    <Icon name="arrow-up" className="size-3.5" />
                    {t("Send now")}
                  </Button>
                  <QueueTool
                    label={t("Remove the message from {name}", { name: message.from })}
                    title={t("Remove from queue")}
                    icon="close"
                    onClick={() => {
                      canceled.current = message.id;
                      onCancel(message.id);
                    }}
                  />
                </>
              }
            >
              <p dir="auto" className="whitespace-pre-wrap wrap-anywhere">
                {message.text}
              </p>
            </QueuedBubble>
          </QueuedItem>
        ))}
      </ol>
      {error && (
        <p role="alert" className="pe-1 text-end text-xs wrap-anywhere text-danger">
          {error}
        </p>
      )}
    </section>
  );
}

export function HostQueue({ session }: { session: string }) {
  const client = useQueryClient();
  const [error, setError] = useState("");
  const queue = useQuery({
    queryKey: [QUEUED_EVENT, session],
    queryFn: () => invoke<QueuedMessage[]>("queued_messages", { session }),
  });
  useEffect(() => {
    const stop = listen<string>(QUEUED_EVENT, ({ payload }) => {
      if (payload === session) void client.invalidateQueries({ queryKey: [QUEUED_EVENT, session] });
    });
    return () => void stop.then((unlisten) => unlisten());
  }, [client, session]);
  const act = (command: string) => (id: string) =>
    void invoke(command, { session, id })
      .then(() => setError(""))
      .catch((reason: unknown) => setError(errorText(reason)));
  return (
    <HostQueueList
      messages={queue.data ?? []}
      error={error}
      onSend={act("queued_message_send")}
      onCancel={act("queued_message_cancel")}
    />
  );
}

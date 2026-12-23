// The messages an outside app, or this computer's own command line, left for a session to take when its turn ends
// (`ade/tauri/src/client_access/queue.rs`). The app sends them whether or not this window is open; here the person
// sees whose they are, sends one on, or takes it out. The composer's own queue is another one and goes first.
import { Button } from "@rokartur/ui/prompt-input";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useEffect, useState } from "react";
import type { QueuedMessage } from "./client-access-bindings";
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
  if (messages.length === 0) return null;
  const waiting = t("{count} waiting from outside", { count: messages.length });
  return (
    <section aria-label={waiting} data-host-queue="" className="composer-queue flex min-w-0 flex-col gap-1 px-1 pt-1">
      <div className="flex min-h-6 items-center gap-2 px-2 text-xs text-muted">
        <span aria-live="polite">{waiting}</span>
        {messages.some((message) => message.held) && (
          <span className="rounded-full border border-border px-1.5 text-secondary">{t("Paused")}</span>
        )}
      </div>
      <ol aria-label={t("Messages waiting from outside")} className="flex min-w-0 flex-col gap-1">
        {messages.map((message) => (
          <li
            key={message.id}
            data-failed={message.error ? "" : undefined}
            className="composer-queued flex min-w-0 items-start gap-2 rounded-panel py-1 ps-3 pe-1 text-sm"
          >
            <div className="min-w-0 flex-1 py-0.5">
              <p dir="auto" className="line-clamp-3 break-words whitespace-pre-wrap">
                {message.text}
              </p>
              <p className="text-xs text-muted">{t("From {name}", { name: message.from })}</p>
              {message.error && (
                <p role="alert" className="text-xs break-words text-danger">
                  {message.error}
                </p>
              )}
            </div>
            <div className="flex shrink-0 items-center gap-0.5">
              <Button
                size="xs"
                variant="ghost"
                aria-label={t("Send the message from {name} now", { name: message.from })}
                title={t("Into the turn that runs, or as the next one")}
                onClick={() => onSend(message.id)}
              >
                {t("Send now")}
              </Button>
              <Button
                size="icon-xs"
                variant="ghost"
                aria-label={t("Remove the message from {name}", { name: message.from })}
                title={t("Remove from queue")}
                onClick={() => onCancel(message.id)}
              >
                <Icon name="close" className="size-3.5" />
              </Button>
            </div>
          </li>
        ))}
      </ol>
      {error && (
        <p role="alert" className="px-2 text-xs break-words text-danger">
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

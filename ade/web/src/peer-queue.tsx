// The messages other threads left for this one to take when its turn ends (`ade/host/src/ipc/peers.rs`).
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useEffect } from "react";
import { QueuedBubble, QueuedItem } from "./composer-queue-list";
import { useTranslation } from "./internationalization";
import { peerMessage } from "./peer-message";
import { useThreadName } from "./thread-name";

/** The app's event when the waiting messages of a session, its payload, changed. */
const PEER_EVENT = "peer-messages";

type Open = (id: string) => void;

export function PeerQueueList({ messages, onOpen }: { messages: string[]; onOpen?: Open }) {
  const t = useTranslation();
  if (messages.length === 0) return null;
  const waiting = t("{count} waiting from other threads", { count: messages.length });
  const nth = new Map<string, number>();
  return (
    <section aria-label={waiting} data-peer-queue="" className="relative flex min-w-0 flex-col gap-2 pb-4">
      <span className="sr-only" aria-live="polite">
        {waiting}
      </span>
      <ol aria-label={waiting} className="flex min-w-0 flex-col items-end gap-3">
        {messages.map((message) => {
          const same = nth.get(message) ?? 0;
          nth.set(message, same + 1);
          return <Waiting key={`${same}:${message}`} message={message} onOpen={onOpen} />;
        })}
      </ol>
    </section>
  );
}

function Waiting({ message, onOpen }: { message: string; onOpen?: Open }) {
  const t = useTranslation();
  const { sender = "", session, text } = peerMessage(message) ?? { text: message };
  const { label, opens } = useThreadName(session, t(sender));
  const [before, after] = t("From {name}", { name: "\0" }).split("\0");
  return (
    <QueuedItem sent={() => true} className="flex w-full flex-col items-end gap-1">
      <QueuedBubble
        controls={
          <span className="flex min-w-0 px-1 whitespace-pre">
            {before}
            {session && opens && onOpen ? (
              <button
                type="button"
                className="max-w-60 truncate rounded-sm hover:text-foreground hover:underline"
                onClick={() => onOpen(session)}
              >
                {label}
              </button>
            ) : (
              <span className="max-w-60 truncate">{label}</span>
            )}
            {after}
          </span>
        }
      >
        <p dir="auto" className="line-clamp-6 whitespace-pre-wrap wrap-anywhere">
          {text}
        </p>
      </QueuedBubble>
    </QueuedItem>
  );
}

export function PeerQueue({ session, onOpen }: { session: string; onOpen?: Open }) {
  const client = useQueryClient();
  const queue = useQuery({
    queryKey: [PEER_EVENT, session],
    queryFn: () => invoke<string[]>("peer_messages", { session }),
  });
  useEffect(() => {
    const stop = listen<string>(PEER_EVENT, ({ payload }) => {
      if (payload === session) void client.invalidateQueries({ queryKey: [PEER_EVENT, session] });
    });
    return () => void stop.then((unlisten) => unlisten());
  }, [client, session]);
  return <PeerQueueList messages={queue.data ?? []} onOpen={onOpen} />;
}

import { listen } from "@tauri-apps/api/event";
import { Button } from "@rokartur/ui/button";
import { lazy, Suspense, useEffect, useRef, useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { queueOf, subscribeQueues } from "./composer-queue-store";
import { flushDrafts } from "./drafts";
import { useTranslation } from "./internationalization";
import { sessionHandoff, type SessionInfo } from "./ipc";
import { onRecords } from "./live";

const Review = lazy(async () => ({ default: (await import("./handoff-window")).HandoffWindow }));
type Signal = { session: string; state: "offer" | "ready" | "cancel" };
type Props = { session: SessionInfo; onOpen?: (id: string) => void; onError: (message: string) => void };

/** A suggestion is transient. Only this window holds the confirmation command,
 * only after the owner has reviewed the scope and pressed Move thread. */
export function MoveProposal({ session, onOpen, onError }: Props) {
  const t = useTranslation();
  const id = session.id;
  const client = useQueryClient();
  const [step, show] = useState<"offer" | "review" | "waiting" | "moving" | null>(null);
  const state = useRef<{ ready: boolean; accepted?: string } | null>(null);
  const report = useRef(onError);
  useEffect(() => {
    report.current = onError;
  }, [onError]);
  function dismiss() {
    const command = state.current?.accepted;
    state.current = null;
    show(null);
    if (command) void sessionHandoff(id, command.replace("/move confirm ", "/move cancel "), {}).catch(() => {});
  }
  useEffect(() => {
    let live = true;
    const queued = () => !!queueOf(id).entries.length || !!queueOf(id).editing;
    const cancel = () => {
      if (!state.current) return;
      state.current = null;
      show(null);
    };
    const stopQueue = subscribeQueues(() => {
      if (queued()) cancel();
    });
    const stopMessages = onRecords(id, (batch) => {
      if (batch.some((row) => row.event.type === "user" || row.event.type === "replay")) cancel();
    });
    const registration = listen<Signal>("move-proposal", ({ payload }) => {
      if (!live || payload.session !== id) return;
      if (payload.state === "cancel" || queued()) return cancel();
      if (payload.state === "offer") {
        state.current = { ready: false };
        show("offer");
        return;
      }
      const pending = state.current;
      if (payload.state !== "ready" || !pending || pending.ready) return;
      pending.ready = true;
      const command = pending.accepted;
      if (!command) return;
      show("moving");
      void flushDrafts()
        .then(async () => {
          if (!live || state.current !== pending || queued()) return;
          const reply = await sessionHandoff(id, command, {});
          if (!reply.moved) throw new Error(reply.text || "Could not move the thread. Review the destination again.");
        })
        .catch((error: unknown) => {
          if (live) report.current(String(error));
        })
        .finally(() => {
          if (live && state.current === pending) cancel();
          void client.invalidateQueries({ queryKey: ["sessions"] });
        });
    });
    return () => {
      live = false;
      state.current = null;
      stopMessages();
      stopQueue();
      void registration.then((stop) => stop());
    };
  }, [client, id]);
  if (!step) return null;
  if (step === "review")
    return (
      <Suspense fallback={null}>
        <Review
          session={session}
          onOpen={onOpen}
          onError={onError}
          close={dismiss}
          defer={(command) => {
            const proposal = state.current;
            if (!proposal) throw new Error("The move was cancelled.");
            if (proposal.ready) return false;
            proposal.accepted = command;
            show("waiting");
            return true;
          }}
        />
      </Suspense>
    );
  return (
    <section
      aria-label="Suggested move"
      className="mx-4 my-2 flex flex-wrap items-center gap-2 rounded-panel border border-border bg-surface p-3 text-sm"
    >
      <span role="status" className="flex-1">
        {step === "moving"
          ? "Moving the thread…"
          : step === "waiting"
            ? "The thread will move after this reply. Sending a message cancels the move."
            : "The agent suggests continuing this thread on another machine."}
      </span>
      {step !== "moving" && (
        <Button size="sm" variant="secondary" onClick={dismiss}>
          {step === "waiting" ? "Cancel move" : t("Decline")}
        </Button>
      )}
      {step === "offer" && (
        <Button size="sm" onClick={() => show("review")}>
          Choose machine
        </Button>
      )}
    </section>
  );
}

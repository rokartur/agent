// What the page shows of the pull request watches (T3-130). A watch is Rust's: its own thread reads the pull request and
// wakes the session. The page starts and stops one, lists the ones that run, and hears a `forge-watch` event for each
// change it found, to show it. The event wakes nobody, so nothing here sends a prompt.
import { useQuery, useQueryClient, type QueryClient } from "@tanstack/react-query";
import { useEffect } from "react";
import { forgeWatch, forgeWatches, onForgeLinksChanged, onForgeWatch, type ForgeWatchEvent } from "./forge-ipc";
import { watchKey, watchNote } from "./forge-model";

const WATCHES = ["forge-watches"] as const;
/** Why watches ended, by `watchKey`: the event is the only place that says, once the watch is off the list. */
const ENDED = ["forge-watch-ended"] as const;
type Ended = Record<string, string>;

/** What a `forge-watch` event changes on the page: what names the watch is read again, and why it ended is kept. */
export function heardWatch(client: QueryClient, event: ForgeWatchEvent) {
  if (event.ended) {
    client.setQueryData<Ended>(ENDED, (old) => ({ ...old, [watchKey(event.session, event.number)]: event.ended }));
  }
  void client.invalidateQueries({ queryKey: WATCHES });
  void client.invalidateQueries({ queryKey: ["forge-links", event.session] });
  void client.invalidateQueries({ queryKey: ["forge-item", event.session] });
}

/** A watch the user starts or stops again is not the one that ended: what it said then goes. */
export function forgetEnded(client: QueryClient, session: string, number: number) {
  const gone = watchKey(session, number);
  client.setQueryData<Ended>(ENDED, (old) =>
    Object.fromEntries(Object.entries(old ?? {}).filter(([key]) => key !== gone)),
  );
}

/**
 * Starts or stops a watch. Rust refuses with its reason (no remote, a host it cannot watch, a file it cannot keep, the
 * limit), which this throws for the page to show. A watch that did not start without failing, for a pull request that
 * already merged or closed, comes back with `watching` false and the reason as its status.
 */
export async function toggleWatch(client: QueryClient, session: string, number: number, on: boolean) {
  const result = await forgeWatch(session, number, on);
  forgetEnded(client, session, number);
  return result;
}

/** What to show when a watch did not start: Rust's reason, only for a start. */
export const notStarted = (on: boolean, result: { watching: boolean; status: string }) =>
  on && !result.watching ? result.status : "";

/** The watches that run, kept current by the `forge-watch` events, and what each says beside its button. */
export function useForgeWatches() {
  const client = useQueryClient();
  useEffect(() => onForgeWatch((event) => heardWatch(client, event)), [client]);
  useEffect(
    () =>
      onForgeLinksChanged((session) => {
        void client.invalidateQueries({ queryKey: ["forge-links", session] });
        void client.invalidateQueries({ queryKey: ["forge-item", session, "issues"] });
      }),
    [client],
  );
  // Asking also brings the saved watches back once per run, for an app whose start did not.
  const running = useQuery({ queryKey: WATCHES, queryFn: forgeWatches, refetchInterval: 60_000 });
  const ended = useQuery({
    queryKey: ENDED,
    queryFn: (): Ended => ({}),
    initialData: {} as Ended,
    staleTime: Infinity,
    gcTime: Infinity,
  });
  return {
    /** What the watch of `number` for `session` says: empty when there is nothing to add to "Watching". */
    note: (session: string, number: number) =>
      watchNote(
        running.data?.find((state) => state.session === session && state.number === number),
        ended.data[watchKey(session, number)],
      ),
  };
}

// An agent's request to link a computer, as a card above its session's composer (HOST-11), at no cost until one comes.
// Every session's tab renders the gate, so it reads nothing and loads nothing of the module: it hears the window
// event the app sends as an agent asks and as the owner answers, and only once a session's agent has asked does it
// load the card, `LinkRequests`, which then reads that session's requests. The app keeps requests in memory alone,
// so a start has none to read. A window reloaded while one waits shows it in Settings → Linked environments.
import { listen } from "@tauri-apps/api/event";
import { Suspense, lazy, useSyncExternalStore } from "react";
import type { RequestView } from "./linked-hosts-bindings";

/** The window event the app sends with a `RequestView` as an agent asks to link a computer and as the owner answers. */
export const LINK_REQUEST_EVENT = "linked-hosts-request";

const LinkRequests = lazy(async () => ({ default: (await import("./linked-hosts-settings")).LinkRequests }));

/** The sessions whose agents asked while this window listened. The card stays once there, with what was answered. */
const asked = new Set<string>();
const watchers = new Set<() => void>();
let listening = false;

/** Notes a request the app told of: its session gets the card. */
export function heard(request: Pick<RequestView, "session">) {
  if (!request.session || asked.has(request.session)) return;
  asked.add(request.session);
  for (const watcher of watchers) watcher();
}

/** Whether `session`'s agent asked while this window listened. */
export function hasAsked(session: string) {
  return asked.has(session);
}

/** For tests: forgets what was heard. */
export function forgetHeard() {
  asked.clear();
}

function watch(watcher: () => void) {
  watchers.add(watcher);
  // One listener for the window, kept while it lives: a request that comes while no tab shows its session still
  // gives that session its card when it is shown.
  if (!listening) {
    listening = true;
    listen<RequestView>(LINK_REQUEST_EVENT, (message) => heard(message.payload)).catch(() => {
      listening = false;
    });
  }
  return () => {
    watchers.delete(watcher);
  };
}

/** The card of `session`'s requests to link a computer, or nothing while its agent asked for none. */
export function LinkRequestsGate({ session }: { session: string }) {
  const shown = useSyncExternalStore(
    watch,
    () => hasAsked(session),
    () => hasAsked(session),
  );
  if (!shown) return null;
  return (
    <Suspense fallback={null}>
      <LinkRequests session={session} />
    </Suspense>
  );
}

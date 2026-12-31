// Asks the window to show a bots' page or a session, from a place that does not know the window.
import type { BotPlace } from "./bots-model";

export const OPEN_BOTS = "bots:open";
export const OPEN_SESSION = "bots:session";

export const openBots = (place: BotPlace) => window.dispatchEvent(new CustomEvent(OPEN_BOTS, { detail: place }));
export const openBotSession = (id: string) => window.dispatchEvent(new CustomEvent(OPEN_SESSION, { detail: id }));

const SESSION_LINK = "ade://session/";

/** A click on a link to a session shows it; native.ts opens the web ones. */
export function followSessionLink(href: string | undefined, event: { preventDefault: () => void }) {
  if (!href?.startsWith(SESSION_LINK)) return;
  event.preventDefault();
  openBotSession(href.slice(SESSION_LINK.length));
}

/** Calls back for each request; returns how to stop. */
export function onBotRequests(bots: (place: BotPlace) => void, session: (id: string) => void): () => void {
  const page = (event: Event) => bots((event as CustomEvent<BotPlace>).detail);
  const chat = (event: Event) => session((event as CustomEvent<string>).detail);
  window.addEventListener(OPEN_BOTS, page);
  window.addEventListener(OPEN_SESSION, chat);
  return () => {
    window.removeEventListener(OPEN_BOTS, page);
    window.removeEventListener(OPEN_SESSION, chat);
  };
}

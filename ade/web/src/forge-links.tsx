// The pull requests and issues a session is linked to (T3-124): their state and checks, a way to each, the watch on
// a pull request, and Unlink. A link whose status cannot be read stays, with the reason beside it. A watch says what it
// last did under its row; when it could not start, or could not be stopped, the row says why.
import { Button } from "@rokartur/ui/button";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { useProbeInterval } from "./background-probe";
import { forgeLinks, forgeSettings, unlinkSession, type ForgeKind, type ForgeLink } from "./forge-ipc";
import { forgeOpensInApp, isWeb } from "./forge-model";
import { notStarted, toggleWatch, useForgeWatches } from "./forge-watch";
import { openLink } from "./ipc";

const kindOf = (link: ForgeLink): ForgeKind => (link.kind === "pr" ? "pull_requests" : "issues");

/** What a link's row says after its number: the title, then the state and the checks. */
export function linkFacts(link: ForgeLink) {
  const state = link.state ? link.state[0] + link.state.slice(1).toLowerCase() : "";
  return [state, link.checks, link.watching ? "Watching" : ""].filter(Boolean).join(" · ");
}

export function ForgeLinkedItems({
  session,
  standalone = false,
  open,
}: {
  session: string;
  standalone?: boolean;
  /** Opens the item on the pull requests and issues page. */
  open: (kind: ForgeKind, number: number) => void;
}) {
  const client = useQueryClient();
  const key = ["forge-links", session];
  // A pause of the background activity profile holds this repeat alone: the first read, a refresh and a watch's
  // event still read at once.
  const every = useProbeInterval(key, 120_000);
  const links = useQuery({ queryKey: key, queryFn: () => forgeLinks(session), refetchInterval: every });
  const settings = useQuery({ queryKey: ["forge-settings"], queryFn: forgeSettings });
  const watches = useForgeWatches();
  // Why a watch did not start or stop, by pull request number, until the next try.
  const [problems, setProblems] = useState<Record<number, string>>({});
  const refresh = () => client.invalidateQueries({ queryKey: key });
  const watch = async (link: ForgeLink) => {
    const on = !link.watching;
    try {
      const result = await toggleWatch(client, session, link.number, on);
      setProblems((now) => ({ ...now, [link.number]: notStarted(on, result) }));
    } catch (failure) {
      setProblems((now) => ({ ...now, [link.number]: String(failure) }));
    }
    await Promise.all([refresh(), client.invalidateQueries({ queryKey: ["forge-watches"] })]);
  };
  if (standalone && links.isPending) return <p role="status">Loading linked items…</p>;
  if (standalone && links.isError) return <p role="alert">{String(links.error)}</p>;
  if (!links.data || links.data.length === 0)
    return standalone ? <p className="text-sm text-secondary">No linked pull requests or issues.</p> : null;
  return (
    <ul aria-label="Linked pull requests and issues" className="flex flex-col gap-1 text-sm">
      {links.data.map((link) => {
        const note = link.kind === "pr" ? watches.note(session, link.number) : "";
        return (
          <li key={`${link.kind}-${link.number}`} className="flex flex-wrap items-center gap-2">
            <button
              className="min-w-0 flex-1 truncate text-left"
              disabled={link.kind === "issue" && !!link.error && !link.url}
              onClick={(event) => {
                // The setting sends a pull request link to the app's own page; Cmd or Ctrl, to the browser.
                const inApp = forgeOpensInApp(event, settings.data ?? { pr_links_open_in_app: true });
                if (!inApp && isWeb(link.url)) void openLink(session, link.url);
                else open(kindOf(link), link.number);
              }}
            >
              <span className="text-xs text-secondary">{`${link.kind === "pr" ? "PR" : "Issue"} #${link.number} `}</span>
              {link.title}
            </button>
            <span className="text-xs text-secondary">{linkFacts(link)}</span>
            {/* A watch that runs can always be stopped, even when the host cannot be read just now. */}
            {link.kind === "pr" && (link.state === "OPEN" || link.watching) && (
              <Button
                variant="ghost"
                size="sm"
                aria-pressed={link.watching}
                aria-label={`${link.watching ? "Stop watching" : "Watch"} #${link.number}`}
                onClick={() => void watch(link)}
              >
                {link.watching ? "Stop watching" : "Watch"}
              </Button>
            )}
            <Button
              variant="ghost"
              size="sm"
              aria-label={`Unlink #${link.number}`}
              onClick={() => void unlinkSession(session, kindOf(link), link.number).then(refresh)}
            >
              Unlink
            </Button>
            {note && (
              <p role="status" aria-label={`Watch of #${link.number}`} className="w-full text-xs text-secondary">
                {note}
              </p>
            )}
            {problems[link.number] && (
              <p role="alert" className="w-full text-xs whitespace-pre-wrap text-warning">
                {problems[link.number]}
              </p>
            )}
            {link.error && <p className="w-full text-xs text-warning">{link.error}</p>}
          </li>
        );
      })}
    </ul>
  );
}

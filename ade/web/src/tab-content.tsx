// What a tab shows. The composer, the diff, the files and the terminal come with their own tickets (#505 to #508);
// until then those tabs name what they hold.
import { useQuery } from "@tanstack/react-query";
import { useMemo } from "react";
import { openLink, sessionRecords, type SessionInfo, type Tab } from "./ipc";
import { applyRecords, emptyThread } from "./thread";
import { ThreadView } from "./thread-view";

type Props = { tab: Tab; session: SessionInfo | undefined; openSession?: (id: string) => void };

export function TabContent({ tab, session, openSession }: Props) {
  const label =
    tab.kind === "lane" ? `lane-${tab.session}` : tab.kind === "terminal" ? `terminal-${tab.terminal}` : tab.kind;
  if ((tab.kind === "chat" || tab.kind === "lane") && session)
    return (
      <div data-testid={label} data-thread={session.id} className="h-full">
        <SessionThread key={session.id} id={session.id} openSession={openSession} />
      </div>
    );
  return (
    <div data-testid={label} className="flex h-full flex-col gap-1 p-4 text-sm">
      <p className="font-medium">{session?.title ?? (tab.kind === "chat" ? "No session" : "")}</p>
      <p className="text-secondary">{placeholder(tab)}</p>
    </div>
  );
}

/** A stored session's thread. */
function SessionThread({ id, openSession }: { id: string; openSession?: (id: string) => void }) {
  const records = useQuery({ queryKey: ["records", id], queryFn: () => sessionRecords(id) });
  const thread = useMemo(() => applyRecords(emptyThread, records.data ?? []), [records.data]);
  const onLink = (url: string) => {
    if (url.startsWith("ade://session/")) openSession?.(url.slice("ade://session/".length));
    else void openLink(id, url);
  };
  return <ThreadView rows={thread.rows} live={false} onLink={onLink} />;
}

function placeholder(tab: Tab) {
  switch (tab.kind) {
    case "chat":
    case "lane":
      return "The transcript and composer arrive with the thread view.";
    case "diff":
      return "The diff arrives with the review view.";
    case "files":
      return "The files arrive with the editor.";
    case "overview":
      return "The overview arrives with the thread actions.";
    case "terminal":
      return "The terminal arrives with the terminal view.";
  }
}

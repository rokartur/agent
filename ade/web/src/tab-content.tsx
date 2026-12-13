// What a tab shows. The chat's transcript and composer, the diff, the files and the terminal come with their own
// tickets (#503 to #508); until then each tab names what it holds.
import type { SessionInfo, Tab } from "./ipc";

export function TabContent({ tab, session }: { tab: Tab; session: SessionInfo | undefined }) {
  const label =
    tab.kind === "lane" ? `lane-${tab.session}` : tab.kind === "terminal" ? `terminal-${tab.terminal}` : tab.kind;
  return (
    <div data-testid={label} className="flex h-full flex-col gap-1 p-4 text-sm">
      <p className="font-medium">{session?.title ?? (tab.kind === "chat" ? "No session" : "")}</p>
      <p className="text-secondary">{placeholder(tab)}</p>
    </div>
  );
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

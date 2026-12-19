// A tab in a window of its own. Closing the window gives the tab back to the main window (`pop_out` in window.rs).
import { useQuery } from "@tanstack/react-query";
import { title } from "./dock";
import { sessions, type Tab } from "./ipc";
import { TabContent } from "./tab-content";

export function PopOut({ tab }: { tab: Tab }) {
  const list = useQuery({ queryKey: ["sessions"], queryFn: sessions });
  const session =
    tab.kind === "lane"
      ? list.data?.find((session) => session.id === tab.session)
      : list.data?.find((session) => !session.archived);
  return (
    <main className="flex h-screen flex-col bg-background text-foreground">
      <header
        data-tauri-drag-region
        className="flex h-10 flex-none items-center border-b border-border-subtle px-3 text-sm"
      >
        {tab.kind === "lane" ? (session?.title ?? "Lane") : title(tab)}
      </header>
      <div className="min-h-0 flex-1 bg-surface-raised">
        <TabContent tab={tab} session={session} />
      </div>
    </main>
  );
}

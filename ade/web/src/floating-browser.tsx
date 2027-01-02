import type { AgentBrowser } from "./agent-browsers";
import { BrowserTab } from "./browser-tab";
import { FloatingFrame } from "./floating-frame";

/** Keep the native view mounted while moving it. The agent's temporary page
 * address must never enter workspace history or be restored into a different session. */
export default function FloatingBrowser({
  session,
  url,
  agent,
  agents,
  muted,
  onMutedChange,
  covered,
  openInPanel,
  close,
}: {
  session: string;
  url: string;
  /** The tab an agent works in; without one the preview opens `url` in a tab of its own. */
  agent?: AgentBrowser;
  agents: readonly AgentBrowser[];
  muted?: boolean;
  onMutedChange?: (muted: boolean) => void;
  covered: boolean;
  /** Shows the page in the panel instead. */
  openInPanel: () => void;
  close: () => void;
}) {
  return (
    <FloatingFrame openInPanel={openInPanel} close={close}>
      {agent ? (
        <BrowserTab
          key={agent.tab}
          bare
          session={session}
          covered={covered}
          agent={agent}
          muted={muted}
          onMutedChange={onMutedChange}
        />
      ) : (
        <BrowserTab bare session={session} covered={covered} initialLocation={url} agents={agents} />
      )}
    </FloatingFrame>
  );
}

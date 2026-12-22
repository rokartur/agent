import "../src/index.css";
import { createRoot } from "react-dom/client";
import type { SessionReply } from "../src/ipc";
import { SessionReplyDialog } from "../src/session-reply";

const root = createRoot(document.getElementById("root")!);
const bridge = window as Window & typeof globalThis & { command(text: string): Promise<SessionReply> };
async function run(command: string) {
  const reply = await bridge.command(command);
  root.render(
    <SessionReplyDialog
      key={command}
      session="import"
      command={command}
      reply={reply}
      run={run}
      close={() => root.unmount()}
      pending={false}
      error=""
    />,
  );
}
void run("/mcp import " + location.search.slice(1));

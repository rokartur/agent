import { translate } from "./internationalization";
import type { CliSession } from "./ipc";

type Server = Pick<CliSession, "session" | "pid" | "running">;

/** Some hosts acknowledge Stop just before unregistering the session. Re-read only
 * the list. Never send another stop or hide a new server under the same name. */
export async function waitForStoppedSession(target: Server, refresh: () => Promise<readonly Server[]>) {
  for (const delay of [0, 100, 300]) {
    if (delay) await new Promise((resolve) => setTimeout(resolve, delay));
    const listed = await refresh();
    if (!listed.some((row) => row.running && row.session === target.session && row.pid === target.pid)) return;
  }
  throw new Error(
    translate("The server accepted the stop request but still appears in the list. Refresh to check its status."),
  );
}

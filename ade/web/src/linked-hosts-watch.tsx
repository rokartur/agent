// The session an agent started on a linked computer, opened from the card under its call (linked-hosts-call-card.tsx):
// read only, as Settings → Environments → Linked environments → Sessions opens it, with "Connect to interact" for a
// link with full access. Loaded only once the owner opens it; it reads the view and that computer's sessions then, and
// never on a timer.
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { useQuery, type UseQueryResult } from "@tanstack/react-query";
import { useTranslation } from "./internationalization";
import { type LinkedCall, linkNamed } from "./linked-hosts-call";
import { linkedHostsSessions, useLinkedHosts, type LinkedHostsView } from "./linked-hosts-ipc";
import { readSessions, sessionTitle } from "./linked-hosts-model";
import { LinkedSessionPane, linkedSessionsQuery } from "./linked-hosts-session";

export function WatchLinkedSession({ started, onClose }: { started: LinkedCall; onClose: () => void }) {
  const t = useTranslation();
  const hosts = useLinkedHosts({ poll: false });
  const link = hosts.data ? linkNamed(hosts.data.links, started.environment) : null;
  return (
    <Dialog open onOpenChange={(shown) => !shown && onClose()}>
      <DialogPopup size="xl">
        <DialogHeader
          title={t("Thread on {environment}", { environment: link?.label ?? started.environment })}
          description={t(
            "Read only, as that computer sends it. The agent here works in it through its own tools, within the link's access.",
          )}
        />
        <DialogBody>
          <WatchedSession started={started} hosts={hosts} />
        </DialogBody>
      </DialogPopup>
    </Dialog>
  );
}

/** What the dialog shows for `started`: the session read only once the view is read, the module is on here, and the
 * computer is still linked; why not, otherwise. Its title is the one that computer lists, read once. */
export function WatchedSession({
  started,
  hosts,
}: {
  started: LinkedCall;
  hosts: Pick<UseQueryResult<LinkedHostsView>, "data" | "isError" | "error">;
}) {
  const t = useTranslation();
  const view = hosts.data;
  const link = view ? linkNamed(view.links, started.environment) : null;
  const sessions = useQuery({
    queryKey: linkedSessionsQuery(link?.id ?? ""),
    queryFn: async () => readSessions(await linkedHostsSessions(link?.id ?? "")),
    enabled: !!view?.enabled && !!link,
  });
  if (!view) {
    return (
      <p role={hosts.isError ? "alert" : "status"} className="text-sm text-secondary">
        {hosts.isError ? String(hosts.error) : t("Reading linked environments…")}
      </p>
    );
  }
  if (!view.enabled) {
    return (
      <p className="text-sm text-secondary">
        {t(
          "Linked environments are off here. Turn them on in Settings → Environments → Linked environments to watch this thread.",
        )}
      </p>
    );
  }
  if (!link)
    return (
      <p className="text-sm text-secondary">
        {t("{environment} is no longer linked here.", { environment: started.environment })}
      </p>
    );
  const listed = sessions.data?.find((session) => session.id === started.session);
  return (
    <LinkedSessionPane link={link} session={started.session} title={listed ? sessionTitle(listed) : t("Thread")} />
  );
}

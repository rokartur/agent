// Both the conversation and the environments page use the session's own control connection.
// A receipt is only a destination. Opening it still looks up the CLI session on the named host.
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Button } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { flushDrafts } from "./drafts";
import { environmentsView } from "./environment-ipc";
import { ThreadHandoffBanner, ThreadHandoffDialog } from "./environment-handoff";
import { transferState, type HandoffControl, type HandoffDestination } from "./environment-handoff-model";
import { useTranslation } from "./internationalization";
import { openCliSession, sessionHandoff, sessionHandoffStatus, type SessionInfo } from "./ipc";
import { isScratch } from "./navigation";

type Props = {
  session: SessionInfo;
  detached?: boolean;
  onOpen?: (session: string) => void;
  onError: (message: string) => void;
  close?: () => void;
  /** A suggestion cannot authorize a transfer. Hold only a ticket the owner explicitly accepted. */
  defer?: (command: string) => boolean;
  manage?: () => void;
};

export function HandoffWindow({ session, detached, close, manage, onOpen, onError, defer }: Props) {
  const t = useTranslation();
  const client = useQueryClient();
  const status = transferState(session.transfer);
  const mayChange = !detached && status?.kind !== "moved" && status?.kind !== "unreadable";
  const waitForIdle = !!close && !defer;
  const support = useQuery({
    queryKey: ["session-handoff", session.id, waitForIdle],
    queryFn: () => sessionHandoffStatus(session.id, waitForIdle),
    refetchInterval: (query) => (query.state.data === null && !query.state.error ? 750 : false),
    enabled: mayChange,
    gcTime: 0,
    retry: false,
    refetchOnWindowFocus: false,
  });
  const environments = useQuery({ queryKey: ["environments"], queryFn: environmentsView, retry: false });
  const machines = environments.data?.hosts.map(({ id, name, icon, label }) => ({ name: name ?? id, icon, label }));
  const control: HandoffControl = async (text, handoff = {}) => {
    if (text.startsWith("/move confirm ") && defer?.(text)) return { text: t("Waiting for the current reply.") };
    if (text.startsWith("/move confirm ")) await flushDrafts();
    try {
      return await sessionHandoff(session.id, text, handoff);
    } finally {
      // A lost response can mean a pending move. Refresh the banner, never repeat the operation.
      void client.invalidateQueries({ queryKey: ["sessions"] });
    }
  };
  const open =
    onOpen &&
    ((destination: HandoffDestination) => {
      void openCliSession(destination.host === "local" ? null : destination.host, destination.session)
        .then(async (id) => {
          await Promise.all(
            ["sessions", "sidebar", "cli-sessions"].map((key) => client.invalidateQueries({ queryKey: [key] })),
          );
          onOpen(id);
        })
        .catch((error) =>
          onError(
            `${t("Could not open the destination. Reconnect and open it from the original thread.")} ${String(error)}`,
          ),
        );
    });
  const common = {
    transfer: session.transfer,
    capable: mayChange && support.data === true,
    owner: !detached && !session.private,
    control,
    open,
    machines,
  };
  if (!close) return <ThreadHandoffBanner {...common} />;
  if (mayChange && (support.isPending || support.isError || support.data === null)) {
    return (
      <Dialog open onOpenChange={(shown) => !shown && close()}>
        <DialogPopup>
          <DialogHeader title={t("Continue on another machine")} />
          <DialogBody>
            {support.isError ? (
              <>
                <p role="alert">{String(support.error)}</p>
                <Button variant="secondary" disabled={support.isFetching} onClick={() => void support.refetch()}>
                  {t("Retry")}
                </Button>
              </>
            ) : (
              <p role="status">
                {support.data === null
                  ? t("Waiting for the current turn to finish. You can choose a machine afterward.")
                  : t("Checking this thread…")}
              </p>
            )}
            <Button variant="ghost" onClick={close}>
              {t("Cancel")}
            </Button>
          </DialogBody>
        </DialogPopup>
      </Dialog>
    );
  }
  return (
    <ThreadHandoffDialog
      {...common}
      source={session.remote_host ?? "local"}
      scratch={isScratch(session)}
      close={close}
      manage={manage}
    />
  );
}

// The environments page as a window route, with the two dialogs other places open: `/environments` in the router
// renders `EnvironmentsRoute`. `?cwd=` is the folder a session started here opens in, `?pick=1` opens the `/env`
// picker over the page and `?move=<session>` the dialog that continues that session on another machine.
import { useEffect, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { HandoffWindow } from "./handoff-window";
import { rememberSession } from "./navigation";
import { EnvironmentsPage } from "./environment-page";
import { EnvironmentPicker } from "./environment-picker";
import { useTranslation } from "./internationalization";
import { sessions, startSession, type SessionInfo } from "./ipc";

import type { EnvironmentsSearch } from "./environment-search";

export function EnvironmentsRoute({ search, close }: { search: EnvironmentsSearch; close: () => void }) {
  const t = useTranslation();
  const [picking, setPicking] = useState(Boolean(search.pick));
  const [moving, setMoving] = useState(search.move ?? "");
  const client = useQueryClient();
  const list = useQuery({ queryKey: ["sessions"], queryFn: sessions, enabled: !!moving });
  const source = list.data?.find((session) => session.id === moving);
  const [started, setStarted] = useState<{ id: string; environment: string } | null>(null);
  const [error, setError] = useState("");
  // The route stays mounted while its search changes, so a link to the picker or to a move opens it then too.
  useEffect(() => setPicking(Boolean(search.pick)), [search.pick]);
  useEffect(() => setMoving(search.move ?? ""), [search.move]);
  const cwd = search.cwd ?? "";
  const start = async (command: string[], environment: string) => {
    try {
      setStarted({ id: await startSession(command, cwd), environment });
      setError("");
    } catch (failure) {
      setError(String(failure));
      throw failure;
    }
  };
  return (
    <>
      {started && (
        <p role="status" data-testid="environment-started" data-session={started.id} className="px-4 pt-3 text-sm">
          {started.environment === "local"
            ? t("Started a thread on this computer.")
            : t("Started a thread on {name}.", { name: started.environment })}
        </p>
      )}
      {error && (
        <p role="alert" className="px-4 pt-3 text-sm break-words text-danger">
          {error}
        </p>
      )}
      <EnvironmentsPage
        close={close}
        start={cwd ? (command, environment) => void start(command, environment).catch(() => {}) : undefined}
      />
      {picking && <EnvironmentPicker cwd={cwd} start={start} close={() => setPicking(false)} />}
      {moving && !source && !list.isPending && (
        <p role="alert">
          {list.isError
            ? String(list.error)
            : t("This conversation is no longer available. Open a conversation and try again.")}
        </p>
      )}
      {source && (
        <HandoffWindow
          key={source.id}
          session={source}
          onError={setError}
          close={() => setMoving("")}
          onOpen={(id) => {
            const destination = client.getQueryData<SessionInfo[]>(["sessions"])?.find((item) => item.id === id);
            if (!destination) return setError(t("The destination is unavailable. Reconnect and open it again."));
            rememberSession(destination);
            close();
          }}
        />
      )}
    </>
  );
}

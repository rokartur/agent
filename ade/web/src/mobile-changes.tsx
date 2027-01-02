// For reading and comments: what writes to the repository, such as staging, stays in Agent's window.
import { useQuery } from "@tanstack/react-query";
import type { DiffRequest } from "./diff-request";
import { DiffTab } from "./diff-tab";
import { sessions } from "./ipc";
import { useKnown } from "./mobile-runtime";
import { canReadChanges } from "./mobile-transport";
import { ScreenTitle } from "./mobile-ui";

export function ChangesScreen({ id, request, onTaken }: { id: string; request?: DiffRequest; onTaken: () => void }) {
  const allowed = canReadChanges(useKnown());
  const list = useQuery({ queryKey: ["sessions"], queryFn: sessions, enabled: allowed });
  const session = list.data?.find((each) => each.id === id);
  return (
    <section className="m-screen m-changes" aria-labelledby="changes-title">
      <ScreenTitle backable>
        <span id="changes-title">Changes</span>
      </ScreenTitle>
      <div className="m-changes-view">
        {!allowed ? (
          <p role="alert" className="m-error">
            This device may not read changes. Pair it again with the permission "Read files".
          </p>
        ) : session ? (
          <DiffTab session={session} request={request} onTaken={onTaken} readOnly />
        ) : list.isPending ? (
          <p role="status" className="m-loading">
            Loading changes…
          </p>
        ) : (
          <p role="alert" className="m-error">
            {list.isError ? String(list.error) : "This thread is not on the computer any more."}
          </p>
        )}
      </div>
    </section>
  );
}

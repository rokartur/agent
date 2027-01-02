// The window's two pages for an outside app (EXT-01, EXT-02): `/connect-agent`, the wizard that hands an app this
// computer's MCP address and a one-time code, and `/approve-agent`, where the owner answers a sign-in that waits.
// The sign-in page an app opens in a browser is another thing: the listener serves it, and it cannot approve
// without a code. Here the person is at the computer, in Agent's own window, so the answer needs none.
import { Button } from "@rokartur/ui/button";
import { useState, type ReactNode } from "react";
import { useExternalMcp } from "./external-mcp-ipc";
import { approvalState } from "./external-mcp-model";
import { ApprovalFlow, Decided, UseInAnotherApp, WIZARD_TITLE } from "./external-mcp-settings";
import { PendingList } from "./external-mcp-views";
import { useTranslation } from "./internationalization";

function Page({ title, close, children }: { title: string; close: () => void; children: ReactNode }) {
  const t = useTranslation();
  return (
    <section aria-label={title} className="flex min-h-0 flex-1 flex-col gap-3 overflow-y-auto p-4">
      <header className="flex items-center gap-2">
        <h1 className="flex-1 text-lg font-semibold">{title}</h1>
        <Button variant="ghost" onClick={close}>
          {t("Close")}
        </Button>
      </header>
      <div className="w-full max-w-xl">{children}</div>
    </section>
  );
}

/** `/connect-agent`: the wizard as a page. `review` opens a sign-in that waits, `manageAccess` the connected clients. */
export function ConnectAgentPage({
  close,
  review,
  manageAccess,
}: {
  close: () => void;
  review: (request: string) => void;
  manageAccess?: () => void;
}) {
  const t = useTranslation();
  return (
    <Page title={t(WIZARD_TITLE)} close={close}>
      <UseInAnotherApp onDone={close} onManageAccess={manageAccess} onReview={review} />
    </Page>
  );
}

/** `/approve-agent`: the sign-in `request` names, for the owner's answer; with none named, the ones that wait.
 * `review` goes to another sign-in, or to the list with nothing named, and `connect` to the wizard. */
export function ApproveAgentPage({
  request,
  review,
  connect,
  close,
}: {
  request?: string;
  review: (request?: string) => void;
  connect?: () => void;
  close: () => void;
}) {
  const t = useTranslation();
  const mcp = useExternalMcp();
  // How the owner answered here. The view no longer lists an answered sign-in, so the page remembers which it was.
  const [decided, setDecided] = useState<{ request: string; answer: "approved" | "denied" } | null>(null);
  const title = t("Agent sign-in");
  if (!mcp.data) {
    return (
      <Page title={title} close={close}>
        {mcp.isPending ? (
          <p role="status" className="text-sm text-muted">
            {t("Reading the sign-ins that wait…")}
          </p>
        ) : (
          <p role="alert" className="text-sm break-words text-danger">
            {String(mcp.error)}
          </p>
        )}
      </Page>
    );
  }
  const view = mcp.data;
  const answer = decided && decided.request === request ? decided.answer : null;
  const state = approvalState(view, request);
  const others = view.pending.filter((waiting) => waiting.id !== request).length;
  return (
    <Page title={title} close={close}>
      <div className="grid gap-4">
        {answer ? (
          <Decided answer={answer} onDone={close} />
        ) : state.kind === "review" ? (
          <ApprovalFlow
            key={state.pending.id}
            pending={state.pending}
            mcp={view}
            onDecided={(given) => setDecided({ request: state.pending.id, answer: given })}
          />
        ) : state.kind === "over" ? (
          <Decided answer={null} onDone={close} />
        ) : state.kind === "list" ? (
          <>
            <p className="text-sm text-muted">
              {t(
                "Each of these apps opened this computer's sign-in page and waits for your answer. Only approve a sign-in you just started. A sign-in waits {minutes} minutes.",
                { minutes: view.pending_minutes },
              )}
            </p>
            <div className="rounded-control border border-border">
              <PendingList pending={state.pending} now={view.now} onReview={review} />
            </div>
          </>
        ) : (
          <>
            <p role="status" className="text-sm">
              {t(
                "No sign-in is waiting. One shows here when an app you gave this computer's MCP address opens its sign-in page.",
              )}
            </p>
            {connect && (
              <div>
                <Button variant="secondary" onClick={connect}>
                  {t("Connect an app")}
                </Button>
              </div>
            )}
          </>
        )}
        {(answer !== null || state.kind === "over") && others > 0 && (
          <div>
            <Button variant="ghost" onClick={() => review(undefined)}>
              {t("Other sign-ins that wait: {count}", { count: others })}
            </Button>
          </div>
        )}
      </div>
    </Page>
  );
}

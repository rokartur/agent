// Pull requests and issues of a project on the paired device (MOB-04): the computer's forge list for the project and
// the shared detail view (forge-detail.tsx) of one. Reading works offline from what was read last, labelled stale.
// What changes a pull request or an issue on its host shows only on a device paired with `source-control:write`.
// Rerunning CI and the forge settings stay on the computer.
import { Button } from "@rokartur/ui/button";
import { SegmentedControlList, SegmentedControlRoot } from "@rokartur/ui/segmented-control";
import { useToastStack } from "@rokartur/ui/toast-stack";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { Detail, type PullRequestRef } from "./forge-detail";
import { forgeItem, forgeQuery, type ForgeKind, type ForgeRow } from "./forge-ipc";
import { NewIssue } from "./forge-new-issue";
import { Icon } from "./icon";
import { linkSession, projects, saveDraft, sessionRecords, sessions, startSession, type SessionInfo } from "./ipc";
import { usePrefs } from "./mobile-prefs";
import { go, type Screen } from "./mobile-routes";
import { ago, runtime, useConnection, useKnown, useStaleAt } from "./mobile-runtime";
import { OPERATE, SOURCE_CONTROL, offers, type Me } from "./mobile-transport";
import { ScreenTitle, StaleNote } from "./mobile-ui";

const KINDS = [
  { value: "pull_requests", label: "Pull requests" },
  { value: "issues", label: "Issues" },
];
const STATES = [
  { value: "open", label: "Open" },
  { value: "closed", label: "Closed" },
  { value: "all", label: "All" },
];

/** Whether this device may do `method` on the host of a repository. */
const mayWrite = (known: Me | null | undefined, method: string) =>
  !!known?.client.scopes.includes(SOURCE_CONTROL) && offers(known, method);

/** The session the detail reads through: the newest one of the project that keeps its data. */
function sessionFor(list: SessionInfo[] | undefined, project: string) {
  const { ipc } = runtime();
  return list?.find((info) => info.project === project && !ipc.isPrivate(info.id));
}

export function PrsScreen({ project }: { project: string | null }) {
  const known = useKnown();
  const state = usePrefs();
  const [kind, setKind] = useState<ForgeKind>("pull_requests");
  const [status, setStatus] = useState("open");
  const [filing, setFiling] = useState(false);
  const [missing, setMissing] = useState<ForgeRow | null>(null);
  const list = useQuery({ queryKey: ["projects"], queryFn: projects });
  const all = useQuery({ queryKey: ["sessions"], queryFn: sessions });
  const chosen = project ?? state.lastProject[known?.host.id ?? ""] ?? list.data?.[0]?.path ?? null;
  const query = { state: status, limit: 50 };
  const rows = useQuery({
    queryKey: ["forge-query", chosen, kind, status],
    queryFn: () => forgeQuery({ project: chosen! }, kind, query),
    enabled: !!chosen,
  });
  const stale = useStaleAt("forge_query", { scope: { project: chosen }, kind, query });
  const label = list.data?.find((each) => each.path === chosen)?.name ?? chosen ?? "";
  const open = (row: ForgeRow) => {
    const session = chosen ? sessionFor(all.data, chosen) : undefined;
    if (!session) {
      setMissing(row);
      return;
    }
    go({ name: "pr", session: session.id, kind, number: row.number, project: chosen });
  };
  return (
    <section className="m-screen" aria-labelledby="prs-title">
      <ScreenTitle>
        <span id="prs-title">Pull requests</span>
      </ScreenTitle>
      <div className="m-toolbar">
        <label className="m-select-label">
          <span className="m-visually-hidden">Project</span>
          <select
            className="m-select"
            value={chosen ?? ""}
            onChange={(event) => go({ name: "prs", project: event.target.value || null }, true)}
          >
            {(list.data ?? []).map((each) => (
              <option key={each.path} value={each.path}>
                {each.name}
              </option>
            ))}
          </select>
        </label>
        <SegmentedControlRoot
          label="Kind"
          options={KINDS}
          value={kind}
          onValueChange={(value) => setKind(value as ForgeKind)}
        >
          <SegmentedControlList />
        </SegmentedControlRoot>
        <SegmentedControlRoot label="State" options={STATES} value={status} onValueChange={setStatus}>
          <SegmentedControlList />
        </SegmentedControlRoot>
      </div>
      {kind === "issues" && chosen && mayWrite(known, "forge_issue_create") && !filing && (
        <Button variant="ghost" onClick={() => setFiling(true)}>
          New issue
        </Button>
      )}
      {kind === "issues" && chosen && filing && (
        <NewIssue
          key={chosen}
          scope={{ project: chosen }}
          session=""
          done={() => {
            setFiling(false);
            void rows.refetch();
          }}
        />
      )}
      <StaleNote at={stale} what={kind === "issues" ? "these issues" : "these pull requests"} />
      {list.isSuccess && !list.data.length && <p className="m-hint">The computer has no projects yet.</p>}
      {rows.isError && (
        <p className="m-banner" data-tone="danger" role="alert">
          <Icon name="circle-alert" />
          <span className="m-banner-text">{String(rows.error)}</span>
        </p>
      )}
      {rows.isPending && chosen && <p className="m-hint">Loading {label}…</p>}
      {rows.isSuccess && !rows.data.length && (
        <p className="m-hint">
          No {status === "all" ? "" : `${status} `}
          {kind === "issues" ? "issues" : "pull requests"} in {label}.
        </p>
      )}
      <ul className="m-list" aria-label={kind === "issues" ? "Issues" : "Pull requests"}>
        {(rows.data ?? []).map((row) => (
          <li key={row.number}>
            <button type="button" className="m-row" onClick={() => open(row)}>
              <span className="m-row-main">
                <span className="m-row-title">
                  <span className="m-row-number">#{row.number}</span> {row.title}
                </span>
                <span className="m-row-meta">
                  {[
                    row.author,
                    row.draft ? "draft" : "",
                    row.checks,
                    row.review,
                    row.updated ? ago(Date.parse(row.updated)) : "",
                  ]
                    .filter(Boolean)
                    .join(" · ")}
                </span>
              </span>
              <Icon name="chevron-right" />
            </button>
          </li>
        ))}
      </ul>
      {missing && <NoSession row={missing} project={chosen ?? ""} close={() => setMissing(null)} />}
    </section>
  );
}

/** A row of a project with no session to read it through: its link, and a session to start. */
function NoSession({ row, project, close }: { row: ForgeRow; project: string; close: () => void }) {
  const work = useWorkOn(project);
  return (
    <section className="m-card" aria-label={`#${row.number}`}>
      <h2 className="m-section-title">
        #{row.number} {row.title}
      </h2>
      <p className="m-hint">The details come through a session of this project. Start one to read them here.</p>
      <div className="m-form-actions">
        <Button variant="ghost" onClick={close}>
          Close
        </Button>
        {row.url.startsWith("https://") && (
          <a className="m-link-button" href={row.url} target="_blank" rel="noreferrer noopener">
            Open in browser
          </a>
        )}
        <Button
          variant="primary"
          loading={work.isPending}
          onClick={() =>
            work.mutate({ number: row.number, title: row.title, url: row.url, head: row.head, base: row.base })
          }
        >
          Work on it
        </Button>
      </div>
    </section>
  );
}

/** T3's "Work on PR": a new session of the project, linked to the pull request, with a first message to send. */
function useWorkOn(project: string) {
  const client = useQueryClient();
  const { toast } = useToastStack();
  const connection = useConnection();
  return useMutation({
    mutationFn: async (pr: PullRequestRef) => {
      if (connection.state !== "online") throw new Error("Starting a session needs the connection to the computer.");
      const id = await startSession([], project);
      await linkSession(id, "pull_requests", pr.number);
      await saveDraft(
        id,
        `Work on pull request #${pr.number}: ${pr.title}\n${pr.url}\nBranch ${pr.head} into ${pr.base}.`,
      );
      return id;
    },
    onSuccess: async (id) => {
      await client.invalidateQueries({ queryKey: ["sidebar"] });
      await client.invalidateQueries({ queryKey: ["sessions"] });
      toast({ type: "success", title: "Session started", description: "Its first message waits in the composer." });
      go({ name: "session", id });
    },
    onError: (error) => toast({ type: "error", title: "Could not start the session", description: String(error) }),
  });
}

export function PrScreen({ screen }: { screen: Extract<Screen, { name: "pr" }> }) {
  const { toast } = useToastStack();
  const rows = useQuery({
    queryKey: ["forge-query", "session", screen.session, screen.kind],
    queryFn: () => forgeQuery({ session: screen.session }, screen.kind, { state: "open", limit: 50 }),
  });
  const all = useQuery({ queryKey: ["sessions"], queryFn: sessions });
  const project = screen.project ?? all.data?.find((info) => info.id === screen.session)?.project ?? "";
  const stale = useStaleAt("forge_item", { id: screen.session, kind: screen.kind, number: screen.number });
  const known = useKnown();
  const canGuide = !!known?.client.scopes.includes(OPERATE) && offers(known, "forge_guide");
  // The guide is asked for the head the detail shows, so its saved copy is found under the same one.
  const item = useQuery({
    queryKey: ["forge-item", screen.session, screen.kind, screen.number],
    queryFn: () => forgeItem(screen.session, screen.kind, screen.number),
    enabled: false,
  });
  const guideAt = useStaleAt("forge_guide", {
    id: screen.session,
    number: screen.number,
    head: item.data?.head ?? "",
  });
  const work = useWorkOn(project);
  const explain = async (pr: PullRequestRef) => {
    // The question waits in the session's composer: nothing is sent before the user sends it.
    try {
      const text = `Explain pull request #${pr.number}: ${pr.title}\n${pr.url}`;
      const transcript = await sessionRecords(screen.session);
      const draft = transcript.draft ? `${transcript.draft}\n\n${text}` : text;
      const kept = transcript.draft_attachments;
      await saveDraft(screen.session, draft, kept, transcript.draft, kept);
      go({ name: "session", id: screen.session });
    } catch (error) {
      toast({ type: "error", title: "Could not prepare the question", description: String(error) });
    }
  };
  return (
    <section className="m-screen m-pr" aria-labelledby="pr-title">
      <ScreenTitle backable>
        <span id="pr-title">
          {screen.kind === "issues" ? "Issue" : "Pull request"} #{screen.number}
        </span>
      </ScreenTitle>
      <StaleNote at={stale} what={screen.kind === "issues" ? "this issue" : "this pull request"} />
      <StaleNote at={guideAt} what="this guide" />
      <div className="m-pr-detail">
        <Detail
          session={screen.session}
          kind={screen.kind}
          number={screen.number}
          rows={rows.data ?? []}
          settings={{ review_guides: canGuide }}
          writes={mayWrite(known, "forge_act")}
          open={(number) => go({ ...screen, number })}
          onWorkOn={project ? (pr) => work.mutate(pr) : undefined}
          onExplain={(pr) => void explain(pr)}
        />
      </div>
    </section>
  );
}

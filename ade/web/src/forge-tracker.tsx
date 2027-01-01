// Linear and Jira issues beside the host's own (T3-131): the list bound to the project, one issue with its comments,
// a comment, a state change and a new issue. Rust holds the keys and talks to the two services; the page never sees
// a token. A Jira Service Management comment says which of the two it is: an internal note or a reply to the customer.
import { Button } from "@rokartur/ui/button";
import { Input } from "@rokartur/ui/input";
import { Textarea } from "@rokartur/ui/textarea";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { forgeTracker, type ForgeTrackerRequest } from "./forge-ipc";
import { isWeb } from "./forge-model";
import { Body, Pick } from "./forge-parts";
import { useTranslation } from "./internationalization";
import { openLink } from "./ipc";

export type Tracker = { type: "linear"; account: string } | { type: "jira"; site: string };

/** One row or one issue of either service, in the page's own words. */
export type TrackerIssue = {
  id: string;
  title: string;
  state: string;
  assignee: string;
  labels: string[];
  url: string;
  body: string;
  comments: { author: string; body: string }[];
};

type Named = { name?: string; displayName?: string };
type LinearIssue = {
  identifier?: string;
  title?: string;
  description?: string;
  url?: string;
  state?: Named;
  assignee?: Named | null;
  labels?: { nodes?: Named[] };
  comments?: { nodes?: { body?: string; user?: Named | null }[] };
};
type Adf = { text?: string; content?: Adf[] };
type JiraIssue = {
  key?: string;
  fields?: {
    summary?: string;
    description?: Adf | null;
    status?: Named;
    assignee?: Named | null;
    labels?: string[];
    comment?: { comments?: { author?: Named; body?: Adf }[] };
  };
};

/** The text of Jira's document format: its paragraphs, one per block. */
export function adfText(node: Adf | null | undefined): string {
  if (!node) return "";
  if (node.text !== undefined) return node.text;
  const parts = (node.content ?? []).map(adfText);
  return parts.join(parts.length > 1 && (node.content ?? []).every((child) => child.content) ? "\n\n" : "");
}

export function trackerIssue(tracker: Tracker, raw: unknown): TrackerIssue {
  if (tracker.type === "linear") {
    const issue = (raw ?? {}) as LinearIssue;
    return {
      id: issue.identifier ?? "",
      title: issue.title ?? "",
      state: issue.state?.name ?? "",
      assignee: issue.assignee?.name ?? "",
      labels: (issue.labels?.nodes ?? []).map((label) => label.name ?? ""),
      url: issue.url ?? "",
      body: issue.description ?? "",
      comments: (issue.comments?.nodes ?? []).map((comment) => ({
        author: comment.user?.name ?? "",
        body: comment.body ?? "",
      })),
    };
  }
  const issue = (raw ?? {}) as JiraIssue;
  const fields = issue.fields ?? {};
  return {
    id: issue.key ?? "",
    title: fields.summary ?? "",
    state: fields.status?.name ?? "",
    assignee: fields.assignee?.displayName ?? "",
    labels: fields.labels ?? [],
    // The site is kept as a bare host name.
    url: issue.key ? `https://${tracker.site}/browse/${issue.key}` : "",
    body: adfText(fields.description),
    comments: (fields.comment?.comments ?? []).map((comment) => ({
      author: comment.author?.displayName ?? "",
      body: adfText(comment.body),
    })),
  };
}

const request = {
  list: (tracker: Tracker, project: string, search: string): ForgeTrackerRequest =>
    tracker.type === "linear"
      ? { type: "linear_issues", account: tracker.account, project, search }
      : { type: "jira_issues", site: tracker.site, project, search },
  read: (tracker: Tracker, id: string): ForgeTrackerRequest =>
    tracker.type === "linear"
      ? { type: "linear_issue", account: tracker.account, id }
      : { type: "jira_issue", site: tracker.site, key: id },
  states: (tracker: Tracker, id: string): ForgeTrackerRequest =>
    tracker.type === "linear"
      ? { type: "linear_states", account: tracker.account, id }
      : { type: "jira_transitions", site: tracker.site, key: id },
  move: (tracker: Tracker, id: string, to: string): ForgeTrackerRequest =>
    tracker.type === "linear"
      ? { type: "linear_set_state", account: tracker.account, id, state: to }
      : { type: "jira_transition", site: tracker.site, key: id, transition: to },
  comment: (tracker: Tracker, id: string, body: string, internal: boolean): ForgeTrackerRequest =>
    tracker.type === "linear"
      ? { type: "linear_comment", account: tracker.account, id, body }
      : { type: "jira_comment", site: tracker.site, key: id, body, internal },
  create: (tracker: Tracker, project: string, title: string, body: string): ForgeTrackerRequest =>
    tracker.type === "linear"
      ? { type: "linear_create", account: tracker.account, project, team: "", title, body }
      : { type: "jira_create", site: tracker.site, project, key: "", title, body },
};

const nameOf = (tracker: Tracker) => (tracker.type === "linear" ? tracker.account : tracker.site);

export function TrackerPage({ session, tracker, project }: { session: string; tracker: Tracker; project: string }) {
  const t = useTranslation();
  const [search, setSearch] = useState("");
  const [asked, setAsked] = useState("");
  const [shown, setShown] = useState<string>();
  const [filing, setFiling] = useState(false);
  const key = ["forge-tracker", tracker.type, nameOf(tracker), project];
  const list = useQuery({
    queryKey: [...key, asked],
    queryFn: () => forgeTracker<unknown[]>(request.list(tracker, project, asked)),
  });
  const rows = (list.data ?? []).map((raw) => trackerIssue(tracker, raw));
  return (
    <div className="flex min-h-0 flex-1 flex-col gap-3">
      <form
        className="flex gap-2"
        onSubmit={(event) => {
          event.preventDefault();
          setAsked(search);
        }}
      >
        <Input
          label={t("Search issues")}
          value={search}
          onChange={(event) => setSearch(event.target.value)}
          className="flex-1"
        />
        <Button variant="secondary" type="submit">
          {t("Search")}
        </Button>
        <Button variant="ghost" onClick={() => setFiling(!filing)}>
          {t("New issue")}
        </Button>
      </form>
      {filing && (
        <NewTrackerIssue
          tracker={tracker}
          project={project}
          done={(id) => {
            setFiling(false);
            if (id) setShown(id);
            void list.refetch();
          }}
        />
      )}
      {list.isError && (
        <p role="alert" className="text-sm whitespace-pre-wrap text-danger">
          {String(list.error)}
        </p>
      )}
      {list.data?.length === 0 && <p className="text-sm text-secondary">{t("No open issues match.")}</p>}
      <div className="flex min-h-0 flex-1 gap-4">
        <nav aria-label={t("List")} className="flex w-[420px] flex-none flex-col gap-0.5 overflow-y-auto">
          {rows.map((row) => (
            <button
              key={row.id}
              aria-current={shown === row.id ? "true" : undefined}
              onClick={() => setShown(row.id)}
              className="flex flex-col gap-0.5 rounded-control px-2 py-1.5 text-left transition-colors [--focus-outline-offset:-2px] hover:bg-hover aria-current:bg-selected"
            >
              <span className="flex items-baseline gap-2 text-sm">
                <span className="text-xs text-secondary">{row.id}</span>
                <span className="flex-1 truncate">{row.title}</span>
              </span>
              <span className="truncate text-xs text-secondary">
                {[row.state, row.assignee, row.labels.join(", ")].filter(Boolean).join(" · ")}
              </span>
            </button>
          ))}
        </nav>
        {shown && <TrackerDetail key={shown} session={session} tracker={tracker} id={shown} listKey={key} />}
      </div>
    </div>
  );
}

function NewTrackerIssue({
  tracker,
  project,
  done,
}: {
  tracker: Tracker;
  project: string;
  done: (id?: string) => void;
}) {
  const t = useTranslation();
  const [title, setTitle] = useState("");
  const [body, setBody] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const file = async () => {
    setBusy(true);
    try {
      const made = await forgeTracker<{ identifier?: string; key?: string }>(
        request.create(tracker, project, title, body),
      );
      done(made?.identifier ?? made?.key);
    } catch (failure) {
      setError(String(failure));
    }
    setBusy(false);
  };
  return (
    <div
      role="group"
      aria-label={t("New issue")}
      data-unsaved={title || body ? true : undefined}
      className="flex flex-col gap-2 rounded-panel border border-border bg-surface p-3"
    >
      <Input label={t("Issue title")} value={title} onChange={(event) => setTitle(event.target.value)} />
      <Textarea
        label={t("Issue description")}
        rows={5}
        value={body}
        onChange={(event) => setBody(event.target.value)}
      />
      {error && (
        <p role="alert" className="text-sm whitespace-pre-wrap text-danger">
          {error}
        </p>
      )}
      <span className="flex gap-2">
        <Button variant="secondary" disabled={busy || !title.trim()} onClick={() => void file()}>
          {t("File issue")}
        </Button>
        <Button variant="ghost" onClick={() => done()}>
          {t("Cancel")}
        </Button>
      </span>
    </div>
  );
}

function TrackerDetail({
  session,
  tracker,
  id,
  listKey,
}: {
  session: string;
  tracker: Tracker;
  id: string;
  listKey: string[];
}) {
  const t = useTranslation();
  const client = useQueryClient();
  const key = ["forge-tracker-issue", tracker.type, nameOf(tracker), id];
  const read = useQuery({ queryKey: key, queryFn: () => forgeTracker(request.read(tracker, id)) });
  const states = useQuery({
    queryKey: [...key, "states"],
    queryFn: () => forgeTracker<{ id: string; name: string }[]>(request.states(tracker, id)),
  });
  const [text, setText] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const send = async (what: ForgeTrackerRequest, after?: () => void) => {
    setBusy(true);
    try {
      await forgeTracker(what);
      setError("");
      after?.();
      await Promise.all([client.invalidateQueries({ queryKey: key }), client.invalidateQueries({ queryKey: listKey })]);
    } catch (failure) {
      setError(String(failure));
    }
    setBusy(false);
  };
  if (read.isError) return <p className="flex-1 text-sm whitespace-pre-wrap text-danger">{String(read.error)}</p>;
  if (!read.data) return <div className="flex-1" />;
  const issue = trackerIssue(tracker, read.data);
  const comment = (internal: boolean) => () =>
    void send(request.comment(tracker, id, text, internal), () => setText(""));
  return (
    <article
      aria-label={id}
      data-unsaved={text ? true : undefined}
      className="flex min-h-0 min-w-0 flex-1 flex-col gap-3 overflow-y-auto"
    >
      <header className="flex flex-wrap items-center gap-2">
        <span className="text-secondary">{id}</span>
        <h2 className="min-w-0 flex-1 truncate text-lg font-semibold">{issue.title}</h2>
        <Pick
          label={tracker.type === "linear" ? "State" : "Transition"}
          value=""
          options={[
            ["", issue.state || "Move to…"],
            ...(states.data ?? []).map((state): [string, string] => [state.id, state.name]),
          ]}
          onChange={(to) => to && void send(request.move(tracker, id, to))}
        />
        {isWeb(issue.url) && (
          <Button variant="ghost" onClick={() => void openLink(session, issue.url)}>
            {tracker.type === "linear" ? t("Open in Linear") : t("Open in Jira")}
          </Button>
        )}
      </header>
      <p className="text-xs text-secondary">
        {[issue.assignee && `Assigned to ${issue.assignee}`, issue.labels.join(", ")].filter(Boolean).join(" · ")}
      </p>
      <Body session={session} text={issue.body} />
      <ul aria-label={t("Comments")} className="flex flex-col gap-2">
        {issue.comments.map((each, at) => (
          <li key={at} className="flex flex-col gap-1 rounded-panel border border-border bg-surface px-3 py-2">
            <span className="text-xs text-secondary">{each.author}</span>
            <p className="text-sm whitespace-pre-wrap">{each.body}</p>
          </li>
        ))}
      </ul>
      {error && (
        <p role="alert" className="text-sm whitespace-pre-wrap text-danger">
          {error}
        </p>
      )}
      <Textarea label={t("Comment")} rows={3} value={text} onChange={(event) => setText(event.target.value)} />
      <span className="flex gap-2">
        {tracker.type === "linear" ? (
          <Button variant="secondary" disabled={busy || !text.trim()} onClick={comment(false)}>
            {t("Comment")}
          </Button>
        ) : (
          <>
            <Button variant="secondary" disabled={busy || !text.trim()} onClick={comment(true)}>
              Internal note
            </Button>
            <Button variant="secondary" disabled={busy || !text.trim()} onClick={comment(false)}>
              Reply to customer
            </Button>
          </>
        )}
      </span>
    </article>
  );
}

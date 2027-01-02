// Linear and Jira issues beside the host's own (T3-131): the group of one tracker in the list, one issue with its
// comments, a comment, a state change and a new issue. Rust holds the keys and talks to the two services; the page never sees
// a token. A Jira Service Management comment says which of the two it is: an internal note or a reply to the customer.
import { Button } from "@rokartur/ui/button";
import { Input } from "@rokartur/ui/input";
import { Textarea } from "@rokartur/ui/textarea";
import { useQueries, useQuery, useQueryClient } from "@tanstack/react-query";
import { Fragment, useState } from "react";
import { forgeTracker, type ForgeSettings, type ForgeTrackerRequest } from "./forge-ipc";
import type { Filters } from "./forge-list-model";
import { isWeb } from "./forge-model";
import { moment } from "./forge-panel-model";
import { Body, Pick } from "./forge-parts";
import { useIssueDraft, usePrivateTo, useReviewDraft } from "./forge-drafts";
import { Faces, GroupHead, Labels, Line, ListRow } from "./forge-row";
import { Icon } from "./icon";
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
  /** Milliseconds since 1970 of its last change. */
  updated: number;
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
  updatedAt?: string;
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
    updated?: string;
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
      updated: moment(issue.updatedAt),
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
    updated: moment(fields.updated),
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

export const trackerKey = (tracker: Tracker) => `${tracker.type}-${nameOf(tracker)}`;
export const trackerName = (tracker: Tracker) => (tracker.type === "linear" ? "Linear" : "Jira");

/** The trackers of the settings with the projects each is bound to. */
export function trackersOf(settings: ForgeSettings | undefined): { tracker: Tracker; projects: string[] }[] {
  if (!settings) return [];
  const bound = (projects: Record<string, string[]>) => Object.keys(projects).filter((path) => projects[path]!.length);
  return [
    ...settings.linear.map((linear) => ({
      tracker: { type: "linear", account: linear.name } as const,
      projects: bound(linear.teams),
    })),
    ...settings.jira.map((jira) => ({
      tracker: { type: "jira", site: jira.site } as const,
      projects: bound(jira.projects),
    })),
  ];
}

/** The open issues of one tracker under its head: neither service is asked for those that are done. */
export function TrackerGroup({
  tracker,
  projects,
  filters,
  asked,
  shown,
  open,
}: {
  tracker: Tracker;
  projects: string[];
  filters: Filters;
  asked: string;
  shown?: string;
  open: (id: string) => void;
}) {
  const t = useTranslation();
  const lists = useQueries({
    queries: projects.map((project) => ({
      queryKey: ["forge-tracker", tracker.type, nameOf(tracker), project, asked],
      queryFn: () => forgeTracker<unknown[]>(request.list(tracker, project, asked)),
      staleTime: 60_000,
      retry: false,
    })),
  });
  const read = new Map<string, TrackerIssue>();
  for (const list of lists)
    for (const raw of list.data ?? []) {
      const issue = trackerIssue(tracker, raw);
      read.set(issue.id, issue);
    }
  const words = asked === filters.text.trim() ? "" : filters.text.trim().toLowerCase();
  const rows = [...read.values()]
    .filter(
      (issue) =>
        `${issue.id} ${issue.title}`.toLowerCase().includes(words) &&
        (!filters.assignee || issue.assignee === filters.assignee) &&
        filters.labels.every((label) => issue.labels.includes(label)),
    )
    .sort((a, b) => (filters.sort === "title" ? a.title.localeCompare(b.title) : b.updated - a.updated));
  const name = trackerName(tracker);
  const failed = lists.find((list) => list.isError);
  const pending = lists.some((list) => list.isPending);
  const count = projects.length;
  const scope = count === 1 ? t("1 project") : t("{count} projects", { count });
  return (
    <section aria-label={`${name} ${nameOf(tracker)}`}>
      <GroupHead
        icon={<Icon name="circle-dot" className="size-3.5 flex-none" />}
        label={name}
        note={`· ${nameOf(tracker)} · ${scope}`}
      />
      {failed && (
        <p role="alert" className="px-3 py-3 text-sm wrap-anywhere whitespace-pre-wrap text-danger">
          {String(failed.error)}
        </p>
      )}
      {pending && rows.length === 0 && <p className="px-3 py-3 text-sm text-muted">{t("Loading issues")}</p>}
      {!failed && !pending && rows.length === 0 && (
        <p className="px-3 py-3 text-sm text-muted">
          {t(filters.text.trim() ? "Nothing matches that." : "No issues under these filters.")}
        </p>
      )}
      {rows.map((row, at) => (
        <Fragment key={row.id}>
          {at > 0 && <Line />}
          <ListRow
            name={row.id}
            icon="circle-dot"
            tone="text-success"
            number={row.id}
            title={row.title}
            updated={row.updated}
            selected={shown === row.id}
            open={() => open(row.id)}
            end={row.assignee && <Faces logins={[row.assignee]} />}
            meta={
              <>
                <span className="truncate">{row.state}</span>
                <Labels names={row.labels} />
              </>
            }
          />
        </Fragment>
      ))}
    </section>
  );
}

export function NewTrackerIssue({
  session,
  tracker,
  project,
  done,
}: {
  session: string;
  tracker: Tracker;
  project: string;
  done: (id?: string) => void;
}) {
  const t = useTranslation();
  const { draft, change, clear } = useIssueDraft(`${trackerKey(tracker)} ${project}`, usePrivateTo(session));
  const { title, body } = draft;
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const file = async () => {
    setBusy(true);
    try {
      const made = await forgeTracker<{ identifier?: string; key?: string }>(
        request.create(tracker, project, title, body),
      );
      clear();
      done(made?.identifier ?? made?.key);
    } catch (failure) {
      setError(String(failure));
    }
    setBusy(false);
  };
  return (
    <div role="group" aria-label={t("New issue")} className="flex flex-col gap-2 rounded-md border border-border p-2">
      <Input label={t("Issue title")} value={title} onChange={(event) => change({ title: event.target.value })} />
      <Textarea
        label={t("Issue description")}
        rows={5}
        value={body}
        onChange={(event) => change({ body: event.target.value })}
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
        <Button
          variant="ghost"
          onClick={() => {
            clear();
            done();
          }}
        >
          {t("Cancel")}
        </Button>
      </span>
    </div>
  );
}

export function TrackerDetail({ session, tracker, id }: { session: string; tracker: Tracker; id: string }) {
  const t = useTranslation();
  const client = useQueryClient();
  const key = ["forge-tracker-issue", tracker.type, nameOf(tracker), id];
  const read = useQuery({ queryKey: key, queryFn: () => forgeTracker(request.read(tracker, id)) });
  const states = useQuery({
    queryKey: [...key, "states"],
    queryFn: () => forgeTracker<{ id: string; name: string }[]>(request.states(tracker, id)),
  });
  const {
    draft: { text },
    change,
    sent,
  } = useReviewDraft(`${trackerKey(tracker)} ${id}`, usePrivateTo(session));
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const send = async (what: ForgeTrackerRequest, after?: () => void) => {
    setBusy(true);
    try {
      await forgeTracker(what);
      setError("");
      after?.();
      await Promise.all([
        client.invalidateQueries({ queryKey: key }),
        client.invalidateQueries({ queryKey: ["forge-tracker", tracker.type, nameOf(tracker)] }),
      ]);
    } catch (failure) {
      setError(String(failure));
    }
    setBusy(false);
  };
  if (read.isError) return <p className="flex-1 p-4 text-sm whitespace-pre-wrap text-danger">{String(read.error)}</p>;
  if (!read.data) return <div className="flex-1" />;
  const issue = trackerIssue(tracker, read.data);
  const comment = (internal: boolean) => () =>
    void send(request.comment(tracker, id, text, internal), () => sent({ comments: [], text }));
  return (
    <article aria-label={id} className="flex min-h-0 min-w-0 flex-1 flex-col gap-3 overflow-y-auto p-4">
      <header className="flex flex-wrap items-center gap-2">
        <span className="text-secondary">{id}</span>
        <h2 className="min-w-0 flex-1 truncate text-lg font-semibold">{issue.title}</h2>
        <Pick
          label={tracker.type === "linear" ? t("State") : t("Transition")}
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
        {[issue.assignee && t("Assigned to {name}", { name: issue.assignee }), issue.labels.join(", ")]
          .filter(Boolean)
          .join(" · ")}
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
      <Textarea label={t("Comment")} rows={3} value={text} onChange={(event) => change({ text: event.target.value })} />
      <span className="flex gap-2">
        {tracker.type === "linear" ? (
          <Button variant="secondary" disabled={busy || !text.trim()} onClick={comment(false)}>
            {t("Comment|button")}
          </Button>
        ) : (
          <>
            <Button variant="secondary" disabled={busy || !text.trim()} onClick={comment(true)}>
              {t("Internal note")}
            </Button>
            <Button variant="secondary" disabled={busy || !text.trim()} onClick={comment(false)}>
              {t("Reply to customer")}
            </Button>
          </>
        )}
      </span>
    </article>
  );
}

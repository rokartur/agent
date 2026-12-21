// The pull requests and issues page (#509, T3-126…131): the chat session's repository through its host's tool, a list
// beside the one picked. The list filters by state, review status, author and label, groups and sorts, keeps named
// views, and closes several rows at once after a Shift-drag. Linear and Jira issues sit beside the host's own, and the
// session's linked items, with the watch on each pull request, sit above the list.
import { Button } from "@rokartur/ui/button";
import { Input } from "@rokartur/ui/input";
import { Textarea } from "@rokartur/ui/textarea";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useMemo, useRef, useState } from "react";
import { Detail, type PullRequestRef } from "./forge-detail";
import {
  forgeAct,
  forgeIssueCreate,
  forgeIssueTemplates,
  forgeQuery,
  forgeRepo,
  forgeSettings,
  forgeSettingsSave,
  type ForgeKind,
  type ForgeRow,
  type ForgeScope,
  type ForgeView,
} from "./forge-ipc";
import {
  GROUPS,
  dragSelection,
  filterRows,
  groupRows,
  isWeb,
  parseItemUrl,
  sortRows,
  viewOf,
  type Grouping,
  type Sorting,
} from "./forge-model";
import { ForgeLinkedItems } from "./forge-links";
import { ConfirmBar, KindTab, Pick, useConfirmed } from "./forge-parts";
import { TrackerPage, type Tracker } from "./forge-tracker";
import { openLink } from "./ipc";

export type { PullRequestRef } from "./forge-detail";
/** A pull request with the checkout it belongs to: the session's own when `dir` is empty. */
export type WorkOn = PullRequestRef & { dir: string };

type Source = { type: "host" } | Tracker;
const STATES: [string, string][] = [
  ["open", "Open"],
  ["closed", "Closed"],
  ["merged", "Merged"],
  ["all", "All"],
];

export function ForgePage({
  session,
  kind: first,
  close,
  project = "",
  projects = [],
  onWorkOn,
  onExplain,
}: {
  session: string;
  kind: ForgeKind;
  close: () => void;
  /** The session's project, which Linear teams and Jira projects are bound to. */
  project?: string;
  /** Other projects whose pull requests and issues the list can show. */
  projects?: string[];
  onWorkOn?: (pr: WorkOn) => void;
  onExplain?: (pr: WorkOn) => void;
}) {
  const client = useQueryClient();
  const [kind, setKind] = useState(first);
  const [source, setSource] = useState<Source>({ type: "host" });
  const [dir, setDir] = useState("");
  const [text, setText] = useState("");
  const [state, setState] = useState("open");
  const [group, setGroup] = useState("");
  const [author, setAuthor] = useState("");
  const [label, setLabel] = useState("");
  const [grouping, setGrouping] = useState<Grouping>("review");
  const [sorting, setSorting] = useState<Sorting>("updated");
  const [shown, setShown] = useState<number>();
  const [picked, setPicked] = useState<number[]>([]);
  const [filing, setFiling] = useState(false);
  const [viewName, setViewName] = useState("");
  const drag = useRef<number | null>(null);
  const bulk = useConfirmed();
  const scope: ForgeScope = useMemo(() => (dir ? { project: dir } : { session }), [dir, session]);
  const settings = useQuery({ queryKey: ["forge-settings"], queryFn: forgeSettings });
  const repo = useQuery({ queryKey: ["forge-repo", session, dir], queryFn: () => forgeRepo(scope) });
  const list = useQuery({
    queryKey: ["forge", session, kind, dir, state],
    queryFn: () => forgeQuery(scope, kind, { state }),
    enabled: source.type === "host",
  });
  const all = list.data ?? [];
  const prs = kind === "pull_requests";
  const rows = sortRows(
    filterRows(all, { text: parseItemUrl(text) ? "" : text, group: prs ? group : "", author, label }),
    sorting,
  );
  const groups = groupRows(rows, prs ? grouping : "none");
  const order = groups.flatMap((each) => each.rows.map((row) => row.number));
  const pick = (next: ForgeKind) => {
    setKind(next);
    setSource({ type: "host" });
    setShown(undefined);
    setPicked([]);
    setFiling(false);
  };
  const term = repo.data?.term || "pull request";

  // Escape drops the selection; mod+shift+K, or the command behind `ade:forge-copy-number`, copies the open number.
  useEffect(() => {
    const copy = () => {
      if (shown !== undefined) void navigator.clipboard.writeText(`#${shown}`);
    };
    const key = (event: KeyboardEvent) => {
      if (event.key === "Escape") setPicked([]);
      if ((event.metaKey || event.ctrlKey) && event.shiftKey && event.key.toLowerCase() === "k") {
        event.preventDefault();
        copy();
      }
    };
    const up = () => {
      drag.current = null;
    };
    window.addEventListener("keydown", key);
    window.addEventListener("pointerup", up);
    window.addEventListener("ade:forge-copy-number", copy);
    return () => {
      window.removeEventListener("keydown", key);
      window.removeEventListener("pointerup", up);
      window.removeEventListener("ade:forge-copy-number", copy);
    };
  }, [shown]);

  const views = (settings.data?.views ?? []).filter((view) => view.kind === kind);
  const apply = (view: ForgeView) => {
    setState(view.state || "open");
    setText(view.search);
    setAuthor(view.author);
    setLabel(view.label);
    setGroup(GROUPS.includes(view.group) ? view.group : "");
    setGrouping(view.group === "author" || view.group === "none" ? view.group : "review");
    setSorting((["updated", "number", "title"] as const).find((each) => each === view.sort) ?? "updated");
  };
  const saveViews = async (next: ForgeView[]) => {
    if (!settings.data) return;
    client.setQueryData(["forge-settings"], await forgeSettingsSave({ ...settings.data, views: next }));
  };
  const saveView = async () => {
    const view = viewOf(viewName, kind, { text, state, author, label, group }, grouping, sorting);
    if (!view.name) return;
    const others = (settings.data?.views ?? []).filter((each) => !(each.kind === kind && each.name === view.name));
    await saveViews([...others, view]);
    setViewName("");
  };

  // One question for the whole selection: Rust asks for each row, and each row closes with its own token.
  const tokens = useRef(new Map<number, string>());
  const closePicked = () => {
    const numbers = [...picked];
    return bulk.run(
      async (token) => {
        if (!token) {
          tokens.current.clear();
          for (const number of numbers) {
            const asked = await forgeAct(session, kind, number, { type: "close" });
            if (asked.confirm) tokens.current.set(number, asked.confirm.token);
          }
          const many = `${numbers.length} ${prs ? term : "issue"}${numbers.length === 1 ? "" : "s"}`;
          return {
            done: false,
            confirm: { token: "selection", title: `Close ${many}?`, detail: numbers.map((n) => `#${n}`).join(", ") },
            message: "",
          };
        }
        const failed: string[] = [];
        for (const number of numbers) {
          try {
            await forgeAct(session, kind, number, { type: "close" }, tokens.current.get(number));
          } catch (failure) {
            failed.push(`#${number}: ${String(failure)}`);
          }
        }
        if (failed.length > 0) throw new Error(failed.join("\n"));
        return { done: true, confirm: null, message: `Closed ${numbers.length}.` };
      },
      async () => {
        setPicked([]);
        await list.refetch();
      },
    );
  };

  const rowProps = (row: ForgeRow) => ({
    row,
    shown,
    picked: picked.includes(row.number),
    open: (event: React.MouseEvent) => {
      if (event.shiftKey) return;
      if (dir) {
        // Another project's row has no session to read it in: it opens on its host, or starts work on it.
        if (isWeb(row.url)) void openLink(session, row.url);
        return;
      }
      setPicked([]);
      setShown(row.number);
    },
    down: (event: React.PointerEvent) => {
      if (!event.shiftKey || dir) return;
      event.preventDefault();
      drag.current = row.number;
      setPicked([row.number]);
    },
    enter: () => {
      if (drag.current !== null) setPicked(dragSelection(order, drag.current, row.number));
    },
  });
  const withDir = (send?: (pr: WorkOn) => void) => send && ((pr: PullRequestRef) => send({ ...pr, dir }));
  const authors = [...new Set(all.map((row) => row.author))].filter(Boolean).sort();
  const labels = [...new Set(all.flatMap((row) => row.labels))].sort();
  const trackers: Tracker[] = [
    ...(settings.data?.linear ?? []).map((linear): Tracker => ({ type: "linear", account: linear.name })),
    ...(settings.data?.jira ?? []).map((jira): Tracker => ({ type: "jira", site: jira.site })),
  ];
  return (
    <section aria-label="Pull requests and issues" className="flex min-h-0 flex-1 flex-col gap-3 p-4">
      <header className="flex flex-none flex-wrap items-center gap-2">
        <div role="tablist" aria-label="Kind" className="flex gap-1">
          <KindTab
            label="Pull requests"
            selected={source.type === "host" && prs}
            onSelect={() => pick("pull_requests")}
          />
          <KindTab label="Issues" selected={source.type === "host" && !prs} onSelect={() => pick("issues")} />
          {trackers.map((tracker) => (
            <KindTab
              key={sourceKey(tracker)}
              label={tracker.type === "linear" ? `Linear: ${tracker.account}` : `Jira: ${tracker.site}`}
              selected={sourceKey(source) === sourceKey(tracker)}
              onSelect={() => {
                setSource(tracker);
                setShown(undefined);
                setPicked([]);
              }}
            />
          ))}
        </div>
        {source.type === "host" && (
          <>
            {projects.length > 0 && (
              <Pick
                label="Repository"
                value={dir}
                options={[["", "This session"], ...projects.map((path): [string, string] => [path, nameOf(path)])]}
                onChange={(next) => {
                  setDir(next);
                  setShown(undefined);
                  setPicked([]);
                }}
              />
            )}
            <Pick
              label="State"
              value={state}
              options={prs ? STATES : STATES.filter(([each]) => each !== "merged")}
              onChange={setState}
            />
            {prs && (
              <Pick
                label="Review status"
                value={group}
                options={[["", "All review statuses"], ...GROUPS]}
                onChange={setGroup}
              />
            )}
            <Pick label="Author" value={author} options={[["", "All authors"], ...authors]} onChange={setAuthor} />
            <Pick label="Label" value={label} options={[["", "All labels"], ...labels]} onChange={setLabel} />
            {prs && (
              <Pick
                label="Group by"
                value={grouping}
                options={[
                  ["review", "Group by review status"],
                  ["author", "Group by author"],
                  ["none", "No groups"],
                ]}
                onChange={(next) => setGrouping(next as Grouping)}
              />
            )}
            <Pick
              label="Sort by"
              value={sorting}
              options={[
                ["updated", "Recently updated"],
                ["number", "Newest"],
                ["title", "Title"],
              ]}
              onChange={(next) => setSorting(next as Sorting)}
            />
            <form
              className="flex min-w-48 flex-1"
              onSubmit={(event) => {
                event.preventDefault();
                // A pasted link or `#number` opens that item, also one the list does not hold.
                const named = parseItemUrl(text);
                if (!named || dir) return;
                if (/^#?\d+$/.test(text.trim())) named.kind = kind;
                setKind(named.kind);
                setShown(named.number);
                setText("");
              }}
            >
              <Input
                label="Filter"
                placeholder="Filter by title, author or number, or paste a link"
                value={text}
                onChange={(event) => setText(event.target.value)}
                className="flex-1"
              />
            </form>
            {!prs && repo.data?.can.includes("issue_write") && (
              <Button variant="ghost" onClick={() => setFiling(!filing)}>
                New issue
              </Button>
            )}
            <Button variant="ghost" onClick={() => void list.refetch()}>
              Refresh
            </Button>
          </>
        )}
        <Button variant="ghost" onClick={close}>
          Done
        </Button>
      </header>
      {source.type !== "host" ? (
        <TrackerPage key={sourceKey(source)} session={session} tracker={source} project={project} />
      ) : (
        <>
          <div className="flex flex-none flex-wrap items-center gap-2 text-sm">
            {views.length > 0 && (
              <Pick
                label="Saved views"
                value=""
                options={[["", "Saved views"], ...views.map((view) => view.name)]}
                onChange={(name) => {
                  const view = views.find((each) => each.name === name);
                  if (view) apply(view);
                }}
              />
            )}
            <Input
              label="View name"
              placeholder="Name this view"
              value={viewName}
              onChange={(event) => setViewName(event.target.value)}
            />
            <Button variant="ghost" disabled={!viewName.trim() || !settings.data} onClick={() => void saveView()}>
              Save view
            </Button>
            {views.some((view) => view.name === viewName.trim()) && (
              <Button
                variant="ghost"
                onClick={() =>
                  void saveViews(
                    (settings.data?.views ?? []).filter(
                      (view) => !(view.kind === kind && view.name === viewName.trim()),
                    ),
                  )
                }
              >
                Delete view
              </Button>
            )}
            {repo.data?.blocked && <span className="text-warning">{repo.data.blocked}</span>}
            {picked.length > 0 && (
              <span role="group" aria-label="Selection" className="ml-auto flex items-center gap-2">
                {`${picked.length} selected`}
                <Button variant="secondary" disabled={bulk.busy} onClick={() => void closePicked()}>
                  Close selected
                </Button>
                <Button variant="ghost" onClick={() => setPicked([])}>
                  Clear
                </Button>
              </span>
            )}
          </div>
          <ConfirmBar state={bulk} />
          {/* The session's own links, with the watch on each pull request; another repository's rows have none. */}
          {!dir && (
            <ForgeLinkedItems
              session={session}
              open={(next, number) => {
                setKind(next);
                setShown(number);
                setPicked([]);
                setFiling(false);
              }}
            />
          )}
          {filing && (
            <NewIssue
              scope={scope}
              session={session}
              done={() => {
                setFiling(false);
                void list.refetch();
              }}
            />
          )}
          {list.isError && <p className="text-sm whitespace-pre-wrap text-danger">{String(list.error)}</p>}
          {list.data?.length === 0 && shown === undefined ? (
            <p className="text-sm text-secondary">
              {state === "open"
                ? prs
                  ? `No open ${term}s.`
                  : "No open issues."
                : prs
                  ? `No ${term}s in this state.`
                  : "No issues in this state."}{" "}
              They show here once open in this repository.
            </p>
          ) : (
            <div className="flex min-h-0 flex-1 gap-4">
              <nav aria-label="List" className="flex w-[420px] flex-none flex-col gap-0.5 overflow-y-auto">
                {groups.map((each) => (
                  <div key={each.name} className="flex flex-col gap-0.5">
                    {each.name && (
                      <p className="pt-2 pb-1 text-xs font-medium text-secondary">{`${each.name} (${each.rows.length})`}</p>
                    )}
                    {each.rows.map((row) => (
                      <ListRow key={row.number} {...rowProps(row)} />
                    ))}
                  </div>
                ))}
              </nav>
              {shown !== undefined && (
                <Detail
                  key={`${kind}-${shown}`}
                  session={session}
                  kind={kind}
                  number={shown}
                  rows={all}
                  settings={settings.data}
                  open={setShown}
                  onWorkOn={withDir(onWorkOn)}
                  onExplain={withDir(onExplain)}
                />
              )}
            </div>
          )}
        </>
      )}
    </section>
  );
}

const sourceKey = (source: Source) =>
  source.type === "host" ? "host" : `${source.type}-${source.type === "linear" ? source.account : source.site}`;
const nameOf = (path: string) =>
  path
    .replace(/[\\/]+$/, "")
    .split(/[\\/]/)
    .pop() || path;

function ListRow({
  row,
  shown,
  picked,
  open,
  down,
  enter,
}: {
  row: ForgeRow;
  shown: number | undefined;
  picked: boolean;
  open: (event: React.MouseEvent) => void;
  down: (event: React.PointerEvent) => void;
  enter: () => void;
}) {
  const place = row.stack.indexOf(row.number) + 1;
  const facts = row.group
    ? [row.author, row.checks, row.review, row.ready ? "Ready" : "Blocked", `+${row.additions} -${row.deletions}`]
    : [row.author, row.labels.join(", ")];
  return (
    <button
      aria-current={shown === row.number ? "true" : undefined}
      aria-pressed={picked || undefined}
      onClick={open}
      onPointerDown={down}
      onPointerEnter={enter}
      className="flex flex-col gap-0.5 rounded-md px-2 py-1 text-left aria-current:bg-surface-muted aria-pressed:bg-surface-muted aria-pressed:outline aria-pressed:outline-border"
    >
      <span className="flex gap-2 text-sm">
        <span className="text-xs text-secondary">#{row.number}</span>
        <span className="flex-1 truncate">{row.title}</span>
        {row.stack.length > 1 && <span className="text-xs text-secondary">{`${place}/${row.stack.length}`}</span>}
      </span>
      <span className="truncate text-xs text-secondary">{facts.filter(Boolean).join(" · ")}</span>
    </button>
  );
}

/** A new issue on the host, from one of the repository's templates when it has them. */
function NewIssue({ scope, session, done }: { scope: ForgeScope; session: string; done: () => void }) {
  const templates = useQuery({
    queryKey: ["forge-issue-templates", scope],
    queryFn: () => forgeIssueTemplates(scope),
  });
  const [template, setTemplate] = useState("");
  const [title, setTitle] = useState("");
  const [body, setBody] = useState("");
  const [labels, setLabels] = useState<string[]>([]);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [made, setMade] = useState("");
  const file = async () => {
    setBusy(true);
    try {
      const outcome = await forgeIssueCreate(scope, { title, body, labels });
      setError("");
      setMade(outcome.url || outcome.message);
      setTitle("");
      setBody("");
    } catch (failure) {
      setError(String(failure));
    }
    setBusy(false);
  };
  return (
    <div
      role="group"
      aria-label="New issue"
      className="flex flex-none flex-col gap-2 rounded-md border border-border p-2"
    >
      {(templates.data?.length ?? 0) > 0 && (
        <Pick
          label="Template"
          value={template}
          options={[["", "Blank issue"], ...(templates.data ?? []).map((each) => each.name)]}
          onChange={(name) => {
            setTemplate(name);
            const picked = templates.data?.find((each) => each.name === name);
            setTitle(picked?.title ?? "");
            setBody(picked?.body ?? "");
            setLabels(picked?.labels ?? []);
          }}
        />
      )}
      <Input label="Issue title" value={title} onChange={(event) => setTitle(event.target.value)} />
      <Textarea label="Issue description" rows={6} value={body} onChange={(event) => setBody(event.target.value)} />
      {labels.length > 0 && <p className="text-xs text-secondary">{`Labels: ${labels.join(", ")}`}</p>}
      {error && (
        <p role="alert" className="text-sm whitespace-pre-wrap text-danger">
          {error}
        </p>
      )}
      {made && (
        <p role="status" className="text-sm text-secondary">
          {isWeb(made) ? <button onClick={() => void openLink(session, made)}>{`Filed: ${made}`}</button> : made}
        </p>
      )}
      <span className="flex gap-2">
        <Button variant="secondary" disabled={busy || !title.trim()} onClick={() => void file()}>
          File issue
        </Button>
        <Button variant="ghost" onClick={done}>
          {made ? "Close" : "Cancel"}
        </Button>
      </span>
    </div>
  );
}

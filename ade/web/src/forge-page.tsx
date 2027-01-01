// The pull requests and issues page (#509, T3-126…131): the chat session's repository through its host's tool, a list
// beside the one picked. The list filters by state, review status, author and label, groups and sorts, keeps named
// views, and closes several rows at once after a Shift-drag. Linear and Jira issues sit beside the host's own, and the
// session's linked items, with the watch on each pull request, sit above the list.
import { Button } from "@rokartur/ui/button";
import { Input } from "@rokartur/ui/input";
import { Tabs, TabsList, TabsTrigger } from "@rokartur/ui/tabs";
import { cn } from "cn";
import { useHotkey } from "@tanstack/react-hotkeys";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useEffectEvent, useLayoutEffect, useMemo, useRef, useState } from "react";
import { Detail, type PullRequestRef } from "./forge-detail";
import {
  forgeAct,
  linkSession,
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
  forgeOpensInApp,
  groupRows,
  isWeb,
  parseItemUrl,
  sortRows,
  restoreView,
  viewOf,
  type Grouping,
  type Sorting,
} from "./forge-model";
import { ForgeLinkedItems } from "./forge-links";
import { NewIssue } from "./forge-new-issue";
import { ConfirmBar, Pick, useConfirmed } from "./forge-parts";
import type { ForgeItemRef } from "./forge-tab-item";
import { TrackerPage, type Tracker } from "./forge-tracker";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";
import { openLink, projects as loadProjects, sessions, saveDraft, startInWorktree, startSession } from "./ipc";

export type { PullRequestRef } from "./forge-detail";
/** A pull request with the checkout it belongs to: the session's own when `dir` is empty. */
export type WorkOn = PullRequestRef & { dir: string };

type Source = { type: "host" } | Tracker;
/** The least width that has room for the list and an item beside it. */
const BOTH = 860;
/** What Escape closes, or takes back, before the page. */
const HOLDS =
  '[data-takes-escape], [role="menu"], [role="listbox"], [role="alertdialog"], [role="dialog"]:not([data-panels], .page-modal)';
const TYPING = "input, textarea, select, [contenteditable=true]";
/** Whether text is being written that nothing keeps once the page is gone. A review's draft is kept. */
export const isForgeUnsaved = () => !!document.querySelector("[data-forge] [data-unsaved]");
const STATES: [string, string][] = [
  ["open", "Open"],
  ["closed", "Closed"],
  ["merged", "Merged"],
  ["all", "All"],
];

// Reopening reuses the same tab object. Once it leaves the bounded history, its selection can be reclaimed.
// A new tab for the same conversation starts at the list. Never put PR numbers into the saved layout.
const selections = new WeakMap<object, { kind: ForgeKind; number: number }>();

export function ForgePage({
  session,
  kind: first,
  initialNumber,
  historyKey,
  active = true,
  close,
  project = "",
  openSession,
  single = false,
  modal = false,
  handOff,
  onAlone,
}: {
  session: string;
  kind: ForgeKind;
  initialNumber?: number;
  historyKey?: object;
  active?: boolean;
  close: () => void;
  /** The session's project, which Linear teams and Jira projects are bound to. */
  project?: string;
  openSession?: (id: string) => void;
  /** Shows the item alone, opened from elsewhere, and no list. */
  single?: boolean;
  /** It is a modal, which Escape closes. */
  modal?: boolean;
  /** Puts a task for the agent in the session's composer. */
  handOff?: (session: string, text: string) => void;
  /** Hears which item has the page to itself, if one has. */
  onAlone?: (item: ForgeItemRef | undefined) => void;
}) {
  const t = useTranslation();
  const page = useRef<HTMLElement>(null);
  const [narrow, setNarrow] = useState(false);
  useLayoutEffect(() => {
    const measure = () => {
      // A hidden panel has no width and keeps what it shows.
      if (page.current!.clientWidth > 0) setNarrow(page.current!.clientWidth < BOTH);
    };
    measure();
    const seen = new ResizeObserver(measure);
    seen.observe(page.current!);
    return () => seen.disconnect();
  }, []);
  const client = useQueryClient();
  const [restore] = useState(() => historyKey && selections.get(historyKey));
  const [kind, setKind] = useState(restore?.kind ?? first);
  const [source, setSource] = useState<Source>({ type: "host" });
  const [dir, setDir] = useState("");
  const folders = useQuery({ queryKey: ["projects"], queryFn: loadProjects, enabled: !!openSession });
  const threads = useQuery({ queryKey: ["sessions"], queryFn: sessions, enabled: !!openSession });
  const local = (threads.data ?? []).filter((row) => !row.remote_cwd && !row.remote_host && row.project);
  const projects = openSession
    ? [...new Set([...(folders.data ?? []).map((entry) => entry.path), ...local.map((row) => row.project)])].filter(
        (path) => path && path !== project,
      )
    : [];
  const owner = dir ? local.find((row) => row.project === dir)?.id : session;
  const [text, setText] = useState("");
  const [state, setState] = useState("open");
  const [group, setGroup] = useState("");
  const [author, setAuthor] = useState("");
  const [assignee, setAssignee] = useState("");
  const [label, setLabel] = useState("");
  const [grouping, setGrouping] = useState<Grouping>("review");
  const [sorting, setSorting] = useState<Sorting>("updated");
  const [shown, setShown] = useState<number | undefined>(restore?.number ?? initialNumber);
  useEffect(() => {
    if (!historyKey) return;
    if (shown === undefined || source.type !== "host" || dir) selections.delete(historyKey);
    else selections.set(historyKey, { kind, number: shown });
  }, [historyKey, kind, shown, source.type, dir]);
  const alone = shown !== undefined && (single || narrow);
  const tellAlone = useEffectEvent(() => onAlone?.(alone ? { kind, number: shown } : undefined));
  useEffect(() => tellAlone(), [alone, kind, shown]);
  const [picked, setPicked] = useState<number[]>([]);
  const [filing, setFiling] = useState(false);
  const [viewName, setViewName] = useState("");
  const [viewNote, setViewNote] = useState("");
  const [pendingView, setPendingView] = useState<ForgeView>();
  const [saving, setSaving] = useState(false);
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
    filterRows(all, {
      text: parseItemUrl(text) ? "" : text,
      group: prs ? group : "",
      author,
      assignee: prs ? "" : assignee,
      label,
    }),
    sorting,
  );
  const groups = groupRows(rows, prs ? grouping : "none");
  const order = groups.flatMap((each) => each.rows.map((row) => row.number));
  const pick = (next: ForgeKind) => {
    setViewName("");
    setViewNote("");
    setPendingView(undefined);
    setKind(next);
    setSource({ type: "host" });
    setShown(undefined);
    setPicked([]);
    setFiling(false);
  };
  const term = repo.data?.term || "pull request";

  const copyNumber = () => {
    if (shown !== undefined) void navigator.clipboard.writeText(`#${shown}`);
  };
  useHotkey("Mod+Shift+K", copyNumber, {
    enabled: active && shown !== undefined,
    ignoreInputs: false,
    conflictBehavior: "allow",
  });
  const leave = useEffectEvent(() => {
    if (modal && !isForgeUnsaved()) close();
  });
  // Escape drops the selection, or closes the modal when nothing in it takes the key; mod+shift+K, or the command
  // behind `ade:forge-copy-number`, copies the open number.
  useEffect(() => {
    if (!active) return;
    const copy = copyNumber;
    let held = false;
    // Seen before anything in the page hears the key and lets go of what it held.
    const before = () => {
      held = !!document.querySelector(HOLDS);
    };
    const key = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      setPicked([]);
      const typing = event.target instanceof Element && event.target.closest(TYPING);
      if (!held && !typing && !event.repeat && !event.defaultPrevented) leave();
    };
    const up = () => {
      drag.current = null;
    };
    window.addEventListener("keydown", before, true);
    window.addEventListener("keydown", key);
    window.addEventListener("pointerup", up);
    window.addEventListener("ade:forge-copy-number", copy);
    return () => {
      window.removeEventListener("keydown", before, true);
      window.removeEventListener("keydown", key);
      window.removeEventListener("pointerup", up);
      window.removeEventListener("ade:forge-copy-number", copy);
    };
  }, [active, shown]);

  const views = (settings.data?.views ?? []).filter((view) => view.kind === kind);
  const selectedView = views.find((view) => view.name === viewName.trim());
  const apply = (view: ForgeView) => {
    const available = STATES.some(([value]) => value === view.state && (prs || value !== "merged"));
    setState(available ? view.state : "open");
    setViewName(view.name);
    setViewNote("");
    setPicked([]);
    setShown(undefined);
    setPendingView(view);
  };
  // State selects a different server query. Check author and label against the
  // requested list, never the state the user just left or an empty loading page.
  useEffect(() => {
    if (!pendingView || list.isFetching) return;
    setPendingView(undefined);
    if (!list.data) {
      setViewNote("Could not check the saved filters. Refresh the list and choose the view again.");
      return;
    }
    const restored = restoreView(pendingView, list.data);
    if (pendingView.state && pendingView.state !== state) restored.dropped.unshift("state");
    setText(pendingView.search);
    setAuthor(restored.author);
    setAssignee(restored.assignee);
    setLabel(restored.label);
    setGroup(restored.group);
    setGrouping(restored.grouping);
    setSorting(restored.sort);
    setViewNote(restored.dropped.length ? "Skipped unavailable filters: " + restored.dropped.join(", ") + "." : "");
  }, [pendingView, list.data, list.isFetching, state]);
  const saveView = async (remove = false) => {
    if (!settings.data || saving) return;
    const view = viewOf(viewName, kind, { text, state, author, assignee, label, group }, grouping, sorting);
    if (!view.name) return;
    const others = settings.data.views.filter((each) => !(each.kind === kind && each.name === view.name));
    setSaving(true);
    try {
      const updated = await forgeSettingsSave({ ...settings.data, views: remove ? others : [...others, view] });
      client.setQueryData(["forge-settings"], updated);
      setViewName("");
      setViewNote(remove ? t("View deleted.") : selectedView ? t("View updated.") : t("View saved."));
    } catch (error) {
      setViewNote(String(error));
    } finally {
      setSaving(false);
    }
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
      if (!owner || (prs && !forgeOpensInApp(event, settings.data ?? { pr_links_open_in_app: true }))) {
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
  const handoff = useMutation({
    mutationFn: async ({ pr, work }: { pr: WorkOn; work: boolean }) => {
      const target = pr.dir || project;
      if (!target) throw new Error("Open a local project first.");
      if (work && !pr.revision) throw new Error("Reload the pull request to get its head commit.");
      const id = work ? await startInWorktree(target, null, pr.revision, pr.head) : await startSession([], target);
      const text = work
        ? `Work on pull request #${pr.number}: ${pr.title}`
        : `Explain pull request #${pr.number}: ${pr.title}. Summarize the changes and flag risks. Do not edit files.`;
      await saveDraft(id, [text, pr.url, `Branch ${pr.head} into ${pr.base}.`].join("\n"));
      await linkSession(id, "pull_requests", pr.number);
      return id;
    },
    onSuccess: (id) => openSession?.(id),
    onSettled: async () => {
      await Promise.all(["sidebar", "sessions"].map((key) => client.invalidateQueries({ queryKey: [key] })));
    },
  });
  const start = (work: boolean) =>
    openSession && !handoff.isPending
      ? (pr: PullRequestRef) => handoff.mutate({ work, pr: { ...pr, dir } })
      : undefined;
  const authors = [...new Set(all.map((row) => row.author))].filter(Boolean).sort();
  const assignees = [...new Set(all.flatMap((row) => row.assignees))].sort();
  const labels = [...new Set(all.flatMap((row) => row.labels))].sort();
  const trackers: Tracker[] = [
    ...(settings.data?.linear ?? []).map((linear): Tracker => ({ type: "linear", account: linear.name })),
    ...(settings.data?.jira ?? []).map((jira): Tracker => ({ type: "jira", site: jira.site })),
  ];
  const detail = shown !== undefined && owner && (
    <Detail
      key={`${owner}-${kind}-${shown}`}
      session={owner}
      kind={kind}
      number={shown}
      rows={all}
      settings={settings.data}
      open={setShown}
      back={alone ? () => (single ? close() : setShown(undefined)) : undefined}
      onWorkOn={start(true)}
      onExplain={start(false)}
      handOff={handOff && ((text) => handOff(owner, text))}
    />
  );
  const starting = (
    <>
      {handoff.isPending && <p role="status">{t("Preparing the pull request thread…")}</p>}
      {handoff.isError && (
        <p role="alert" className="text-sm text-danger">
          {String(handoff.error)}
        </p>
      )}
    </>
  );
  const ground = { ref: page, "aria-label": t("Pull requests and issues"), "data-forge": true };
  if (alone && detail)
    return (
      <section {...ground} className={cn("flex min-h-0 min-w-0 flex-1 flex-col", !prs && "p-4")}>
        <div className="px-4 not-empty:pt-2">{starting}</div>
        {detail}
      </section>
    );
  return (
    <section {...ground} className="flex min-h-0 min-w-0 flex-1 flex-col gap-3 p-4">
      <header className="flex flex-none flex-col gap-3">
        <div className="flex items-center gap-1">
          <Tabs value={source.type === "host" ? kind : sourceKey(source)} className="flex min-w-0 flex-1">
            <TabsList aria-label={t("Kind")}>
              <TabsTrigger value="pull_requests" onClick={() => pick("pull_requests")}>
                {t("Pull requests")}
              </TabsTrigger>
              <TabsTrigger value="issues" onClick={() => pick("issues")}>
                {t("Issues")}
              </TabsTrigger>
              {trackers.map((tracker) => (
                <TabsTrigger
                  key={sourceKey(tracker)}
                  value={sourceKey(tracker)}
                  onClick={() => {
                    setSource(tracker);
                    setShown(undefined);
                    setPicked([]);
                  }}
                >
                  {tracker.type === "linear" ? `Linear: ${tracker.account}` : `Jira: ${tracker.site}`}
                </TabsTrigger>
              ))}
            </TabsList>
          </Tabs>
          {source.type === "host" && (
            <>
              {!prs && repo.data?.can.includes("issue_write") && (
                <Button variant="ghost" size="sm" onClick={() => setFiling(!filing)}>
                  {t("New issue")}
                </Button>
              )}
              <Button variant="ghost" size="sm" onClick={() => void list.refetch()}>
                {t("Refresh")}
              </Button>
            </>
          )}
          <Button variant="ghost" size="icon-sm" title={t("Done")} aria-label={t("Done")} onClick={close}>
            <Icon name="close" className="size-4" />
          </Button>
        </div>
        {source.type === "host" && (
          <div className="flex flex-wrap items-center gap-2">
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
            {!prs && (
              <Pick
                label={t("Assignee")}
                value={assignee}
                options={[["", "All assignees"], ...assignees]}
                onChange={setAssignee}
              />
            )}
            <Pick label={t("Label")} value={label} options={[["", "All labels"], ...labels]} onChange={setLabel} />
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
                ["updated", t("Recently updated")],
                ["number", "Newest"],
                ["title", t("Title")],
              ]}
              onChange={(next) => setSorting(next as Sorting)}
            />
            <form
              className="min-w-48 flex-1"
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
                label={t("Filter")}
                hideLabel
                placeholder={t("Filter by title, author or number, or paste a link")}
                value={text}
                onChange={(event) => setText(event.target.value)}
                className="w-full"
              />
            </form>
          </div>
        )}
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
              label={t("View name")}
              hideLabel
              className="w-45.5"
              placeholder={t("Name this view")}
              value={viewName}
              onChange={(event) => setViewName(event.target.value)}
            />
            <Button
              variant="ghost"
              disabled={!viewName.trim() || !settings.data || saving || !!pendingView}
              onClick={() => void saveView()}
            >
              {selectedView ? t("Update view") : t("Save view")}
            </Button>
            {selectedView && (
              <Button variant="ghost" disabled={saving || !!pendingView} onClick={() => void saveView(true)}>
                {t("Delete view")}
              </Button>
            )}
            {viewNote && <span role="status">{viewNote}</span>}
            {repo.data?.blocked && <span className="text-warning">{repo.data.blocked}</span>}
            {picked.length > 0 && (
              <span
                role="group"
                aria-label={t("Selection")}
                data-takes-escape
                className="ml-auto flex items-center gap-2"
              >
                {t("{n} selected", { n: picked.length })}
                <Button variant="secondary" disabled={bulk.busy} onClick={() => void closePicked()}>
                  {t("Close selected")}
                </Button>
                <Button variant="ghost" onClick={() => setPicked([])}>
                  {t("Clear")}
                </Button>
              </span>
            )}
          </div>
          <ConfirmBar state={bulk} />
          {starting}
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
              <nav aria-label={t("List")} className="flex w-[420px] flex-none flex-col gap-0.5 overflow-y-auto">
                {groups.map((each) => (
                  <div key={each.name} className="flex flex-col gap-0.5">
                    {each.name && (
                      <p className="px-2 pt-2 pb-1 text-xs font-medium text-muted">{`${each.name} (${each.rows.length})`}</p>
                    )}
                    {each.rows.map((row) => (
                      <ListRow key={row.number} {...rowProps(row)} />
                    ))}
                  </div>
                ))}
              </nav>
              {detail}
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
    : [row.author, row.assignees.join(", "), row.labels.join(", ")];
  return (
    <button
      aria-current={shown === row.number ? "true" : undefined}
      aria-pressed={picked || undefined}
      onClick={open}
      onPointerDown={down}
      onPointerEnter={enter}
      className="flex flex-col gap-0.5 rounded-control px-2 py-1.5 text-left transition-colors [--focus-outline-offset:-2px] hover:bg-hover aria-current:bg-selected aria-pressed:bg-selected aria-pressed:outline aria-pressed:-outline-offset-1 aria-pressed:outline-border"
    >
      <span className="flex items-baseline gap-2 text-sm">
        <span className="text-xs text-secondary">#{row.number}</span>
        <span className="flex-1 truncate">{row.title}</span>
        {row.stack.length > 1 && <span className="text-xs text-secondary">{`${place}/${row.stack.length}`}</span>}
      </span>
      <span className="truncate text-xs text-secondary">{facts.filter(Boolean).join(" · ")}</span>
    </button>
  );
}

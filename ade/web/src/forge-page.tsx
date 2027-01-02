// The pull requests and issues page (#509, T3-126...131): the items of every project in one list, the one picked beside
// it. In a thread's panel the list is the thread's repository, and an item takes the whole panel. The search, the
// filters, the order and the saved views are in forge-toolbar.tsx and forge-views.tsx, the reads in forge-list.ts.
// After T3 Code's PullRequestsPage.tsx, PullRequestsColumn.tsx and IssuesPage.tsx at 146d4b69. Copyright (c) 2026 T3
// Tools Inc. MIT license in public/licenses/t3-code-MIT.txt.
import { Button } from "@rokartur/ui/button";
import { Tabs, TabsList, TabsTrigger } from "@rokartur/ui/tabs";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import {
  Fragment,
  useEffect,
  useEffectEvent,
  useLayoutEffect,
  useRef,
  useState,
  type MouseEvent,
  type PointerEvent,
  type ReactNode,
  type Ref,
} from "react";
import { createPortal } from "react-dom";
import { Detail, type PullRequestRef } from "./forge-detail";
import { forgeAct, forgeSettings, linkSession, type ForgeKind, type ForgeScope } from "./forge-ipc";
import { useForgeList, usePlaces, type Place, type Source } from "./forge-list";
import {
  dragSelection,
  filterCount,
  filterRows,
  groupRows,
  mergeMethod,
  MOST,
  PAGE,
  quickActions,
  sortRows,
  startingFilters,
  type Filters,
  type Listed,
  type Quick,
} from "./forge-list-model";
import { EmptyAction, ListEmpty, ListGhost, PartialFailure } from "./forge-list-states";
import { forgeOpensInApp, isWeb, parseItemUrl } from "./forge-model";
import { NewIssue } from "./forge-new-issue";
import { Listing, NewIssueButton, RowMenu, SideHead } from "./forge-listing";
import { ConfirmBar, useConfirmed } from "./forge-parts";
import { GroupHead, IssueRow, Line, PullRow } from "./forge-row";
import { Side, useSideWidth } from "./forge-side";
import type { ForgeItemRef } from "./forge-tab-item";
import {
  CompactFilter,
  FiltersMenu,
  hostOptions,
  involvementsOf,
  RefreshButton,
  SearchBox,
  SortMenu,
  statesOf,
} from "./forge-toolbar";
import {
  NewTrackerIssue,
  TrackerDetail,
  TrackerGroup,
  trackerKey,
  trackerName,
  trackersOf,
  type Tracker,
} from "./forge-tracker";
import { ViewsMenu } from "./forge-views";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";
import { openLink, projects as loadProjects, sessions, saveDraft, startInWorktree, startSession } from "./ipc";
import { Tool } from "./window-controls";

/** A pull request with the checkout it belongs to: the session's own when `dir` is empty. */
type WorkOn = PullRequestRef & { dir: string };

type Shown =
  | {
      type: "item";
      /** Its own: a pull request an issue names shows beside the list of issues. */
      kind: ForgeKind;
      place: string;
      /** The session it is worked on through; empty when no session works in its project. */
      owner: string;
      scope: ForgeScope;
      dir: string;
      number: number;
    }
  | { type: "tracker"; tracker: Tracker; id: string };
/** The form of a new issue, while it is open, and where it files it. */
type Filing = { type: "item"; place: Place } | { type: "tracker"; tracker: Tracker; project: string };
/** The least width that has room for the list and an item beside it. */
const BOTH = 860;
/** What Escape closes, or takes back, before the page. */
const HOLDS =
  '[data-takes-escape], [role="menu"], [role="listbox"], [role="alertdialog"], [role="dialog"]:not([data-panels], .page-modal)';
const TYPING = "input, textarea, select, [contenteditable=true]";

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
  titleBar,
  handOff,
  addProject,
  onAlone,
}: {
  /** The session in front; empty when none is. */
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
  /** Set when it is the window's whole page: where its name and the controls of a scrolled list go. Escape leaves it. */
  titleBar?: HTMLElement | null;
  /** Puts a task for the agent in the session's composer. */
  handOff?: (session: string, text: string) => void;
  addProject?: () => void;
  /** Hears which item has the page to itself, if one has. */
  onAlone?: (item: ForgeItemRef | undefined) => void;
}) {
  const t = useTranslation();
  const whole = titleBar !== undefined;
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
  const prs = kind === "pull_requests";
  const [filters, setFilters] = useState(() => startingFilters(kind));
  /** The search the hosts were asked for. */
  const [asked, setAsked] = useState("");
  const [limit, setLimit] = useState(PAGE);
  const [shown, setShown] = useState<Shown | undefined>(() => {
    const number = restore?.number ?? initialNumber;
    if (number === undefined) return undefined;
    const scope = session ? { session } : { project };
    return {
      type: "item",
      kind,
      place: whole && project ? project : session,
      owner: session,
      scope,
      dir: project,
      number,
    };
  });
  /** What the panel showed last, for the button that opens it again. */
  const [last, setLast] = useState(shown);
  if (shown && shown !== last) setLast(shown);
  const [maximized, setMaximized] = useState(false);
  const [picked, setPicked] = useState<string[]>([]);
  const [filing, setFiling] = useState<Filing>();
  const drag = useRef<string | null>(null);
  const acting = useConfirmed();
  const width = useSideWidth();

  const change = (next: Partial<Filters>) => {
    setPicked([]);
    setLimit(PAGE);
    setFilters((now) => ({ ...now, ...next }));
    if (next.text !== undefined && !next.text.trim()) setAsked("");
  };
  const show = (next: Shown | undefined) => {
    setPicked([]);
    setShown(next);
    if (!next) setMaximized(false);
  };
  const turnTo = (next: ForgeKind) => {
    setKind(next);
    setFilters(startingFilters(next));
    setAsked("");
    setFiling(undefined);
    show(undefined);
  };

  const settings = useQuery({ queryKey: ["forge-settings"], queryFn: forgeSettings });
  const folders = useQuery({ queryKey: ["projects"], queryFn: loadProjects });
  const threads = useQuery({ queryKey: ["sessions"], queryFn: sessions });
  const local = (threads.data ?? []).filter((row) => !row.remote_cwd && !row.remote_host && row.project);
  const names = new Map((folders.data ?? []).map((entry) => [entry.path, entry.name]));
  const here: Source = { id: session, dir: project, name: nameOf(project), scope: { session }, owner: session };
  const isLocal = !!project && local.some((row) => row.id === session);
  const paths = new Set([...(isLocal ? [project] : []), ...names.keys(), ...local.map((row) => row.project)]);
  const every = [...paths].map((dir): Source => ({
    id: dir,
    dir,
    name: names.get(dir) || nameOf(dir),
    scope: { project: dir },
    owner: dir === project && isLocal ? session : local.find((row) => row.project === dir)?.id,
  }));
  const starting = whole && (folders.isPending || threads.isPending);
  let sources: Source[] = [];
  if (whole && !starting) sources = session && !isLocal ? [here, ...every] : every;
  if (!whole) sources = [every.find(({ dir }) => dir === filters.project && dir !== project) ?? here];
  const { places, reason, pending: finding } = usePlaces(sources);
  const chosen = places.filter(
    ({ dir, repo }) =>
      (!whole || !filters.project || dir === filters.project) && (!filters.host || repo.remote!.host === filters.host),
  );
  const list = useForgeList(kind, chosen, filters, asked, limit);
  const pending = starting || finding || list.pending;
  const answered = !!asked && asked === filters.text.trim();
  const kept = sortRows(filterRows(list.rows, filters, answered), filters.sort, filters.text);
  const groups = prs ? groupRows(kept, filters) : [];
  const order = (prs ? groups.flatMap((group) => group.rows) : kept).map((row) => row.key);
  const placeOf = new Map(places.map((place) => [place.id, place]));
  const github = places.some(({ repo }) => repo.provider === "github");
  const hosts = hostOptions(places);
  const trackers = prs
    ? []
    : trackersOf(settings.data)
        .map(({ tracker, projects }) => ({
          tracker,
          // One bound to nothing answers for the project in front, or says that it is not bound.
          projects: projects.length && whole ? projects : [project],
        }))
        .filter(({ projects }) => !filters.project || projects.includes(filters.project));
  const listsTrackers = filters.state !== "closed" && filters.involvement === "all" && !filters.host && !filters.author;

  useEffect(() => {
    if (!historyKey) return;
    if (shown?.type !== "item" || !shown.owner || shown.owner !== session) selections.delete(historyKey);
    else selections.set(historyKey, { kind: shown.kind, number: shown.number });
  }, [historyKey, shown, session]);
  const alone = shown !== undefined && (single || narrow);
  const number = shown?.type === "item" ? shown.number : undefined;
  const shownKind = shown?.type === "item" ? shown.kind : kind;
  const tellAlone = useEffectEvent(() =>
    onAlone?.(alone && number !== undefined ? { kind: shownKind, number } : undefined),
  );
  useEffect(() => tellAlone(), [alone, shownKind, number]);

  const leave = useEffectEvent(() => {
    if (whole) close();
  });
  const copyShown = useEffectEvent(() => {
    if (number !== undefined) void navigator.clipboard.writeText(`#${number}`);
  });
  // Escape drops the selection, or leaves the page when nothing in it takes the key; the command behind
  // `ade:forge-copy-number` copies the open number.
  useEffect(() => {
    if (!active) return;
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
    const copied = () => copyShown();
    window.addEventListener("keydown", before, true);
    window.addEventListener("keydown", key);
    window.addEventListener("pointerup", up);
    window.addEventListener("ade:forge-copy-number", copied);
    return () => {
      window.removeEventListener("keydown", before, true);
      window.removeEventListener("keydown", key);
      window.removeEventListener("pointerup", up);
      window.removeEventListener("ade:forge-copy-number", copied);
    };
  }, [active]);
  const speed = useSpeed(active && prs);

  const showItem = (place: Place, itemKind: ForgeKind, item: number) => {
    const { id, owner = "", dir } = place;
    show({ type: "item", kind: itemKind, place: id, owner, scope: scopeOf(place), dir, number: item });
  };
  const placeAt = (url: string) => places.find(({ repo, slug }) => isIn(url, repo.remote!.host, slug));
  /** Opens a page an item names, when its repository is one the list reads. */
  const openItem = (url: string) => {
    const named = parseItemUrl(url);
    const place = placeAt(url);
    if (!named || !place) return false;
    showItem(place, named.kind, named.number);
    return true;
  };
  /** A link or `#number` in the search opens that item, also one the list does not hold; other words ask the hosts. */
  const submit = (text: string, pasted: boolean) => {
    const named = parseItemUrl(text);
    const bare = /^#?\d+$/.test(text.trim());
    if (named && !(bare && (pasted || chosen.length !== 1))) {
      const place = bare ? chosen[0] : placeAt(text);
      if (place) {
        if (!bare && named.kind !== kind) turnTo(named.kind);
        change({ text: "" });
        return showItem(place, bare ? kind : named.kind, named.number);
      }
    }
    if (!pasted) setAsked(text.trim());
  };
  const browse = (row: Listed) => {
    if (isWeb(row.url)) void openLink(session, row.url);
  };
  const isShown = (row: Listed) =>
    shown?.type === "item" && shown.kind === kind && shown.place === row.place && shown.number === row.number;
  const rowProps = (row: Listed) => {
    const place = placeOf.get(row.place)!;
    return {
      selected: isShown(row),
      picked: picked.includes(row.key),
      open: (event: MouseEvent) => {
        if (event.shiftKey) return;
        if (prs && !forgeOpensInApp(event, settings.data ?? { pr_links_open_in_app: true })) return browse(row);
        showItem(place, kind, row.number);
      },
      press: (event: PointerEvent) => {
        if (!event.shiftKey) return;
        event.preventDefault();
        drag.current = row.key;
        setPicked([row.key]);
      },
      over: () => {
        if (drag.current !== null) setPicked(dragSelection(order, drag.current, row.key));
      },
    };
  };
  const refresh = () => {
    void list.refresh();
    if (!prs) void client.invalidateQueries({ queryKey: ["forge-tracker"] });
  };
  const reread = (id: string) => void client.invalidateQueries({ queryKey: ["forge", id] });

  const quick = (row: Listed, action: Quick) => {
    const place = placeOf.get(row.place)!;
    const method = mergeMethod(settings.data!, place.repo);
    const request = action === "merge" ? ({ type: "merge", method, auto: false } as const) : { type: action };
    // Only a merge cannot be taken back, so only a merge is asked about.
    void acting.run(
      (token) => forgeAct(scopeOf(place), kind, row.number, request, token),
      () => reread(place.id),
      action !== "merge",
    );
  };
  // One question for the whole selection: Rust asks for each row, and each row closes with its own token.
  const tokens = useRef(new Map<string, string>());
  const closePicked = () => {
    const chosenRows = list.rows.filter((row) => picked.includes(row.key));
    const closeOne = (row: Listed, token?: string) =>
      forgeAct(scopeOf(placeOf.get(row.place)!), kind, row.number, { type: "close" }, token);
    const many = chosenRows.length;
    return acting.run(
      async (token) => {
        if (!token) {
          tokens.current.clear();
          for (const row of chosenRows) {
            const question = await closeOne(row);
            if (question.confirm) tokens.current.set(row.key, question.confirm.token);
          }
          const title = prs ? "Close {count} pull requests?" : "Close {count} issues?";
          const detail = chosenRows.map((row) => `#${row.number}`).join(", ");
          return {
            done: false,
            confirm: { token: "selection", title: t(title, { count: many }), detail },
            message: "",
          };
        }
        const failed: string[] = [];
        for (const row of chosenRows) {
          try {
            await closeOne(row, tokens.current.get(row.key));
          } catch (failure) {
            failed.push(`#${row.number}: ${String(failure)}`);
          }
        }
        for (const id of new Set(chosenRows.map((row) => row.place))) reread(id);
        if (failed.length > 0) throw new Error(failed.join("\n"));
        return { done: true, confirm: null, message: t("Closed {count}.", { count: many }) };
      },
      () => setPicked([]),
    );
  };

  const handoff = useMutation({
    mutationFn: async ({ pr, work }: { pr: WorkOn; work: boolean }) => {
      const target = pr.dir || project;
      if (!target) throw new Error(t("Open a local project first."));
      if (work && !pr.revision) throw new Error(t("Reload the pull request to get its head commit."));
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
  const start = (work: boolean, dir: string) =>
    openSession && !handoff.isPending
      ? (pr: PullRequestRef) => handoff.mutate({ work, pr: { ...pr, dir } })
      : undefined;
  const preparing = (
    <>
      {handoff.isPending && <p role="status">{t("Preparing the pull request thread…")}</p>}
      {handoff.isError && (
        <p role="alert" className="text-sm text-danger">
          {String(handoff.error)}
        </p>
      )}
    </>
  );
  let detail: ReactNode = null;
  if (shown?.type === "item") {
    const { place, owner, scope, dir } = shown;
    // Beside the other list's item the way back leads to the list of its own kind.
    const leaveItem = () => (shown.kind === kind ? show(undefined) : turnTo(shown.kind));
    detail = (
      <Detail
        key={`${place}-${shown.kind}-${shown.number}`}
        session={owner}
        scope={scope}
        kind={shown.kind}
        number={shown.number}
        rows={shown.kind === kind ? list.rows.filter((row) => row.place === place) : []}
        settings={settings.data}
        open={(next) => show({ ...shown, number: next })}
        openItem={openItem}
        back={alone ? (single ? close : leaveItem) : undefined}
        onWorkOn={start(true, dir)}
        onExplain={start(false, dir)}
        handOff={owner && handOff ? (text) => handOff(owner, text) : undefined}
        changed={() => reread(place)}
      />
    );
  }
  if (shown?.type === "tracker")
    detail = (
      <>
        {alone && (
          <Button variant="ghost" size="sm" className="mt-2 ml-2 self-start" onClick={() => show(undefined)}>
            <Icon name="arrow-left" className="size-3.5" />
            {t("Back to issues")}
          </Button>
        )}
        <TrackerDetail
          key={trackerKey(shown.tracker) + shown.id}
          session={session}
          tracker={shown.tracker}
          id={shown.id}
        />
      </>
    );

  const targets = prs
    ? []
    : [
        ...chosen
          .filter(({ repo }) => repo.can.includes("issue_write") && !repo.blocked)
          .map((place) => ({ label: place.slug, filing: { type: "item", place } as const })),
        ...trackers.flatMap(({ tracker, projects }) =>
          projects.map((path) => ({
            label: [trackerName(tracker), names.get(path) || nameOf(path)].filter(Boolean).join(" · "),
            filing: { type: "tracker", tracker, project: path } as const,
          })),
        ),
      ];
  const search = (ref: Ref<HTMLInputElement>) => (
    <SearchBox
      ref={ref}
      kind={kind}
      value={filters.text}
      busy={answered && list.fetching}
      change={(text) => change({ text })}
      submit={submit}
    />
  );
  const more = list.fullest >= limit;
  const loadMore = more && limit < MOST && (
    <Button
      variant="secondary"
      size="sm"
      disabled={list.fetching}
      onClick={() => setLimit(Math.min(MOST, limit + PAGE))}
    >
      {t(loadMoreLabel(prs, list.fetching))}
    </Button>
  );
  const heading = t(prs ? "Pull requests" : "Issues");
  const listed = (
    <Listing
      whole={whole}
      titleBar={titleBar}
      speed={speed}
      heading={heading}
      search={search}
      searching={!!filters.text}
      covered={maximized}
      finds={active && whole && !alone}
      scope={
        <>
          <CompactFilter
            label={t("Filter by state")}
            options={statesOf(kind)}
            value={filters.state}
            pick={(state) => change({ state })}
          />
          <CompactFilter
            label={t("Filter by involvement")}
            options={involvementsOf(kind, github)}
            value={filters.involvement}
            pick={(involvement) => change({ involvement })}
          />
        </>
      }
      refresh={<RefreshButton quiet kind={kind} busy={list.fetching} refresh={refresh} />}
      toggle={
        !detail && (
          <Tool
            side="bottom"
            label={t(last ? "Toggle right panel" : prs ? "Select a pull request first" : "Select an issue first")}
            icon="panel-right"
            onClick={last ? () => show(last) : undefined}
          />
        )
      }
      controls={
        <>
          <SortMenu kind={kind} filters={filters} change={change} />
          <FiltersMenu
            kind={kind}
            filters={filters}
            change={change}
            rows={list.rows}
            github={github}
            everyProject={whole ? "All projects" : "This thread"}
            projects={
              whole
                ? places.map((place) => ({
                    dir: place.dir,
                    name: place.name,
                    unavailable: place.repo.blocked || undefined,
                  }))
                : every.filter(({ dir }) => dir !== project)
            }
          />
          <ViewsMenu
            key={kind}
            kind={kind}
            filters={filters}
            apply={(next) => {
              setAsked("");
              change(next);
            }}
          />
          {(hosts.length > 2 || (whole && prs)) && (
            <CompactFilter
              outlined
              label={t("Filter by provider")}
              options={hosts}
              value={filters.host}
              pick={(host) => change({ host })}
            />
          )}
          {targets.length > 0 && <NewIssueButton targets={targets} pick={setFiling} />}
          <RefreshButton kind={kind} busy={list.fetching} refresh={refresh} />
        </>
      }
    >
      {!whole && (
        <Tabs value={prs ? "pull_requests" : "issues"} className="-mt-2">
          <TabsList aria-label={t("Kind")}>
            <TabsTrigger value="pull_requests" onClick={() => turnTo("pull_requests")}>
              {t("Pull requests")}
            </TabsTrigger>
            <TabsTrigger value="issues" onClick={() => turnTo("issues")}>
              {t("Issues")}
            </TabsTrigger>
          </TabsList>
        </Tabs>
      )}
      {(picked.length > 0 || acting.ask || acting.error || acting.message) && (
        <div className="sticky top-2 z-10 flex flex-col gap-2 rounded-control bg-background">
          {picked.length > 0 && !acting.ask && (
            <div
              role="group"
              aria-label={t("Selection")}
              data-takes-escape
              className="flex items-center gap-2 rounded-control border border-border px-3 py-2 text-xs"
            >
              <span className="flex-1">{t("{n} selected", { n: picked.length })}</span>
              <Button variant="secondary" size="sm" disabled={acting.busy} onClick={() => void closePicked()}>
                {t("Close selected")}
              </Button>
              <Button variant="ghost" size="sm" onClick={() => setPicked([])}>
                {t("Clear")}
              </Button>
            </div>
          )}
          <ConfirmBar state={acting} />
        </div>
      )}
      {preparing}
      {filing?.type === "item" && (
        <NewIssue
          scope={filing.place.scope}
          session={session}
          done={() => {
            setFiling(undefined);
            reread(filing.place.id);
          }}
        />
      )}
      {filing?.type === "tracker" && (
        <NewTrackerIssue
          session={session}
          tracker={filing.tracker}
          project={filing.project}
          done={(id) => {
            setFiling(undefined);
            if (id) show({ type: "tracker", tracker: filing.tracker, id });
            void client.invalidateQueries({ queryKey: ["forge-tracker"] });
          }}
        />
      )}
      {rows()}
    </Listing>
  );

  /** The rows, or what stands in their place. */
  function rows() {
    const search = filters.text.trim();
    const failure = list.failed[0];
    if (whole && !starting && every.length === 0 && !session)
      return (
        <ListEmpty
          kind={kind}
          title={t("No projects in this workspace")}
          actions={
            addProject && (
              <EmptyAction variant="primary" icon="plus" onClick={addProject}>
                {t("Add project")}
              </EmptyAction>
            )
          }
        >
          {t(
            prs
              ? "Add a project, and the pull requests from its repository appear here."
              : "Add a project whose remote is on a supported tracker.",
          )}
        </ListEmpty>
      );
    if (!prs && !pending && chosen.length === 0 && trackers.length === 0)
      return (
        <ListEmpty kind={kind} title={t("No trackers to read")}>
          {!whole && reason ? reason : t("Add a project whose remote is on a supported tracker.")}
        </ListEmpty>
      );
    const again = (
      <EmptyAction icon="refresh-cw" spins={list.fetching} disabled={list.fetching} onClick={refresh}>
        {t(list.fetching ? "Checking..." : "Check again")}
      </EmptyAction>
    );
    if (kept.length === 0 && pending) {
      if (answered) return <ListGhost label={t("Searching every host for “{query}”", { query: short(search) })} />;
      return <ListGhost label={t(prs ? "Loading pull requests…" : "Loading issues")} />;
    }
    if (prs && kept.length === 0 && search)
      return (
        <ListEmpty
          kind={kind}
          title={
            failure
              ? t("Could not finish searching for “{query}”", { query: short(search) })
              : t("Nothing matches “{query}”", { query: short(search) })
          }
          actions={
            <>
              {loadMore}
              {!answered && (
                <EmptyAction icon="search" onClick={() => setAsked(search)}>
                  {t("Search the hosts")}
                </EmptyAction>
              )}
              <EmptyAction icon="close" onClick={() => change({ text: "" })}>
                {t("Clear search")}
              </EmptyAction>
              {answered && again}
            </>
          }
        >
          {failure
            ? failure.error
            : t(
                answered
                  ? "The hosts were searched for it. Try fewer words, or search by number, author or branch."
                  : "Only the pull requests loaded so far were searched. Press Enter to search the hosts.",
              )}
        </ListEmpty>
      );
    if (prs && kept.length === 0) {
      const filtered = filterCount(filters) > 0;
      const why = filtered
        ? "Widen the state, involvement or project filter to see more."
        : "Pull requests from every project in this workspace appear here.";
      let title = filtered ? "Nothing under these filters" : "No pull requests";
      if (failure) title = "Could not load pull requests";
      return (
        <ListEmpty
          kind={kind}
          title={t(title)}
          actions={
            <>
              {loadMore}
              {again}
            </>
          }
        >
          {failure?.error ?? (!whole && reason ? reason : t(why))}
        </ListEmpty>
      );
    }
    return (
      <>
        {failure && (
          <PartialFailure
            text={t(
              prs ? "{error} Showing the last pull requests loaded." : "{error} Showing the issues that loaded.",
              { error: failure.error },
            )}
            retry={refresh}
          />
        )}
        <RowMenu rows={list.rows} browse={browse}>
          {prs ? (
            <div className="flex flex-col gap-3">
              {groups.map((group) => (
                <section key={group.key} aria-label={t(group.label || heading)}>
                  {group.label && (
                    <GroupHead
                      icon={<Icon name={group.icon} className="size-3.5 flex-none" />}
                      label={filters.grouping === "author" ? group.label : t(group.label)}
                      count={group.rows.length}
                    />
                  )}
                  {group.rows.map((row, at) => (
                    <Fragment key={row.key}>
                      {at > 0 && <Line />}
                      <PullRow
                        row={row}
                        actions={speed && settings.data ? quickActions(row, placeOf.get(row.place)!.repo) : []}
                        act={(action) => quick(row, action)}
                        busy={acting.busy}
                        {...rowProps(row)}
                      />
                    </Fragment>
                  ))}
                </section>
              ))}
            </div>
          ) : (
            <div className="flex flex-col gap-6">
              {hosts
                .slice(1)
                .filter(({ value }) => chosen.some(({ repo }) => repo.remote!.host === value))
                .map(({ value: host, label, icon }) => {
                  const ids = new Set(chosen.filter(({ repo }) => repo.remote!.host === host).map(({ id }) => id));
                  const own = kept.filter((row) => ids.has(row.place));
                  const count = ids.size;
                  return (
                    <section key={host} aria-label={label}>
                      <GroupHead
                        icon={<Icon name={icon} className="size-3.5 flex-none" />}
                        label={label}
                        note={`· ${host} · ${count === 1 ? t("1 project") : t("{count} projects", { count })}`}
                      />
                      {own.length === 0 && (
                        <p className="px-3 py-3 text-sm text-muted">
                          {t(search ? "Nothing matches that." : "No issues under these filters.")}
                        </p>
                      )}
                      {own.map((row, at) => (
                        <Fragment key={row.key}>
                          {at > 0 && <Line />}
                          <IssueRow row={row} many={count > 1} {...rowProps(row)} />
                        </Fragment>
                      ))}
                    </section>
                  );
                })}
              {listsTrackers &&
                trackers.map(({ tracker, projects }) => (
                  <TrackerGroup
                    key={trackerKey(tracker)}
                    tracker={tracker}
                    projects={filters.project ? [filters.project] : projects}
                    filters={filters}
                    asked={asked}
                    shown={
                      shown?.type === "tracker" && trackerKey(shown.tracker) === trackerKey(tracker)
                        ? shown.id
                        : undefined
                    }
                    open={(id) => show({ type: "tracker", tracker, id })}
                  />
                ))}
            </div>
          )}
        </RowMenu>
        {more && (
          <div className="flex justify-center py-2 text-xs text-muted">
            {loadMore ||
              t(prs ? "Narrow your search to find more pull requests." : "Narrow your search to find more issues.")}
          </div>
        )}
      </>
    );
  }

  const ground = { ref: page, "aria-label": t("Pull requests and issues"), "data-forge": true };
  if (alone)
    return (
      <section {...ground} className="flex min-h-0 min-w-0 flex-1 flex-col">
        {titleBar && createPortal(<h1 className="min-w-0 truncate">{heading}</h1>, titleBar)}
        <div className="px-4 not-empty:pt-2">{preparing}</div>
        {detail}
      </section>
    );
  return (
    <section {...ground} className="relative flex min-h-0 min-w-0 flex-1">
      {listed}
      {detail && (
        <Side
          label={heading}
          head={
            <SideHead
              kind={shownKind}
              name={shown?.type === "tracker" ? shown.id : `#${number}`}
              row={list.rows.find(isShown)}
            />
          }
          width={width}
          maximized={maximized}
          maximize={() => setMaximized(!maximized)}
          close={() => show(undefined)}
        >
          {detail}
        </Side>
      )}
    </section>
  );
}

/** Where an item is read and changed: through a session of its project, or through the project itself. */
const scopeOf = ({ owner, scope }: Place): ForgeScope => (owner ? { session: owner } : scope);
const nameOf = (path: string) =>
  path
    .replace(/[\\/]+$/, "")
    .split(/[\\/]/)
    .pop() || path;
const short = (text: string) => (text.length > 48 ? `${text.slice(0, 48).trimEnd()}…` : text);
const isIn = (url: string, host: string, slug: string) => url.toLowerCase().includes(`${host}/${slug}/`.toLowerCase());
function loadMoreLabel(prs: boolean, loading: boolean) {
  if (loading) return "Loading...";
  return prs ? "Load more pull requests" : "Load more issues";
}

/** Whether Shift is held by itself outside of a field: then the rows show their quick actions. */
function useSpeed(on: boolean) {
  const [held, setHeld] = useState(false);
  useEffect(() => {
    if (!on) return;
    const read = (event: KeyboardEvent) => {
      const typing = event.target instanceof Element && event.target.closest(TYPING);
      setHeld(event.shiftKey && !event.metaKey && !event.ctrlKey && !event.altKey && !typing);
    };
    const drop = () => setHeld(false);
    window.addEventListener("keydown", read);
    window.addEventListener("keyup", read);
    window.addEventListener("blur", drop);
    return () => {
      drop();
      window.removeEventListener("keydown", read);
      window.removeEventListener("keyup", read);
      window.removeEventListener("blur", drop);
    };
  }, [on]);
  return held;
}

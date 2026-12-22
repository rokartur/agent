import { Button } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { SearchField } from "@rokartur/ui/search-field";
import { Tabs, TabsList, TabsTrigger, TabsContent } from "@rokartur/ui/tabs";
import { useHotkey } from "@tanstack/react-hotkeys";
import { useMutation, useQuery } from "@tanstack/react-query";
import { defaultRangeExtractor, useVirtualizer } from "@tanstack/react-virtual";
import { useId, useMemo, useRef, useState, type KeyboardEvent } from "react";
import { waitForStoppedSession } from "./cli-session-stop";
import { cliHosts, cliSessions, openCliSession, stopCliSession, type CliSession, type SessionInfo } from "./ipc";
import { composing } from "./keys";
import { ageLabel } from "./onboarding-model";

const rowHeight = 62;

type Options = {
  mode?: "open" | "resume" | "attach";
  source?: SessionInfo | null;
  close: () => void;
  open: (id: string) => Promise<void>;
};

function sessionHost(source?: SessionInfo | null) {
  const command = source?.command ?? [];
  const flag = command.indexOf("--on");
  const name = flag < 0 ? undefined : command[flag + 1];
  return name && name !== "local" ? name : null;
}

export function CliSessionDialog({ close, open, mode = "open", source }: Options) {
  const current = mode === "open" ? null : (source?.id ?? null);
  const [query, setQuery] = useState("");
  const [host, setHost] = useState<string | null>(() => (current ? sessionHost(source) : null));
  const [discover, setDiscover] = useState(false);
  const [active, setActive] = useState(0);
  const [scope, setScope] = useState("current");
  const [armed, arm] = useState<CliSession | null>(null);
  const list = useRef<HTMLDivElement>(null);
  const listId = useId();
  // Local startup must not enumerate or contact remote machines.
  const hosts = useQuery({ queryKey: ["cli-hosts"], queryFn: cliHosts, enabled: discover, retry: false });
  const sessions = useQuery({
    queryKey: ["cli-sessions", host, current],
    queryFn: () => cliSessions(host, current),
    retry: false,
    refetchOnWindowFocus: false,
    gcTime: 0,
  });
  const pick = useMutation({
    mutationFn: (row: CliSession) => openCliSession(host, row.session),
    onSuccess: open,
  });
  const stop = useMutation({
    retry: false,
    mutationFn: (row: CliSession) => {
      if (!current || !row.pid || !row.running || row.current || mode !== "attach")
        throw new Error("Refresh the list before stopping this session.");
      return stopCliSession(current, host, row.session, row.pid);
    },
    onSuccess: async (_result, row) => {
      setActive(0);
      list.current?.scrollTo(0, 0);
      await waitForStoppedSession(row, async () => (await sessions.refetch({ throwOnError: true })).data ?? []);
    },
  });
  const pending = pick.isPending || stop.isPending;
  const rows = useMemo(() => {
    const terms = query.toLowerCase().trim().split(/\s+/);
    return (sessions.data ?? []).filter((row) => {
      if (mode !== "open" && row.current) return false;
      if (mode === "attach" && !row.running) return false;
      if (
        mode === "resume" &&
        (row.private || !(row.saved ?? !row.running) || (scope === "current" && !row.same_workspace))
      )
        return false;
      const match = [row.title, row.cwd, row.session, row.running ? "running" : "saved", row.busy ? "working" : ""]
        .join(" ")
        .toLowerCase();
      return terms.every((term) => match.includes(term));
    });
  }, [sessions.data, query, mode, scope]);
  const virtual = useVirtualizer({
    count: rows.length,
    getScrollElement: () => list.current,
    getItemKey: (index) => rows[index]!.session,
    estimateSize: () => rowHeight,
    overscan: 5,
    rangeExtractor(range) {
      const visible = defaultRangeExtractor(range);
      if (active < range.startIndex && !visible.includes(active)) visible.unshift(active);
      else if (active > range.endIndex && active < range.count && !visible.includes(active)) visible.push(active);
      return visible;
    },
  });
  const changeActive = (index: number) => {
    if (index !== active) arm(null);
    setActive(index);
  };
  const askToStop = (row: CliSession) => {
    if (!current || mode !== "attach" || !row.running || !row.pid || pending || sessions.isFetching) return;
    if (armed === row) {
      arm(null);
      stop.mutate(row);
    } else arm(row);
  };
  useHotkey(
    "X",
    (event) => {
      if (event.repeat || composing(event) || !list.current?.contains(event.target as Node)) return;
      const target = event.target instanceof Element ? event.target.closest<HTMLElement>("[data-session-index]") : null;
      const row = target && rows[Number(target.dataset.sessionIndex)];
      if (row) askToStop(row);
    },
    { target: list, enabled: mode === "attach" && !pending, ignoreInputs: true, requireReset: true },
  );
  const select = (index: number) => {
    const next = Math.min(Math.max(0, index), Math.max(0, rows.length - 1));
    changeActive(next);
    if (rows.length) virtual.scrollToIndex(next, { align: "auto" });
  };
  const keys = (event: KeyboardEvent) => {
    if (composing(event.nativeEvent) || pending) return;
    if (armed && event.key.toLowerCase() !== "x") arm(null);
    if (
      mode === "resume" &&
      event.key === "Tab" &&
      event.target instanceof HTMLInputElement &&
      host === sessionHost(source) &&
      !event.altKey &&
      !event.ctrlKey &&
      !event.metaKey
    ) {
      event.preventDefault();
      event.stopPropagation();
      if (!event.repeat) {
        setActive(0);
        list.current?.scrollTo(0, 0);
        setScope(scope === "current" ? "all" : "current");
      }
      return;
    }
    if (!rows.length) return;
    if (event.key === "Enter" && event.target instanceof HTMLInputElement) {
      event.preventDefault();
      if (!event.repeat && rows[active]) pick.mutate(rows[active]);
      return;
    }
    const page = Math.max(1, Math.floor((list.current?.clientHeight ?? rowHeight) / rowHeight));
    const delta = ({ ArrowDown: 1, ArrowUp: -1, PageDown: page, PageUp: -page } as Record<string, number>)[event.key];
    if (!delta || (!(event.target instanceof HTMLInputElement) && !list.current?.contains(event.target as Node)))
      return;
    event.preventDefault();
    select(active + delta);
    if (event.target instanceof HTMLButtonElement) {
      const index = Math.max(0, Math.min(rows.length - 1, active + delta));
      requestAnimationFrame(() => document.getElementById(listId + "-" + index)?.focus({ preventScroll: true }));
    }
  };

  const results = (
    <div className="grid gap-3">
      {(pick.isError || sessions.isError || stop.isError) && (
        <p role="alert" className="text-sm break-words text-danger">
          {String(stop.error ?? pick.error ?? sessions.error)}
        </p>
      )}
      <p role="status" className="text-xs text-secondary">
        {stop.isPending
          ? "Stopping session…"
          : armed && rows.includes(armed)
            ? "Pressing x again stops it. Any other key keeps it running."
            : pick.isPending
              ? "Opening session…"
              : sessions.isFetching
                ? "Reading sessions…"
                : sessions.isError
                  ? ""
                  : rows.length
                    ? rows.length + " " + (rows.length === 1 ? "session" : "sessions")
                    : query
                      ? "No matching sessions."
                      : mode === "resume"
                        ? "No saved sessions."
                        : mode === "attach"
                          ? "No other session is running."
                          : "No sessions on this computer."}
      </p>
      <div
        ref={list}
        id={listId}
        role="list"
        aria-label="Available sessions"
        className="overflow-auto"
        style={{ height: "min(42vh, " + rows.length * rowHeight + "px)" }}
      >
        <div className="relative" style={{ height: virtual.getTotalSize() }}>
          {virtual.getVirtualItems().map(({ index, key, start }) => {
            const row = rows[index]!;
            return (
              <div
                key={key}
                role="listitem"
                aria-posinset={index + 1}
                aria-setsize={rows.length}
                data-session-index={index}
                className="absolute inset-x-0 top-0 flex items-center gap-1"
                onBlur={(event) => {
                  if (!event.currentTarget.contains(event.relatedTarget)) arm(null);
                }}
                style={{ height: rowHeight, transform: "translateY(" + start + "px)" }}
              >
                <button
                  type="button"
                  className="grid h-full min-w-0 flex-1 grid-cols-[minmax(0,1fr)_auto] items-center gap-x-3 rounded-md px-2 py-1 text-left hover:bg-surface-muted aria-current:bg-surface-muted focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-accent"
                  id={listId + "-" + index}
                  aria-current={index === active}
                  tabIndex={index === active ? 0 : -1}
                  onFocus={() => changeActive(index)}
                  onPointerMove={() => changeActive(index)}
                  disabled={pending}
                  onClick={() => pick.mutate(row)}
                >
                  <span className="truncate text-sm font-medium">
                    {row.private ? "Private session" : row.title || "Untitled session"}
                  </span>
                  <span className="text-xs text-secondary">
                    {!row.private && row.updated != null && (
                      <time dateTime={new Date(row.updated).toISOString()}>{ageLabel(row.updated, Date.now())} · </time>
                    )}
                    {!row.private && row.turns != null && row.turns + (row.turns === 1 ? " turn · " : " turns · ")}
                    {row.running ? (row.busy ? "Running · working" : "Running") : "Saved"}
                  </span>
                  <span className="col-span-2 truncate text-xs text-secondary" title={row.cwd}>
                    {row.session} · {row.cwd}
                  </span>
                </button>
                {mode === "attach" && !!current && !!row.pid && (
                  <Button
                    size="sm"
                    variant="ghost"
                    disabled={pending || sessions.isFetching}
                    aria-keyshortcuts="X"
                    aria-label={
                      (armed === row ? "Confirm stop " : "Stop ") +
                      (row.private ? "Private session" : row.title || "Untitled session")
                    }
                    onFocus={() => changeActive(index)}
                    onClick={() => askToStop(row)}
                  >
                    {armed === row ? "Confirm stop" : "Stop"}
                  </Button>
                )}
              </div>
            );
          })}
        </div>
      </div>
    </div>
  );

  return (
    <Dialog
      open
      onOpenChange={(shown) => {
        if (!shown && !pending) close();
      }}
    >
      <DialogPopup className="w-[36rem] max-w-[94vw]">
        <DialogHeader title="Agent CLI sessions" />
        <DialogBody>
          <div className="grid gap-3" onKeyDown={keys}>
            <div className="flex items-center gap-2">
              {discover ? (
                <select
                  aria-label="Session host"
                  className="min-w-0 flex-1 truncate rounded-md border border-border bg-background px-2 py-1 text-sm"
                  disabled={pending}
                  value={host ?? ""}
                  onChange={(event) => {
                    setHost(event.target.value || null);
                    setQuery("");
                    setActive(0);
                    setScope(event.target.value === (sessionHost(source) ?? "") ? "current" : "all");
                    arm(null);
                    stop.reset();
                    pick.reset();
                  }}
                >
                  <option value="">This computer</option>
                  {host && !hosts.data?.some(([name]) => name === host) && <option value={host}>{host}</option>}
                  {hosts.data?.map(([name, online]) => (
                    <option key={name} value={name}>
                      {name}
                      {online ? "" : " (offline)"}
                    </option>
                  ))}
                </select>
              ) : (
                <Button size="sm" variant="secondary" disabled={pending} onClick={() => setDiscover(true)}>
                  {host || "Choose a remote host"}
                </Button>
              )}
              <Button
                size="sm"
                variant="ghost"
                disabled={sessions.isFetching || pending}
                onClick={() => {
                  pick.reset();
                  stop.reset();
                  arm(null);
                  select(0);
                  void sessions.refetch();
                  if (discover) void hosts.refetch();
                }}
              >
                Refresh
              </Button>
            </div>
            {hosts.isError && (
              <p role="alert" className="text-sm text-danger">
                {String(hosts.error)}
              </p>
            )}
            {discover && hosts.data?.length === 0 && (
              <p className="text-xs text-secondary">No remote hosts configured. Add a host with /env in Agent CLI.</p>
            )}
            <SearchField
              label="Search CLI sessions"
              hideLabel
              autoFocus
              value={query}
              disabled={pending}
              aria-controls={listId}
              onValueChange={(value) => {
                setQuery(value);
                setActive(0);
                arm(null);
                list.current?.scrollTo(0, 0);
              }}
              placeholder="Search title, folder or ID"
            />
            {mode === "resume" ? (
              <Tabs
                value={scope}
                onValueChange={(next) => {
                  setActive(0);
                  list.current?.scrollTo(0, 0);
                  setScope(next);
                }}
              >
                <TabsList aria-label="Session scope">
                  <TabsTrigger
                    value="current"
                    className="text-secondary"
                    disabled={pending || host !== sessionHost(source)}
                  >
                    Current workspace
                  </TabsTrigger>
                  <TabsTrigger value="all" className="text-secondary" disabled={pending}>
                    All workspaces
                  </TabsTrigger>
                </TabsList>
                <TabsContent value={scope}>{results}</TabsContent>
              </Tabs>
            ) : (
              results
            )}
          </div>
        </DialogBody>
      </DialogPopup>
    </Dialog>
  );
}

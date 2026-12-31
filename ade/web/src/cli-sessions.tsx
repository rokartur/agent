import { Button } from "@rokartur/ui/button";
import { Checkbox } from "@rokartur/ui/checkbox";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { Input } from "@rokartur/ui/input";
import { SearchField } from "@rokartur/ui/search-field";
import { Tabs, TabsList, TabsTrigger, TabsContent } from "@rokartur/ui/tabs";
import { useHotkey } from "@tanstack/react-hotkeys";
import { useMutation, useQuery } from "@tanstack/react-query";
import { defaultRangeExtractor, useVirtualizer } from "@tanstack/react-virtual";
import { useId, useMemo, useRef, useState, type KeyboardEvent } from "react";
import { ChoiceSelect } from "./choice-select";
import { waitForStoppedSession } from "./cli-session-stop";
import {
  cliHosts,
  cliSessions,
  openCliSession,
  sessionAction,
  stopCliSession,
  type CliSession,
  type SessionInfo,
} from "./ipc";
import { Icon } from "./icon";
import { composing } from "./keys";
import { isMac } from "./browser-keys";
import { useTranslation } from "./internationalization";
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
  const t = useTranslation();
  const current = mode === "open" ? null : (source?.id ?? null);
  const [query, setQuery] = useState("");
  const [host, setHost] = useState<string | null>(() => (current ? sessionHost(source) : null));
  const [discover, setDiscover] = useState(false);
  const [active, setActive] = useState(0);
  const [scope, setScope] = useState("current");
  const [armed, arm] = useState<CliSession | null>(null);
  const [branchOnly, setBranchOnly] = useState(false);
  const [previewing, setPreviewing] = useState(false);
  const [renaming, setRenaming] = useState<{ session: string; name: string } | null>(null);
  const [deleting, askToDelete] = useState<string | null>(null);
  const list = useRef<HTMLDivElement>(null);
  const search = useRef<HTMLInputElement>(null);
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
  // The attached agent reads the branches and the messages and changes the files: they are on its own disk. An older
  // agent refuses these, and the list then only opens sessions.
  const own = mode === "resume" && current !== null && host === sessionHost(source);
  const saved = useQuery({
    queryKey: ["cli-sessions", host, current, "saved"],
    queryFn: async () => {
      const rows = (await sessionAction(current!, "command", "/resume --sessions")).saved_sessions;
      if (!rows) throw new Error("The agent did not return its sessions.");
      return { branch: rows[0]?.branch ?? "", branches: new Map(rows.map((row) => [row.session, row.branch])) };
    },
    enabled: own,
    retry: false,
    refetchOnWindowFocus: false,
    gcTime: 0,
  });
  const manage = own && !!saved.data;
  const branch = manage ? saved.data!.branch : "";
  const change = useMutation({
    retry: false,
    mutationFn: (command: string) => sessionAction(current!, "command", "/resume " + command),
    onSuccess: () => Promise.all([sessions.refetch(), saved.refetch()]),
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
  const pending = pick.isPending || stop.isPending || change.isPending;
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
      const on = manage ? (saved.data!.branches.get(row.session) ?? "") : "";
      if (branchOnly && branch && on !== branch) return false;
      const match = [row.title, on, row.cwd, row.session, row.running ? "running" : "saved", row.busy ? "working" : ""]
        .join(" ")
        .toLowerCase();
      return terms.every((term) => match.includes(term));
    });
  }, [sessions.data, query, mode, scope, manage, saved.data, branch, branchOnly]);
  const chosen = manage ? rows[active] : undefined;
  const preview = useQuery({
    queryKey: ["cli-sessions", host, current, "preview", chosen?.session],
    queryFn: async () =>
      (await sessionAction(current!, "command", "/resume --preview " + chosen!.session)).saved_sessions?.[0]
        ?.messages ?? [],
    enabled: previewing && !!chosen,
    retry: false,
    refetchOnWindowFocus: false,
    gcTime: 0,
  });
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
    if (index !== active) {
      arm(null);
      askToDelete(null);
      if (renaming) setRenaming(null);
    }
    setActive(index);
  };
  const restart = () => {
    setActive(0);
    askToDelete(null);
    list.current?.scrollTo(0, 0);
  };
  const rename = () =>
    chosen && setRenaming({ session: chosen.session, name: chosen.title === "Untitled session" ? "" : chosen.title });
  const remove = () => {
    if (!chosen) return;
    if (deleting !== chosen.session) return askToDelete(chosen.session);
    askToDelete(null);
    change.mutate("--delete " + chosen.session, {
      onSuccess: () => setActive((at) => Math.max(0, Math.min(at, rows.length - 2))),
    });
  };
  /** The keys of the terminal's panel. True when the key was one of them. */
  const manageKey = (event: KeyboardEvent) => {
    if (!manage || event.altKey || event.metaKey || event.shiftKey) return false;
    const letter = event.key.toLowerCase();
    if (deleting) {
      // Only a clear yes deletes; any other key keeps the session and does nothing else.
      if (event.key === "Escape") return false;
      if (["Control", "Shift", "Alt", "Meta"].includes(event.key)) return true;
      if (event.key === "Enter" || letter === "d") {
        if (!event.repeat) remove();
      } else askToDelete(null);
      return true;
    }
    if (event.key === " " && !event.ctrlKey && event.target === search.current && !query) {
      if (!event.repeat) setPreviewing((shown) => !shown);
      return true;
    }
    // Outside macOS Ctrl+A selects the typed search, as in every other field.
    if (!event.ctrlKey || !"abprd".includes(letter) || (letter === "a" && query && !isMac())) return false;
    if (event.repeat) return true;
    if (letter === "a") {
      restart();
      setScope(scope === "current" ? "all" : "current");
    } else if (letter === "b") {
      if (branch) {
        restart();
        setBranchOnly((only) => !only);
      }
    } else if (letter === "p") setPreviewing((shown) => !shown);
    else if (letter === "r") rename();
    else remove();
    return true;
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
    if (renaming) return;
    if (manageKey(event)) {
      event.preventDefault();
      event.stopPropagation();
      return;
    }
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
      {branch && (
        <Checkbox
          label={"Only " + branch}
          checked={branchOnly}
          disabled={pending}
          onCheckedChange={(only) => {
            restart();
            setBranchOnly(only === true);
          }}
        />
      )}
      {(pick.isError || sessions.isError || stop.isError || change.isError) && (
        <p role="alert" className="text-sm break-words text-danger">
          {String(change.error ?? stop.error ?? pick.error ?? sessions.error)}
        </p>
      )}
      <p role="status" className="text-xs text-secondary">
        {stop.isPending
          ? "Stopping session…"
          : deleting && chosen?.session === deleting
            ? "Press d or Enter to delete it. Any other key keeps it."
            : armed && rows.includes(armed)
              ? "Pressing x again stops it. Any other key keeps it running."
              : pick.isPending
                ? t("Opening session…")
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
                    {row.running ? (row.busy ? "Running · working" : t("Running")) : t("Saved")}
                  </span>
                  <span className="col-span-2 truncate text-xs text-secondary" title={row.cwd}>
                    {row.session} · {row.cwd}
                    {manage && saved.data!.branches.get(row.session) && " · " + saved.data!.branches.get(row.session)}
                  </span>
                </button>
                {manage && index === active && (
                  <span className="flex flex-none items-center">
                    <Button
                      size="sm"
                      variant="ghost"
                      className="size-7 p-0"
                      disabled={pending}
                      title={t("Preview")}
                      aria-label={t("Preview {name}", { name: row.title || "Untitled session" })}
                      aria-pressed={previewing}
                      aria-keyshortcuts="Control+P"
                      onClick={() => setPreviewing(!previewing)}
                    >
                      <Icon name="eye" className="size-4" />
                    </Button>
                    <Button
                      size="sm"
                      variant="ghost"
                      className="size-7 p-0"
                      disabled={pending}
                      title={t("Rename")}
                      aria-label={t("Rename {name}", { name: row.title || "Untitled session" })}
                      aria-keyshortcuts="Control+R"
                      onClick={rename}
                    >
                      <Icon name="pencil" className="size-4" />
                    </Button>
                    <Button
                      size="sm"
                      variant="ghost"
                      className={deleting === row.session ? undefined : "size-7 p-0"}
                      disabled={pending}
                      title="Delete"
                      aria-label={
                        (deleting === row.session ? "Confirm delete " : "Delete ") + (row.title || "Untitled session")
                      }
                      aria-keyshortcuts="Control+D"
                      onClick={remove}
                    >
                      {deleting === row.session ? "Confirm delete" : <Icon name="delete" className="size-4" />}
                    </Button>
                  </span>
                )}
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
                    {armed === row ? "Confirm stop" : t("Stop")}
                  </Button>
                )}
              </div>
            );
          })}
        </div>
      </div>
      {previewing && chosen && (
        <section
          aria-label="Session preview"
          aria-busy={preview.isFetching}
          className="grid max-h-40 gap-1 overflow-auto rounded-md border border-border p-2 text-xs"
        >
          {preview.isError ? (
            <p role="alert" className="text-danger">
              {String(preview.error)}
            </p>
          ) : (
            preview.data?.map(([role, text], index) => (
              <p key={index} className="break-words">
                <span className="text-secondary">{role === "user" ? "You: " : "Agent: "}</span>
                {text}
              </p>
            ))
          )}
          {preview.data?.length === 0 && <p className="text-secondary">No messages to show.</p>}
        </section>
      )}
      {renaming && (
        <form
          className="flex items-end gap-2"
          onSubmit={(event) => {
            event.preventDefault();
            const name = renaming.name.trim();
            setRenaming(null);
            search.current?.focus();
            if (name) change.mutate("--rename " + renaming.session + " " + name);
          }}
        >
          <div className="min-w-0 flex-1">
            <Input
              autoFocus
              label="Session name"
              value={renaming.name}
              onFocus={(event) => event.currentTarget.select()}
              onChange={(event) => setRenaming({ ...renaming, name: event.currentTarget.value })}
            />
          </div>
          <Button size="sm" type="submit" disabled={!renaming.name.trim()}>
            {t("Rename")}
          </Button>
        </form>
      )}
    </div>
  );

  return (
    <Dialog
      open
      onOpenChange={(shown, details) => {
        if (shown || pending) return;
        // Esc takes back the last step first, as in the terminal.
        if (details.reason === "escape-key" && (deleting || renaming || previewing)) {
          if (deleting) askToDelete(null);
          else if (renaming) setRenaming(null);
          else setPreviewing(false);
          search.current?.focus();
          return;
        }
        close();
      }}
    >
      <DialogPopup className="w-[36rem] max-w-[94vw]" initialFocus={() => search.current}>
        <DialogHeader title="Agent CLI sessions" />
        <DialogBody>
          <div className="grid gap-3" onKeyDown={keys} data-saved-sessions={manage ? "" : undefined}>
            <div className="flex items-center gap-2">
              {discover ? (
                <ChoiceSelect
                  small
                  label="Session host"
                  disabled={pending}
                  value={host ?? ""}
                  options={[
                    { value: "", label: t("This computer") },
                    ...(host && !hosts.data?.some(([name]) => name === host) ? [{ value: host, label: host }] : []),
                    ...(hosts.data ?? []).map(([name, online]) => ({
                      value: name,
                      label: name + (online ? "" : " (offline)"),
                    })),
                  ]}
                  onChange={(next) => {
                    setHost(next || null);
                    setQuery("");
                    setActive(0);
                    setScope(next === (sessionHost(source) ?? "") ? "current" : "all");
                    arm(null);
                    stop.reset();
                    pick.reset();
                    change.reset();
                    setPreviewing(false);
                    setRenaming(null);
                    askToDelete(null);
                  }}
                />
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
                  change.reset();
                  arm(null);
                  select(0);
                  if (own) void saved.refetch();
                  void sessions.refetch();
                  if (discover) void hosts.refetch();
                }}
              >
                {t("Refresh")}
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
              ref={search}
              value={query}
              // It keeps the focus while a session is renamed or deleted.
              disabled={pick.isPending || stop.isPending}
              aria-controls={listId}
              onValueChange={(value) => {
                setQuery(value);
                setActive(0);
                arm(null);
                askToDelete(null);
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

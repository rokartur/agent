import { Button } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { Input } from "@rokartur/ui/input";
import { SegmentedControlList, SegmentedControlRoot } from "@rokartur/ui/segmented-control";
import { Tabs, TabsList, TabsTrigger } from "@rokartur/ui/tabs";
import { useVirtualizer } from "@tanstack/react-virtual";
import { type KeyboardEvent, useLayoutEffect, useRef, useState } from "react";
import { useTranslation } from "./internationalization";
import { sessionAction, type SessionReply } from "./ipc";
import { composing } from "./keys";

const tabs = ["Status", "Config", "Usage", "Stats", "Skill Profiles"] as const;
const profiles = "/settings --profiles";
const order = "/settings --order ";
const info = "/settings --info ";
const commands = [info + "status", "/settings", info + "day", info + "overview 0", profiles];

export function settingsReady(command: string, reply: SessionReply) {
  return (
    !reply.panel &&
    command.trim() === "/settings" &&
    commands.every((cmd) => cmd === "/settings" || reply.choices.some((item) => item.command === cmd))
  );
}
type Choice = SessionReply["choices"][number];
function profileData(row: Choice) {
  if (!row.command.startsWith(profiles + " ")) return;
  try {
    const values: unknown = JSON.parse(row.command.slice(profiles.length + 1));
    if (Array.isArray(values) && values.length === 3 && values.every((x) => typeof x === "string"))
      return values as [string, string, string];
  } catch {
    return;
  }
}

export function SessionSettings({
  session,
  reply,
  run,
  pending,
  error,
  close,
}: {
  session: string;
  reply: SessionReply;
  run: (command: string) => void;
  pending: boolean;
  error: string;
  close: () => void;
}) {
  const t = useTranslation();
  const [page, setPage] = useState(reply);
  const [tab, setTab] = useState(1);
  const [list, setList] = useState("");
  const [editing, setEditing] = useState("");
  const [naming, setNaming] = useState<string | null>(null);
  const [name, setName] = useState("");
  const [confirm, setConfirm] = useState("");
  const [query, filter] = useState("");
  const [typing, search] = useState(false);
  const [index, select] = useState(0);
  const [period, range] = useState(0);
  const [models, showModels] = useState(false);
  const [focused, focusStats] = useState(false);
  const [message, report] = useState("");
  const [loading, setLoading] = useState(false);
  const lock = useRef(false);
  const body = useRef<HTMLDivElement>(null);
  const field = useRef<HTMLInputElement>(null);
  const scroller = useRef<HTMLDivElement>(null);
  const summary = useRef<HTMLPreElement>(null);
  const busy = loading || pending;
  const config = tab === 1 && !list;
  const searching = config || !!editing;
  const repos = new Map<string, string>();
  if (editing)
    for (const item of page.choices) {
      const data = profileData(item);
      if (data?.[0] === "repo") repos.set(data[2], item.label);
    }
  const direct: Choice[] = [];
  const fuzzy: Choice[] = [];
  const needle = query.toLowerCase();
  // Same stable order as tui/list.rs: literal matches, then non-space subsequences.
  for (const row of page.choices) {
    if (config && commands.includes(row.command)) continue;
    const data = profileData(row);
    if (tab === 4 && (!data || data[0] === "repo")) continue;
    if (!searching || !needle) {
      direct.push(row);
      continue;
    }
    const text = (
      config ? row.label.split(" · ")[0] : data?.[2] + " " + (repos.get(data?.[2] ?? "") ?? "")
    ).toLowerCase();
    if (text.includes(needle)) direct.push(row);
    else {
      let at = 0;
      for (const char of needle) {
        if (!char.trim()) continue;
        at = text.indexOf(char, at);
        if (at === -1) break;
        at += char.length;
      }
      if (at !== -1) fuzzy.push(row);
    }
  }
  const rows = direct.concat(fuzzy);
  const current = rows[index];
  const selected = current && profileData(current)?.[1];
  const virtual = useVirtualizer({
    count: rows.length,
    getScrollElement: () => scroller.current,
    estimateSize: () => 40,
    overscan: 6,
    getItemKey: (i) => rows[i].command,
  });
  useLayoutEffect(() => {
    if (busy) return;
    // Keep repeated arrow presses on the same report control after its data arrives.
    if (body.current?.querySelector("[data-report-options] :focus")) return;
    if (naming !== null) {
      field.current?.focus();
      field.current?.select();
    } else (field.current ?? body.current)?.focus();
  }, [busy, naming, editing, tab, list]);
  useLayoutEffect(() => {
    if (scroller.current && rows.length) virtual.scrollToIndex(index, { align: "auto" });
  }, [index, rows.length, page, virtual]);
  async function load(command: string, done: (reply: SessionReply) => void) {
    if (lock.current || pending) return;
    lock.current = true;
    setLoading(true);
    report("");
    setConfirm("");
    try {
      const next = await sessionAction(session, "command", command);
      setPage(next);
      done(next);
    } catch (e) {
      report(String(e));
    } finally {
      lock.current = false;
      setLoading(false);
    }
  }
  function open(next: number) {
    void load(commands[next], () => {
      setTab(next);
      search(false);
      setList("");
      setEditing("");
      setNaming(null);
      filter("");
      select(0);
      range(0);
      showModels(false);
      focusStats(false);
      if (summary.current) summary.current.scrollTop = 0;
    });
  }
  function showReport(next: number, byModel: boolean) {
    const view = tab === 2 ? (next ? "week" : "day") : (byModel ? "models " : "overview ") + next;
    void load(info + view, () => {
      range(next);
      showModels(byModel);
      if (summary.current) summary.current.scrollTop = 0;
    });
  }
  function profile(action: string, owner: string, value = "") {
    const command = action === "back" ? profiles : profiles + " " + JSON.stringify([action, owner, value]);
    void load(command, (next) => {
      const skills = ["open", "skill", "repo"].includes(action);
      setEditing(skills ? owner : "");
      setNaming(null);
      if (skills) {
        if (action === "open") {
          filter("");
          select(0);
        }
        return;
      }
      const target = action === "create" || action === "rename" ? value.trim().split(/\s+/).join("-") : owner;
      const at = next.choices.findIndex((item) => profileData(item)?.[1] === target);
      select(at < 0 ? Math.max(0, Math.min(index, next.choices.length - 1)) : at);
      filter("");
    });
  }
  function providers(next: string, dir?: string, provider?: string) {
    void load(order + next + (dir ? " " + dir + " " + provider : ""), (result) => {
      setList(next);
      select(
        Math.max(
          0,
          result.choices.findIndex((row) => row.label === provider),
        ),
      );
      filter("");
    });
  }
  function back() {
    if (busy) return;
    if (naming !== null) setNaming(null);
    else if (editing) profile("back", editing);
    else if (list)
      void load("/settings", (next) => {
        setList("");
        select(
          Math.max(
            0,
            next.choices.findIndex((item) => item.command === order + "models"),
          ),
        );
      });
    else if (query) {
      search(false);
      filter("");
      select(0);
    } else close();
  }
  function rename(owner: string) {
    setNaming(owner);
    setName(owner);
    setConfirm("");
  }
  function choose(row: Choice, space = false) {
    if (config) {
      if (row.command === order + "models" && !space) return providers("models");
      const option = row.command.startsWith("/config show ") ? row.command.slice(13) : row.label.split(" · ")[0];
      const cycle =
        space &&
        !["/model", "/context-window", "/voice settings"].includes(row.command) &&
        !["Small model", "Fallback model", "Reviewer model", "Subagent model"].includes(option);
      if (cycle || / · (on|off)$/.test(row.label)) void load("/settings --cycle " + option, () => {});
      else run(row.command);
      return;
    }
    const data = profileData(row);
    if (!data) return;
    const [action, owner, skill] = data;
    if (action === "create") {
      if (!space) rename("");
      return;
    }
    if (action === "open") profile(space ? "toggle" : "open", owner);
    if (action === "skill" && (space || repos.has(skill))) profile(space ? "skill" : "repo", owner, skill);
  }
  async function copy() {
    try {
      await navigator.clipboard.writeText(page.text);
      report("Copied to clipboard.");
    } catch {
      report("Could not write to the clipboard.");
    }
  }
  function onKey(event: KeyboardEvent) {
    if (composing(event.nativeEvent) || event.metaKey || event.altKey) return;
    const key = event.key;
    if (event.ctrlKey) {
      if (key === "s" && summary.current) {
        event.preventDefault();
        void copy();
      }
      return;
    }
    if (key === "Escape") return;
    if (busy) {
      event.preventDefault();
      return;
    }
    if (naming !== null) return;
    const target = event.target as HTMLElement;
    // The range and breakdown controls handle these keys before the surrounding report can scroll or switch tabs.
    if (
      target.closest('[data-report-options], [role="tablist"]') &&
      (key.startsWith("Arrow") || key === "Home" || key === "End")
    )
      return;
    const button = target.closest("button");
    if (button && (key === " " || key === "Enter") && !button.hasAttribute("data-row-index")) return;
    if (confirm && !event.repeat) setConfirm("");
    const up = key === "ArrowUp";
    const left = key === "ArrowLeft";
    const direction = left || (event.shiftKey && key === "Tab") ? -1 : 1;
    if (list && key === "Tab") {
      event.preventDefault();
      providers(list === "models" ? "web" : "models");
      return;
    }
    if (!list && !editing && (key === "Tab" || ((left || key === "ArrowRight") && !typing))) {
      event.preventDefault();
      if (focused && key !== "Tab") showReport(period, !models);
      else open((tab + direction + tabs.length) % tabs.length);
      return;
    }
    if (summary.current) {
      const box = summary.current;
      if (tab === 2 && (key === "d" || key === "w")) showReport(key === "d" ? 0 : 1, false);
      else if (tab === 3 && key === "r") showReport((period + 1) % 3, models);
      else if (tab === 3 && !focused && key === "ArrowDown") focusStats(true);
      else if (focused && up && box.scrollTop === 0) focusStats(false);
      else if (up || key === "ArrowDown" || key === "PageUp" || key === "PageDown")
        box.scrollTop +=
          (up || key === "PageUp" ? -1 : 1) * (key.startsWith("Page") ? Math.max(20, box.clientHeight - 20) : 20);
      else return;
      event.preventDefault();
      return;
    }
    if (up || key === "ArrowDown" || key === "PageDown" || key === "PageUp" || key === "Home" || key === "End") {
      event.preventDefault();
      if (list && event.shiftKey && current && (up || key === "ArrowDown"))
        return providers(list, up ? "up" : "down", current.label);
      if (config && typing) {
        search(false);
        if (key === "ArrowDown") return;
      }
      const jump = Math.max(1, Math.floor((scroller.current?.clientHeight ?? 40) / 40));
      const at =
        key === "Home"
          ? 0
          : key === "End"
            ? rows.length - 1
            : index + (key === "PageUp" || up ? -1 : 1) * (key.startsWith("Page") ? jump : 1);
      select(Math.max(0, Math.min(rows.length - 1, at)));
    } else if (config && key === "/" && !typing) {
      search(true);
      event.preventDefault();
      field.current?.focus();
    } else if (current && (key === "Enter" || key === " ") && !list && !(config && typing && key === " ")) {
      event.preventDefault();
      if (!event.repeat) choose(current, key === " ");
    } else if (tab === 4 && !editing && selected && (key === "r" || key === "d")) {
      event.preventDefault();
      if (event.repeat) return;
      if (key === "r") rename(selected);
      else if (confirm === selected) profile("delete", selected);
      else setConfirm(selected);
    } else if (searching && key.length === 1 && target !== field.current) {
      event.preventDefault();
      field.current?.focus();
      if (config) search(true);
      filter(query + key);
      select(0);
    }
  }
  return (
    <Dialog
      open
      onOpenChange={(shown) => {
        if (!shown) back();
      }}
    >
      <DialogPopup size="xl" initialFocus={() => field.current ?? body.current} onKeyDownCapture={onKey}>
        <DialogHeader
          title="/settings"
          description={
            list
              ? "Provider order"
              : naming !== null
                ? naming
                  ? t("Rename {name}", { name: naming })
                  : "New skill profile"
                : editing
                  ? "Skills in " + editing
                  : t(tabs[tab]!)
          }
        />
        <DialogBody>
          <div
            ref={body}
            tabIndex={-1}
            aria-busy={busy}
            className="flex max-h-[72vh] flex-col gap-2 text-sm outline-none"
          >
            {naming !== null ? (
              <form
                className="flex gap-2"
                onSubmit={(event) => {
                  event.preventDefault();
                  profile(naming ? "rename" : "create", naming, name);
                }}
              >
                <Input
                  ref={field}
                  label="Profile name"
                  value={name}
                  onChange={(event) => setName(event.target.value)}
                />
                <Button disabled={busy || !name.trim()} type="submit">
                  {t("Save")}
                </Button>
                <Button type="button" variant="secondary" onClick={back}>
                  {t("Cancel")}
                </Button>
              </form>
            ) : (
              <>
                {!editing && (
                  <Tabs
                    className="max-w-full self-start"
                    value={list || String(tab)}
                    onValueChange={(value) => (list ? providers(value) : open(Number(value)))}
                  >
                    <TabsList aria-label={list ? "Provider order" : "/settings"}>
                      {(list ? ["Models", "Web search"] : tabs).map((text, i) => (
                        <TabsTrigger key={text} value={list ? (i ? "web" : "models") : String(i)} disabled={busy}>
                          {t(text)}
                        </TabsTrigger>
                      ))}
                    </TabsList>
                  </Tabs>
                )}
                {searching && (
                  <Input
                    ref={field}
                    placeholder={editing ? "Filter skills" : "Filter choices"}
                    label={editing ? "Filter skills" : "Filter choices"}
                    value={query}
                    onClick={() => {
                      if (config) search(true);
                    }}
                    onChange={(event) => {
                      if (config) search(true);
                      filter(event.target.value);
                      select(0);
                    }}
                  />
                )}
                {config || list || tab === 4 ? (
                  <>
                    <div ref={scroller} className="h-[42vh] shrink overflow-y-auto">
                      {!rows.length && <p>No matches.</p>}
                      <div className="relative" style={{ height: virtual.getTotalSize() }}>
                        {virtual.getVirtualItems().map((item) => {
                          const row = rows[item.index];
                          const skill = profileData(row)?.[2];
                          return (
                            <button
                              type="button"
                              data-row-index={item.index}
                              key={row.command}
                              aria-current={index === item.index}
                              disabled={busy}
                              className="absolute inset-x-0 top-0 flex items-center justify-between truncate rounded-md px-3 text-left [--focus-outline-offset:-2px] hover:bg-hover active:bg-surface-pressed aria-current:bg-selected aria-current:font-medium"
                              style={{ height: item.size, transform: "translateY(" + item.start + "px)" }}
                              onFocus={() => {
                                search(false);
                                select(item.index);
                              }}
                              onClick={() => {
                                select(item.index);
                                if (!list) choose(row, !!editing);
                              }}
                            >
                              {row.label}
                              {skill && repos.has(skill) && <span className="text-muted">{repos.get(skill)}</span>}
                            </button>
                          );
                        })}
                      </div>
                    </div>
                    {list ? (
                      <p>Shift + ↑ / ↓ to move · Tab to switch lists</p>
                    ) : editing ? (
                      <p>Space toggles a skill · Enter toggles its repository</p>
                    ) : tab === 4 && selected ? (
                      <p>
                        {confirm
                          ? "Press D again to delete " + confirm
                          : "Space toggles the profile · R renames · D deletes"}
                      </p>
                    ) : null}
                  </>
                ) : (
                  <>
                    {tab === 2 && (
                      <SegmentedControlRoot
                        data-report-options=""
                        className="self-start"
                        label={t("Usage")}
                        options={[
                          { value: "day", label: t("Day") },
                          { value: "week", label: t("Week") },
                        ]}
                        value={period ? "week" : "day"}
                        onValueChange={(value) => showReport(value === "week" ? 1 : 0, false)}
                      >
                        <SegmentedControlList />
                      </SegmentedControlRoot>
                    )}
                    {tab === 3 && (
                      <div
                        className={
                          "flex flex-wrap items-center gap-2 rounded-control " + (focused ? "ring-2 ring-ring" : "")
                        }
                      >
                        <Button size="sm" variant="secondary" onClick={() => showReport((period + 1) % 3, models)}>
                          {["All time", "Last 7 days", "Last 30 days"][period]}
                        </Button>
                        <SegmentedControlRoot
                          data-report-options=""
                          label={t("Stats")}
                          options={[
                            { value: "overview", label: t("Overview") },
                            { value: "models", label: t("Models") },
                          ]}
                          value={models ? "models" : "overview"}
                          onValueChange={(value) => showReport(period, value === "models")}
                        >
                          <SegmentedControlList />
                        </SegmentedControlRoot>
                      </div>
                    )}
                    <pre ref={summary} className="max-h-[48vh] overflow-auto font-mono text-xs leading-5 select-text">
                      {page.text}
                    </pre>
                    <Button size="sm" variant="secondary" className="self-start" onClick={() => void copy()}>
                      Copy · Ctrl+S
                    </Button>
                  </>
                )}
                <Button size="sm" variant="secondary" className="self-end" onClick={back}>
                  {list || editing ? t("Back") : t("Done")}
                </Button>
              </>
            )}
            {(error || message) && <p role="status">{error || message}</p>}
          </div>
        </DialogBody>
      </DialogPopup>
    </Dialog>
  );
}

import { Button } from "@rokartur/ui/button";
import { Tabs, TabsList, TabsTrigger, TabsContent } from "@rokartur/ui/tabs";
import { SearchField } from "@rokartur/ui/search-field";
import { useVirtualizer } from "@tanstack/react-virtual";
import { type KeyboardEvent, useLayoutEffect, useMemo, useRef, useState } from "react";
import { msg, useTranslation } from "./internationalization";
import { composing } from "./keys";
import type { SessionReply } from "./ipc";

type Props = { initialScope?: string; reply: SessionReply; run: (command: string) => void; pending: boolean };
const labels = new Map([
  ["job", msg("Schedule")],
  ["agent", msg("Agent")],
  ["shell", msg("Terminal")],
  ["session", msg("Thread")],
]);

/** Match actions by their protocol target, never by a title or a line of output. */
export function SessionTasks({ initialScope, reply, run, pending }: Props) {
  const t = useTranslation();
  const [query, filter] = useState("");
  const list = useRef<HTMLDivElement>(null);
  const [scope, setScope] = useState(initialScope ?? "all");
  const matches = useMemo(() => {
    const commands = new Map(reply.choices.map((item) => [item.command, item]));
    const match = query.trim().toLocaleLowerCase();
    return (reply.tasks ?? []).flatMap((task) => {
      const { id, kind, summary } = task;
      const label = t(labels.get(kind) ?? "");
      if (!label || ![id, label, summary].some((value) => value.toLocaleLowerCase().includes(match))) return [];
      const view = commands.get(kind === "session" ? "/attach " + id : "/tasks show " + kind + " " + id);
      const stop = commands.get("/tasks stop " + kind + " " + id);
      return [{ id, kind, label, summary, view, stop }];
    });
  }, [reply, query, t]);
  const groups = ["shell", "agent", "session", "job"].filter((kind) => matches.some((c) => c.kind === kind));
  const active = groups.length > 1 && groups.includes(scope) ? scope : "all";
  const cards = active === "all" ? matches : matches.filter((c) => c.kind === active);
  const virtual = useVirtualizer({
    count: cards.length,
    getScrollElement: () => list.current,
    estimateSize: () => 104,
    getItemKey: (index) => cards[index].kind + "-" + cards[index].id,
    overscan: 4,
  });
  const focus = (index: number) => {
    if (!cards[index]) return;
    virtual.scrollToIndex(index, { align: "auto" });
    requestAnimationFrame(() =>
      list.current?.querySelector<HTMLElement>(`[data-index="${index}"] [role=group]`)?.focus(),
    );
  };
  useLayoutEffect(() => {
    if (!pending) focus(0);
  }, [reply, pending, scope]);

  // The initial overview includes every task. Tab and left/right jump between
  // groups in CLI order. Within a group the up/down arrows move by one task.
  function keys(event: KeyboardEvent<HTMLDivElement>, index: number) {
    if (
      pending ||
      composing(event.nativeEvent) ||
      event.altKey ||
      event.ctrlKey ||
      event.metaKey ||
      event.target !== event.currentTarget
    )
      return;
    const task = cards[index];
    if (!task || (event.shiftKey && event.key !== "Tab")) return;
    if (event.key === "Tab" || event.key === "ArrowRight" || event.key === "ArrowLeft") {
      if (groups.length < 2) return;
      const delta = event.shiftKey || event.key === "ArrowLeft" ? -1 : 1;
      const next = groups[(groups.indexOf(task.kind) + delta + groups.length) % groups.length];
      event.preventDefault();
      setScope(next);
    } else if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      const next = index + (event.key === "ArrowDown" ? 1 : -1);
      if (cards[next]?.kind === task.kind) focus(next);
    } else if (event.key === "Enter" || event.key === "x") {
      const action = event.key === "Enter" ? task.view : task.stop;
      event.preventDefault();
      if (action && !event.repeat) run(action.command);
    }
  }
  return (
    <Tabs value={active} onValueChange={setScope}>
      {(reply.tasks?.length ?? 0) > 5 && (
        <SearchField
          label={t("Filter tasks")}
          hideLabel
          placeholder={t("Filter tasks")}
          value={query}
          onValueChange={(text) => {
            filter(text);
            list.current?.scrollTo(0, 0);
          }}
        />
      )}
      {groups.length > 1 && (
        <TabsList aria-label={t("Task groups")}>
          <TabsTrigger value="all" disabled={pending}>
            {t("All")}
          </TabsTrigger>
          {groups.map((kind) => (
            <TabsTrigger key={kind} value={kind} disabled={pending}>
              {t(labels.get(kind)!)}
            </TabsTrigger>
          ))}
        </TabsList>
      )}
      <TabsContent value={active}>
        <div role="list" aria-label={t("Tasks")} ref={list} className="relative min-h-10 max-h-[54vh] overflow-auto">
          <div className="relative" style={{ height: virtual.getTotalSize() }}>
            {virtual.getVirtualItems().map((item) => {
              const task = cards[item.index];
              return (
                <div
                  key={item.key}
                  ref={virtual.measureElement}
                  data-index={item.index}
                  role="listitem"
                  className="absolute inset-x-0 top-0 pb-2"
                  style={{ transform: "translateY(" + item.start + "px)" }}
                >
                  <div
                    role="group"
                    tabIndex={-1}
                    onKeyDown={(event) => keys(event, item.index)}
                    aria-label={task.label + " " + task.id}
                    className="rounded-panel border border-border p-3"
                  >
                    <span className="text-xs font-medium text-secondary">{task.label}</span>
                    <pre className="mt-1 whitespace-pre-wrap break-words font-mono text-xs leading-5 select-text">
                      {task.summary}
                    </pre>
                    <div className="mt-2 flex flex-wrap gap-2">
                      {task.view && (
                        <Button
                          size="sm"
                          variant="secondary"
                          disabled={pending}
                          onClick={() => run(task.view!.command)}
                        >
                          {task.view.label}
                        </Button>
                      )}
                      {task.stop && (
                        <Button size="sm" variant="ghost" disabled={pending} onClick={() => run(task.stop!.command)}>
                          {task.stop.label}
                        </Button>
                      )}
                    </div>
                  </div>
                </div>
              );
            })}
          </div>
          {cards.length === 0 && <p role="status">{t("No matching tasks.")}</p>}
        </div>
      </TabsContent>
    </Tabs>
  );
}

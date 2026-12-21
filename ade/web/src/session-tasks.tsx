import { Button } from "@rokartur/ui/button";
import { SearchField } from "@rokartur/ui/search-field";
import { useVirtualizer } from "@tanstack/react-virtual";
import { useMemo, useRef, useState } from "react";
import type { SessionReply } from "./ipc";

type Props = { reply: SessionReply; run: (command: string) => void; pending: boolean };
const labels = new Map([
  ["job", "Schedule"],
  ["agent", "Agent"],
  ["shell", "Terminal"],
  ["session", "Session"],
]);

/** Match actions by their protocol target, never by a title or a line of output. */
export function SessionTasks({ reply, run, pending }: Props) {
  const [query, filter] = useState("");
  const list = useRef<HTMLDivElement>(null);
  const cards = useMemo(() => {
    const commands = new Map(reply.choices.map((item) => [item.command, item]));
    const match = query.trim().toLocaleLowerCase();
    return (reply.tasks ?? []).flatMap((task) => {
      const { id, kind, summary } = task;
      const label = labels.get(kind);
      if (!label || ![id, label, summary].some((value) => value.toLocaleLowerCase().includes(match))) return [];
      const view = commands.get(kind === "session" ? "/attach " + id : "/tasks show " + kind + " " + id);
      const stop = commands.get("/tasks stop " + kind + " " + id);
      return [{ id, kind, label, summary, view, stop }];
    });
  }, [reply, query]);
  const virtual = useVirtualizer({
    count: cards.length,
    getScrollElement: () => list.current,
    estimateSize: () => 104,
    getItemKey: (index) => cards[index].kind + "-" + cards[index].id,
    overscan: 4,
  });
  return (
    <>
      {(reply.tasks?.length ?? 0) > 5 && (
        <SearchField
          label="Filter tasks"
          hideLabel
          placeholder="Filter tasks"
          value={query}
          onValueChange={(text) => {
            filter(text);
            list.current?.scrollTo(0, 0);
          }}
        />
      )}
      <div role="list" aria-label="Tasks" ref={list} className="relative min-h-10 max-h-[54vh] overflow-auto">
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
                  aria-label={task.label + " " + task.id}
                  className="rounded-lg border border-border p-3"
                >
                  <span className="text-xs font-medium text-secondary">{task.label}</span>
                  <pre className="mt-1 whitespace-pre-wrap break-words font-mono text-xs leading-5 select-text">
                    {task.summary}
                  </pre>
                  <div className="mt-2 flex flex-wrap gap-2">
                    {task.view && (
                      <Button size="sm" variant="secondary" disabled={pending} onClick={() => run(task.view!.command)}>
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
        {cards.length === 0 && <p role="status">No matching tasks.</p>}
      </div>
    </>
  );
}

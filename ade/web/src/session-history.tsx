import { Button } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { SearchField } from "@rokartur/ui/search-field";
import { SegmentedControlItem, SegmentedControlList, SegmentedControlRoot } from "@rokartur/ui/segmented-control";
import { useMutation } from "@tanstack/react-query";
import { defaultRangeExtractor, useVirtualizer } from "@tanstack/react-virtual";
import { useEffect, useId, useRef, useState, type KeyboardEvent } from "react";
import { useTranslation } from "./internationalization";
import { sessionAction, type SessionReply } from "./ipc";
import { composing } from "./keys";

type Props = {
  session: string;
  command: string;
  initial: SessionReply;
  error: string;
  pending: boolean;
  run: (command: string) => void;
  close: () => void;
};

const scopes = ["Global", "Project", "Session"] as const;
const scopeOptions = scopes.map((scope) => ({ value: scope, label: scope }));
type Scope = (typeof scopes)[number];
type Search = { scope: Scope; query: string; page: number; typed?: boolean };
const insert = /^\/history insert \d+ \d+$/;

/** Old hosts and plugin panels continue using the generic read-only choice list. */
export function isHistoryPage(reply: SessionReply) {
  return (
    !reply.panel &&
    scopes.every((scope) =>
      reply.choices.some(
        (item) => item.label === scope && item.command.split(" ", 2).join(" ") === "/history " + scope.toLowerCase(),
      ),
    )
  );
}

function currentSearch(command: string): Search {
  const [whole, page, name] = /^\/history(?: page (\d+))?(?: (global|project|session))?(?: |$)/i.exec(command) ?? [""];
  const scope = scopes.find((value) => value.toLowerCase() === name?.toLowerCase()) ?? "Global";
  return { scope, page: Number(page ?? 0), query: command.slice(whole.length) };
}

function searchCommand({ scope, query, page }: Search) {
  // Always supply a scope. A query beginning with "insert" or "page" is literal text.
  return ["/history", ...(page ? ["page", page] : []), scope.toLowerCase(), query.trim()].join(" ").trimEnd();
}

export function SessionHistoryPanel({ session, command, initial, run, pending, error, close }: Props) {
  const t = useTranslation();
  const [first] = useState(() => currentSearch(command.trim()));
  const [search, setSearch] = useState<Search>(first);
  const [active, select] = useState(0);
  const [copy, setCopy] = useState<"working" | "done" | "failed">();
  const filterId = useId();
  const listId = useId();
  const list = useRef<HTMLDivElement>(null);
  // Querying also replaces the CLI's single-use selection ticket. Serialize searches
  // for this session and never show results from a superseded request.
  const lookup = useMutation({
    scope: { id: "history:" + session },
    gcTime: 0,
    retry: false,
    mutationFn: async (target: Search) => {
      const reply = await sessionAction(session, "command", searchCommand(target));
      if (!isHistoryPage(reply)) throw new Error("The history format changed. Reopen /history to try again.");
      return reply;
    },
  });
  const { mutate } = lookup;
  useEffect(() => {
    if (search === first) return;
    const timer = setTimeout(() => mutate(search), search.typed ? 160 : 0);
    return () => clearTimeout(timer);
  }, [first, search, mutate]);
  const current = lookup.variables === search;
  const reply = search === first ? initial : current ? lookup.data : undefined;
  const problem = current && lookup.error ? String(lookup.error) : error;
  const loading = !reply && (!current || lookup.isPending);
  const choices = reply?.choices.filter((choice) => insert.test(choice.command)) ?? [];
  const available = (page: number) =>
    page >= 0 && reply?.choices.some((choice) => choice.command === searchCommand({ ...search, page }));
  const virtual = useVirtualizer({
    count: choices.length,
    getScrollElement: () => list.current,
    estimateSize: () => 40,
    overscan: 5,
    getItemKey: (index) => choices[index].command,
    rangeExtractor: (range) => {
      const rows = defaultRangeExtractor(range);
      if (active < choices.length && !rows.includes(active)) rows.push(active);
      return rows;
    },
  });
  function change(target: Search) {
    if (pending) return;
    setCopy(undefined);
    select(0);
    list.current?.scrollTo(0, 0);
    setSearch(target);
    document.getElementById(filterId)?.focus({ preventScroll: true });
  }
  function keys(event: KeyboardEvent<HTMLInputElement>) {
    if (pending || composing(event.nativeEvent) || event.altKey || event.ctrlKey || event.metaKey) return;
    if (event.key === "Tab") {
      event.preventDefault();
      event.stopPropagation();
      const index = (scopes.indexOf(search.scope) + (event.shiftKey ? -1 : 1) + scopes.length) % scopes.length;
      if (!event.repeat) change({ scope: scopes[index]!, query: search.query, page: 0 });
      return;
    }
    if (event.shiftKey) return;
    if (!["ArrowDown", "ArrowUp", "Enter"].includes(event.key)) return;
    event.preventDefault();
    event.stopPropagation();
    if (!choices.length) return;
    if (event.key === "Enter") {
      if (!event.repeat && choices[active]) run(choices[active].command);
      return;
    }
    const next = Math.max(0, Math.min(choices.length - 1, active + (event.key === "ArrowDown" ? 1 : -1)));
    select(next);
    virtual.scrollToIndex(next, { align: "auto" });
  }
  async function copySummary() {
    if (!reply || copy === "working") return;
    setCopy("working");
    try {
      await navigator.clipboard.writeText(reply.copy ?? reply.text);
      setCopy("done");
    } catch {
      setCopy("failed");
    }
  }
  return (
    <Dialog
      open
      onOpenChange={(shown) => {
        if (!shown) close();
      }}
    >
      <DialogPopup size="xl" initialFocus={() => document.getElementById(filterId)}>
        <DialogHeader title="/history" />
        <DialogBody>
          <div className="flex max-h-[72vh] flex-col gap-3 text-sm">
            <SegmentedControlRoot
              className="self-start"
              label="History scope"
              options={scopeOptions}
              value={search.scope}
              onValueChange={(value) => {
                const scope = scopes.find((item) => item === value);
                if (scope) change({ scope, query: search.query, page: 0 });
              }}
            >
              <SegmentedControlList
                renderItem={(option) => <SegmentedControlItem key={option.value} option={option} disabled={pending} />}
              />
            </SegmentedControlRoot>
            <SearchField
              id={filterId}
              label="Filter choices"
              hideLabel
              placeholder="Search past prompts"
              autoFocus
              value={search.query}
              disabled={pending}
              onKeyDown={keys}
              aria-controls={listId}
              aria-activedescendant={choices[active] ? listId + "-" + active : undefined}
              onValueChange={(query) => change({ scope: search.scope, query, page: 0, typed: true })}
            />
            <pre className="min-h-4 whitespace-pre-wrap text-xs text-secondary" aria-live="polite">
              {loading ? "Searching…" : reply?.text}
            </pre>
            <div
              ref={list}
              id={listId}
              role="list"
              aria-label="Choices"
              aria-busy={loading}
              className="relative min-h-10 max-h-[41vh] overflow-auto"
            >
              <div className="relative" style={{ height: virtual.getTotalSize() }}>
                {virtual.getVirtualItems().map((item) => {
                  const choice = choices[item.index];
                  return (
                    <div
                      key={item.key}
                      role="listitem"
                      aria-posinset={item.index + 1}
                      aria-setsize={choices.length}
                      className="absolute inset-x-0 top-0"
                      style={{ transform: "translateY(" + item.start + "px)" }}
                    >
                      <button
                        type="button"
                        className="h-10 w-full truncate rounded-md px-2 text-start [--focus-outline-offset:-2px] hover:bg-hover active:bg-surface-pressed aria-current:bg-selected"
                        id={listId + "-" + item.index}
                        title={choice.label}
                        aria-current={active === item.index}
                        disabled={pending}
                        onClick={() => run(choice.command)}
                        onFocus={() => select(item.index)}
                      >
                        {choice.label}
                      </button>
                    </div>
                  );
                })}
              </div>
            </div>
            {(problem || copy === "failed") && (
              <p role="alert" className="text-danger">
                {problem || "Could not write to the clipboard. Allow clipboard access and try again."}
              </p>
            )}
            <div className="flex flex-wrap items-center gap-2">
              {available(search.page - 1) && (
                <Button
                  size="sm"
                  variant="secondary"
                  disabled={pending}
                  onClick={() => change({ ...search, typed: false, page: search.page - 1 })}
                >
                  Previous page
                </Button>
              )}
              {available(search.page + 1) && (
                <Button
                  size="sm"
                  variant="secondary"
                  disabled={pending}
                  onClick={() => change({ ...search, typed: false, page: search.page + 1 })}
                >
                  Next page
                </Button>
              )}
              {current && lookup.isError && (
                <Button size="sm" variant="secondary" onClick={() => change({ ...search, typed: false })}>
                  Retry search
                </Button>
              )}
              <Button
                className="ms-auto"
                size="sm"
                variant="secondary"
                onClick={() => void copySummary()}
                disabled={!reply || pending || copy === "working"}
              >
                {copy === "failed"
                  ? "Retry copy"
                  : copy === "done"
                    ? t("Copied")
                    : copy === "working"
                      ? t("Copying…")
                      : t("Copy")}
              </Button>
              <Button size="sm" onClick={close}>
                {t("Done")}
              </Button>
            </div>
          </div>
        </DialogBody>
      </DialogPopup>
    </Dialog>
  );
}

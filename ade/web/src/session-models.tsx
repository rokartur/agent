import { useVirtualizer } from "@tanstack/react-virtual";
import { useQuery } from "@tanstack/react-query";
import { useId, useLayoutEffect, useRef, useState } from "react";
import { isMac } from "./browser-keys";
import { useTranslation } from "./internationalization";
import { sessionAction, type SessionReply } from "./ipc";
import { composing } from "./keys";

export function SessionModels({
  session,
  initialQuery,
  reply,
  run,
  pending,
}: {
  session: string;
  initialQuery: string;
  reply: SessionReply;
  run: (text: string) => void;
  pending: boolean;
}) {
  const t = useTranslation();
  const [query, filter] = useState(initialQuery);
  const [index, select] = useState(0);
  const [level, stage] = useState<string>();
  const [pins, setPins] = useState(reply.model_options);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState("");
  const list = useId();
  const scroll = useRef<HTMLDivElement>(null);
  const [provider, setProvider] = useState("");
  // The panel lists pinned models first. The rest are in the order of /settings, and so are the tabs.
  const providers = [
    ...new Set([...(pins ?? [])].sort((a, b) => Number(a.pinned) - Number(b.pinned)).map((m) => m.provider || "")),
  ].filter(Boolean);
  const byCommand = new Map(pins?.map((model) => ["/model set " + model.id, model]));
  // The initial search uses the terminal's fuzzy matches. Editing it must allow a wider search too.
  const catalog = useQuery({
    queryKey: ["model-picker", session, list],
    enabled: !!initialQuery && query !== initialQuery,
    queryFn: () => sessionAction(session, "command", "/model"),
    gcTime: 0,
    retry: false,
    refetchOnWindowFocus: false,
  });
  const found =
    query === initialQuery
      ? reply.choices
      : (initialQuery ? (catalog.data?.choices ?? []) : reply.choices).filter((row) =>
          row.label.toLocaleLowerCase().includes(query.trim().toLocaleLowerCase()),
        );
  const rows = provider ? found.filter((row) => byCommand.get(row.command)?.provider === provider) : found;
  const choice = rows[index];
  const model = choice && byCommand.get(choice.command);
  const virtual = useVirtualizer({
    count: rows.length,
    getScrollElement: () => scroll.current,
    estimateSize: () => 40,
    overscan: 5,
  });
  useLayoutEffect(() => {
    if (choice) virtual.scrollToIndex(index, { align: "auto" });
  }, [index, choice, virtual]);
  const show = (name: string) => {
    setProvider(name);
    select(0);
    stage(undefined);
  };
  const pick = (at: number) => {
    const row = rows[at];
    if (!row || saving || pending) return;
    if (at === index && model && level) run("/model --choose " + level + " " + model.id);
    else run(row.command);
  };
  const toggle = async (id: string) => {
    setSaving(true);
    setError("");
    try {
      const result = await sessionAction(session, "command", "/model --pin " + id);
      if (!result.model_options) throw new Error(t("The agent did not return updated pins."));
      setPins(result.model_options);
    } catch (cause) {
      setError(String(cause));
    } finally {
      setSaving(false);
    }
  };
  return (
    <>
      {providers.length > 0 && (
        <div role="toolbar" aria-label={t("Model providers")} className="flex flex-wrap gap-1">
          {["", ...providers].map((name) => (
            <button
              key={name}
              type="button"
              // The filter keeps the focus and steps through these with Shift+Tab, as the CLI does.
              tabIndex={-1}
              aria-pressed={name === provider}
              className="press min-h-control-sm rounded-md px-2 text-xs font-medium text-secondary hover:bg-hover hover:text-foreground aria-pressed:bg-selected aria-pressed:text-foreground"
              onMouseDown={(event) => event.preventDefault()}
              onClick={() => show(name)}
            >
              {name || t("All")}
            </button>
          ))}
        </div>
      )}
      <input
        role="combobox"
        aria-controls={list}
        aria-expanded="true"
        aria-autocomplete="list"
        aria-activedescendant={choice ? list + "-" + index : undefined}
        type="text"
        aria-label={t("Filter models")}
        placeholder={t("Filter models")}
        className="rounded-md border p-2"
        value={query}
        onChange={(event) => {
          filter(event.target.value);
          select(0);
          stage(undefined);
        }}
        onKeyDown={(event) => {
          if (composing(event.nativeEvent) || event.altKey || event.metaKey || event.ctrlKey) return;
          if (event.key === "Tab" && event.shiftKey && providers.length) {
            event.preventDefault();
            event.stopPropagation();
            const tabs = ["", ...providers];
            show(tabs[(tabs.indexOf(provider) + 1) % tabs.length]);
            return;
          }
          if (event.shiftKey) return;
          if (!["ArrowUp", "ArrowDown", "ArrowLeft", "ArrowRight", "Enter", "Tab"].includes(event.key)) return;
          if (event.key === "Tab" && !model) return;
          event.preventDefault();
          event.stopPropagation();
          if (saving || pending) return;
          if (event.key === "Enter") {
            if (!event.repeat) pick(index);
            return;
          }
          if (event.key === "ArrowUp" || event.key === "ArrowDown") {
            const next = Math.max(0, Math.min(rows.length - 1, index + (event.key === "ArrowUp" ? -1 : 1)));
            if (next !== index) {
              stage(undefined);
              select(next);
            }
          } else if (model) {
            if (event.key === "Tab") {
              if (!event.repeat) void toggle(model.id);
              return;
            }
            const at = model.levels.indexOf(level ?? model.current);
            stage(
              model.levels[Math.max(0, Math.min(model.levels.length - 1, at + (event.key === "ArrowLeft" ? -1 : 1)))],
            );
          }
        }}
      />
      <div
        role="listbox"
        id={list}
        aria-label={t("Models")}
        ref={scroll}
        className="relative max-h-[36vh] min-h-10 shrink-0 overflow-auto"
      >
        <div className="relative" style={{ height: virtual.getTotalSize() }}>
          {virtual.getVirtualItems().map((item) => {
            const row = rows[item.index];
            const info = byCommand.get(row.command);
            const active = item.index === index;
            return (
              <div
                key={item.key}
                id={list + "-" + item.index}
                role="option"
                aria-selected={active}
                data-index={item.index}
                ref={virtual.measureElement}
                className="absolute inset-x-0 top-0 cursor-pointer rounded-md p-2 break-words hover:bg-hover aria-selected:bg-selected"
                style={{ transform: "translateY(" + item.start + "px)" }}
                onClick={() => pick(item.index)}
              >
                {info?.pinned && "★ "}
                {row.label}
                {active && info && " · " + (level ?? info.current)}
              </div>
            );
          })}
        </div>
        {!rows.length &&
          (catalog.isFetching ? (
            <p role="status">{t("Loading models…")}</p>
          ) : catalog.error ? (
            <p role="alert">{String(catalog.error)}</p>
          ) : (
            <p>{t("No matching models.")}</p>
          ))}
      </div>
      <p className="text-secondary" role="status">
        {saving
          ? t("Saving…")
          : t(
              "Tab pins or unpins for {modifier}+Shift+P. Shift+Tab changes the provider. ← and → change effort. Enter selects. Esc cancels.",
              { modifier: isMac() ? "Option" : "Alt" },
            )}
      </p>
      {error && <p role="alert">{error}</p>}
    </>
  );
}

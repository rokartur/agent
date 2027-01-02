import { CliCustomProviders } from "./cli-custom-providers";
import { SessionLimits } from "./settings-session-limits";
import { AgentDefaults } from "./agent-defaults";
import { Button } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { Input } from "@rokartur/ui/input";
import { SegmentedControlList, SegmentedControlRoot } from "@rokartur/ui/segmented-control";
import { Switch } from "@rokartur/ui/switch";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useVirtualizer } from "@tanstack/react-virtual";
import { invoke } from "@tauri-apps/api/core";
import { useId, useLayoutEffect, useRef, useState } from "react";
import type { ProviderRouting, RoutingEdit } from "./bindings";
import { msg, useTranslation } from "./internationalization";
import { composing } from "./keys";

const key = ["provider-routing"];
const preferences = (change: RoutingEdit | null) => invoke<ProviderRouting>("provider_routing", { change });
const sorts = [
  { label: msg("Default"), value: "default" },
  { label: msg("Alphabetical"), value: "alphabetical" },
  { label: msg("Manual"), value: "manual" },
];
const panels = {
  order: msg("Provider order"),
  windows: msg("Context windows"),
  url: msg("Headroom URL"),
  token: msg("Headroom token"),
};

export function AgentPreferences({ locked }: { locked: boolean }) {
  const t = useTranslation();
  const client = useQueryClient();
  const view = useQuery({ queryKey: key, queryFn: () => preferences(null), retry: false });
  const [panel, show] = useState<keyof typeof panels>();
  const [error, warn] = useState("");
  const [pending, busy] = useState(false);
  const writing = useRef(false);
  const data = view.data;
  const close = () => {
    show(undefined);
    warn("");
  };
  // Keep the token out of query keys, mutation variables and query data.
  const save = async (change: RoutingEdit) => {
    if (locked || writing.current) return;
    writing.current = true;
    busy(true);
    warn("");
    try {
      await client.cancelQueries({ queryKey: key });
      client.setQueryData(key, await preferences(change));
      if (change.type === "url" || change.type === "token") close();
    } catch (cause) {
      warn(String(cause));
    } finally {
      writing.current = false;
      busy(false);
    }
  };
  if (!data) return view.error ? <p role="alert">{String(view.error)}</p> : null;
  locked ||= data.managed;
  const alert = error && (
    <p role="alert" className="text-sm text-danger">
      {error}
    </p>
  );
  return (
    <section aria-label={t("Agent preferences")} className="space-y-2 px-3 pb-3 sm:px-4">
      <h2 className="text-base font-semibold">{t("Agent preferences")}</h2>
      <p className="text-sm text-secondary">{t("Changes apply to new sessions on this device.")}</p>
      <div className="flex flex-wrap items-center gap-2">
        <Button disabled={locked || pending} variant="secondary" size="sm" onClick={() => show("order")}>
          {t("Provider order")}
        </Button>
        <Button disabled={locked || pending} variant="secondary" size="sm" onClick={() => show("windows")}>
          {t("Context windows")}
        </Button>
      </div>
      <div className="flex flex-wrap items-center gap-2">
        <Switch
          aria-label={t("Use Headroom")}
          checked={data.headroom}
          disabled={locked || pending}
          onCheckedChange={(enabled) => void save({ type: "headroom", enabled })}
        />
        <span className="text-sm">{t("Use Headroom")}</span>
        <Button disabled={locked || pending} variant="secondary" size="sm" onClick={() => show("url")}>
          {t("Headroom URL")}
        </Button>
        <Button disabled={locked || pending} variant="secondary" size="sm" onClick={() => show("token")}>
          {t("Headroom token")}
        </Button>
        <span className="min-w-0 text-xs break-all text-secondary">
          {data.url || t("Local proxy")} · {data.has_token ? t("Token saved") : t("No token")}
        </span>
      </div>
      <AgentDefaults area="providers" locked={locked} />
      <SessionLimits group="accounts" locked={locked} />
      <SessionLimits group="headroom_env" locked={locked} />
      {data.custom && (
        <CliCustomProviders
          data={data.custom}
          disabled={locked || pending || data.locked.includes("custom_providers")}
          edit={() => void save({ type: "open_custom_providers" })}
          refresh={() => void view.refetch()}
          refreshing={view.isFetching || pending}
          error={view.isError}
        />
      )}
      {!panel && alert}
      {panel && (
        <Dialog
          open
          onOpenChange={(shown) => {
            if (!shown && !pending) close();
          }}
        >
          <DialogPopup
            size="lg"
            initialFocus={() => document.querySelector<HTMLInputElement>("[data-agent-preference]")}
          >
            <DialogHeader title={t(panels[panel])} />
            <DialogBody>
              {panel === "url" || panel === "token" ? (
                <form
                  className="space-y-3"
                  onSubmit={(event) => {
                    event.preventDefault();
                    const field = event.currentTarget.querySelector("input");
                    if (field) void save({ type: panel, value: field.value });
                  }}
                >
                  <Input
                    data-agent-preference=""
                    type={panel === "token" ? "password" : "text"}
                    autoComplete={panel === "token" ? "new-password" : "off"}
                    spellCheck={false}
                    label={t(panels[panel])}
                    defaultValue={panel === "url" ? data.url : ""}
                    description={
                      panel === "url"
                        ? t("Leave empty to use the local proxy.")
                        : t("Enter a replacement or save an empty field to remove the token.")
                    }
                  />
                  <Button type="submit" disabled={pending || locked}>
                    {t("Save")}
                  </Button>
                </form>
              ) : (
                <RoutingList order={panel === "order"} data={data} pending={pending || locked} save={save} />
              )}
              {alert}
            </DialogBody>
          </DialogPopup>
        </Dialog>
      )}
    </section>
  );
}

function RoutingList({
  order,
  data,
  pending,
  save,
}: {
  order: boolean;
  data: ProviderRouting;
  pending: boolean;
  save: (change: RoutingEdit) => Promise<void>;
}) {
  const t = useTranslation();
  const list = useId();
  const scroll = useRef<HTMLDivElement>(null);
  const [second, switchTab] = useState(false);
  const [index, select] = useState(0);
  const [query, filter] = useState("");
  const labels = order ? [msg("Models"), msg("Web search")] : [msg("Providers"), msg("Models")];
  const search = !order && second;
  const rows = search
    ? data.models.filter((name) => name.toLowerCase().includes(query.toLowerCase()))
    : second
      ? data.search
      : data.providers;
  const selected = Math.max(0, Math.min(index, rows.length - 1));
  const target = rows[selected];
  const virtual = useVirtualizer({
    count: rows.length,
    getScrollElement: () => scroll.current,
    estimateSize: () => 36,
    overscan: 5,
  });
  useLayoutEffect(() => {
    if (target) virtual.scrollToIndex(selected, { align: "auto" });
  }, [target, selected, virtual]);
  const tab = (next: boolean) => {
    switchTab(next);
    select(0);
  };
  const move = (up: boolean) => {
    if (!target || pending) return;
    if (order) {
      const next = Math.max(0, Math.min(rows.length - 1, selected + (up ? -1 : 1)));
      if (next === selected) return;
      select(next);
      void save({ type: "move", search: second, provider: target, up });
    } else void save({ type: "window", target, forward: !up });
  };
  return (
    <div className="flex flex-col gap-3">
      {order && (
        <SegmentedControlRoot
          label={t("Provider sort")}
          options={sorts.map(({ label, value }) => ({ label: t(label), value }))}
          value={data.sort}
          onValueChange={(value) => void save({ type: "sort", value })}
        >
          <SegmentedControlList />
        </SegmentedControlRoot>
      )}
      <SegmentedControlRoot
        className="self-start"
        label={order ? panels.order : panels.windows}
        options={labels.map((label, index) => ({ value: String(index), label: t(label) }))}
        value={second ? "1" : "0"}
        onValueChange={(value) => {
          tab(value === "1");
          document.querySelector<HTMLInputElement>("[data-agent-preference]")?.focus();
        }}
      >
        <SegmentedControlList />
      </SegmentedControlRoot>
      <Input
        hideLabel
        label={search ? t("Filter models") : t(labels[Number(second)]!)}
        data-agent-preference=""
        role="combobox"
        aria-controls={list}
        aria-expanded="true"
        aria-activedescendant={target ? list + "-" + selected : undefined}
        readOnly={!search}
        value={search ? query : (target ?? "")}
        placeholder={search ? t("Filter models") : t("Select an entry")}
        onChange={(event) => {
          filter(event.target.value);
          select(0);
        }}
        onKeyDown={(event) => {
          if (event.metaKey || event.ctrlKey || event.altKey || composing(event.nativeEvent)) return;
          const k = event.key;
          if (!["Tab", "ArrowUp", "ArrowDown"].includes(k) && (order || !["ArrowLeft", "ArrowRight"].includes(k)))
            return;
          event.preventDefault();
          event.stopPropagation();
          if (pending) return;
          if (k === "Tab") {
            tab(!second);
            return;
          }
          if (k === "ArrowUp" || k === "ArrowDown") {
            if (order && event.shiftKey) move(k === "ArrowUp");
            else select(Math.max(0, Math.min(rows.length - 1, selected + (k === "ArrowUp" ? -1 : 1))));
          } else move(k === "ArrowLeft");
        }}
      />
      <div
        ref={scroll}
        role="listbox"
        aria-label={t(labels[Number(second)]!)}
        id={list}
        className="relative max-h-[34vh] min-h-10 overflow-auto"
      >
        <div className="relative" style={{ height: virtual.getTotalSize() }}>
          {virtual.getVirtualItems().map((item) => {
            const name = rows[item.index];
            const size = data.windows[name];
            return (
              <div
                role="option"
                aria-selected={item.index === selected}
                id={list + "-" + item.index}
                key={item.key}
                data-index={item.index}
                ref={virtual.measureElement}
                className="absolute inset-x-0 top-0 flex cursor-pointer justify-between gap-2 rounded-md p-2 text-sm break-all hover:bg-hover aria-selected:bg-selected"
                style={{ transform: "translateY(" + item.start + "px)" }}
                onClick={() => select(item.index)}
              >
                <span>{name}</span>
                {!order && <span className="shrink-0">{size ? String(size / 1000) + "k" : t("Auto")}</span>}
              </div>
            );
          })}
        </div>
        {!rows.length && <p className="text-secondary">{t("No matching models.")}</p>}
      </div>
      <div className="flex gap-2">
        <Button
          variant="secondary"
          size="sm"
          disabled={pending || !target || (order && selected === 0)}
          onClick={() => move(true)}
        >
          {order ? t("Move up") : t("Previous size")}
        </Button>
        <Button
          variant="secondary"
          size="sm"
          disabled={pending || !target || (order && selected === rows.length - 1)}
          onClick={() => move(false)}
        >
          {order ? t("Move down") : t("Next size")}
        </Button>
      </div>
      <p className="text-xs text-secondary">
        {t("Tab switches lists.")}{" "}
        {order ? t("Shift+↑ and Shift+↓ move a provider.") : t("← and → change the window. Auto removes the override.")}{" "}
        {t("Esc closes.")}
      </p>
    </div>
  );
}

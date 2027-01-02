import { getCurrentWebview } from "@tauri-apps/api/webview";
import { useEffect, useSyncExternalStore } from "react";
import type { PluginStatus_Serialize as Plugin } from "./bindings";
import { useTranslation } from "./internationalization";
import { sessionPluginStatus } from "./ipc";

const none: readonly Plugin[] = [];

/** A later refresh, including a clear, supersedes an earlier IPC read. */
export function watchStatus(read: () => Promise<readonly Plugin[]>, display: (plugins: readonly Plugin[]) => void) {
  let generation = 0;
  let closed = false;
  return {
    async refresh() {
      if (closed) return;
      const request = ++generation;
      const value = await read().catch(() => none);
      if (!closed && request === generation) display(value);
    },
    dispose() {
      closed = true;
    },
  };
}

const current = new Map<string, readonly Plugin[]>();
const observers = new Set<() => void>();
function subscribe(notify: () => void) {
  observers.add(notify);
  return () => {
    observers.delete(notify);
  };
}

export function useSessionPlugins(id?: string) {
  return useSyncExternalStore(
    subscribe,
    () => (id && current.get(id)) || none,
    () => none,
  );
}

/** Only a mounted, attached thread owns a subscription. Neither the query
 * cache nor the device's storage retains account labels after the view closes. */
export function usePluginFeed(id?: string) {
  useEffect(() => {
    if (!id) return;
    const publish = (next: readonly Plugin[]) => {
      if (next.length) current.set(id, next);
      else if (!current.delete(id)) return;
      for (const notify of observers) notify();
    };
    const watch = watchStatus(() => sessionPluginStatus(id), publish);
    const stop = getCurrentWebview().listen<string>("session-plugin-status", ({ payload }) => {
      if (payload === id) void watch.refresh();
    });
    // Listen first. If a replacement arrives during the initial read, its
    // own read must be the one that wins.
    void stop.then(
      () => watch.refresh(),
      () => watch.dispose(),
    );
    return () => {
      watch.dispose();
      publish(none);
      void stop.then(
        (off) => off(),
        () => {},
      );
    };
  }, [id]);
}

export function accountLabels(plugins: readonly Plugin[], provider: string, account: string) {
  const labels = plugins.flatMap((plugin) =>
    plugin.labels
      .filter((label) => label.provider === provider && label.account === account)
      .map((label) => label.label),
  );
  return [...new Set(labels)];
}

export function ThreadPluginStatus({ session }: { session: string }) {
  const plugins = useSessionPlugins(session);
  return <PluginIndicator plugins={plugins} />;
}

export function PluginIndicator({ plugins }: { plugins: readonly Plugin[] }) {
  const t = useTranslation();
  const shown = plugins.filter((plugin) => plugin.parts.length);
  if (!shown.length) return null;
  return (
    <div role="status" aria-label={t("Plugin status")} className="flex min-w-0 max-w-[25vw] items-center gap-2 text-xs">
      {shown.map((plugin) => (
        <span
          key={plugin.plugin}
          className="truncate"
          title={plugin.plugin + " · " + plugin.parts.map(({ text }) => text).join("")}
        >
          {plugin.parts.map(({ text, tone }, index) => (
            <span
              key={index}
              data-tone={tone}
              className="whitespace-pre text-secondary data-[tone=error]:text-danger data-[tone=warn]:text-warning data-[tone=ok]:text-success"
            >
              {text}
            </span>
          ))}
        </span>
      ))}
    </div>
  );
}

import { ContextMenuPanel, ContextMenuRoot, ContextMenuTrigger } from "@rokartur/ui/context-menu";
import { useQuery } from "@tanstack/react-query";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { attachToComposer } from "./composer-attachments";

type Server = { port: number; command: string };
type Bounds = { x: number; y: number; width: number; height: number };
type Action =
  | "back"
  | "forward"
  | "reload"
  | "close"
  | { zoom: number }
  | { design: boolean }
  | { find: { text: string; forward: boolean; next: boolean } };

function useServers(session: string | undefined, enabled: boolean) {
  return useQuery({
    queryKey: ["browser-servers", session],
    queryFn: () => invoke<Server[]>("browser_servers", { id: session }),
    enabled: !!session && enabled,
    staleTime: 5000,
    refetchInterval: 5000,
  });
}

export function ServersStatus({ session, open }: { session?: string; open: (url: string) => void }) {
  const { data } = useServers(session, true);
  const servers = data ?? [];
  const items = servers.map(({ port, command }) => ({
    id: String(port),
    label: `Open localhost:${port} (${command})`,
    onSelect: () => open(`http://localhost:${port}`),
  }));
  return (
    <footer
      aria-label="Worktree status"
      className="flex h-5 flex-none justify-end border-t border-border-subtle px-3 text-xs"
    >
      {servers.length > 0 && (
        <ContextMenuRoot label="Local servers" items={items}>
          <ContextMenuTrigger>
            <button type="button" aria-label="Local servers in this worktree">
              :{servers[0]!.port}
              {servers.length > 1 ? ` +${servers.length - 1}` : ""}
            </button>
          </ContextMenuTrigger>
          <ContextMenuPanel />
        </ContextMenuRoot>
      )}
    </footer>
  );
}

export type BrowserRequest = { url: string; consumed: () => void };

export function BrowserTab({
  session,
  covered,
  request,
}: {
  session?: string;
  covered: boolean;
  request?: BrowserRequest;
}) {
  const [id] = useState(() => crypto.randomUUID());
  const [address, setAddress] = useState("");
  const [opened, setOpened] = useState(false);
  const [failed, setFailed] = useState("");
  const [finding, setFinding] = useState(false);
  const [phrase, setPhrase] = useState("");
  const [design, setDesign] = useState(false);
  const [notice, setNotice] = useState("");
  const sessionRef = useRef(session);
  sessionRef.current = session;
  const addressField = useRef<HTMLInputElement>(null);
  const lastNavigation = useRef("");
  const [zoom, setZoom] = useState(1);
  const scale = useRef(1);
  const [error, setError] = useState("");
  const viewport = useRef<HTMLDivElement>(null);
  const pending = useRef(Promise.resolve());
  const previous = useRef("");
  const servers = useServers(session, !opened && !covered);
  const recent = useQuery({
    queryKey: ["browser-recent"],
    queryFn: () => invoke<string[]>("browser_recent"),
    enabled: !opened && !covered,
  });
  // Keep resize, navigation and close in order even when a native view is still opening.
  const enqueue = (run: () => Promise<void>) => {
    pending.current = pending.current.then(run).catch((cause) => setError(String(cause)));
  };
  const action = (action: Action) => invoke<void>("browser_action", { id, action });
  const bounds = (): Bounds | null => {
    const rect = viewport.current?.getBoundingClientRect();
    return rect && rect.width >= 1 && rect.height >= 1
      ? { x: rect.x, y: rect.y, width: rect.width, height: rect.height }
      : null;
  };
  const open = (value: string) => {
    const rect = bounds();
    if (!rect || !value.trim()) return;
    let url = value.trim();
    if (!/^(?:[a-z][a-z\d+.-]*:\/\/|\/|[a-z]:[\\/])/i.test(url))
      url = /^(localhost|127\.0\.0\.1|\[::1\])(:|\/|$)/i.test(url) ? `http://${url}` : `https://${url}`;
    setError("");
    setFailed("");
    addressField.current?.blur();
    enqueue(async () => {
      await invoke("browser_open", { id, address: url, bounds: rect });
      setAddress(url);
      setOpened(true);
    });
  };
  useEffect(() => {
    if (!request || covered || !viewport.current) return;
    let used = false;
    const start = () => {
      if (used || !bounds()) return;
      used = true;
      request.consumed();
      open(request.url);
    };
    const observer = new ResizeObserver(start);
    observer.observe(viewport.current);
    start();
    return () => observer.disconnect();
  }, [request, covered]);
  const overlay = '[role="dialog"], [role="menu"], [role="listbox"]';
  const place = () => {
    if (!opened) return;
    const obscured = Array.from(document.querySelectorAll(overlay)).some(
      (element) => element.getClientRects().length > 0,
    );
    const rect = covered || failed || obscured ? null : bounds();
    const key = JSON.stringify(rect);
    if (previous.current === key) return;
    previous.current = key;
    enqueue(() => invoke("browser_place", { id, bounds: rect }));
  };
  useLayoutEffect(place);
  useEffect(() => {
    const element = viewport.current;
    if (!element || !opened) return;
    const observer = new ResizeObserver(place);
    observer.observe(element);
    // The dock also moves a tab when a neighbouring pane changes size.
    const position = new MutationObserver(place);
    const layer = element.closest("[data-tab-content]");
    if (layer) position.observe(layer, { attributes: true });
    // Native children sit above DOM popups. Hide the preview while a menu or dialog is open.
    const popups = new MutationObserver((changes) => {
      if (
        changes.some((change) =>
          [...change.addedNodes, ...change.removedNodes].some(
            (node) => node instanceof Element && (node.matches(overlay) || node.querySelector(overlay)),
          ),
        )
      )
        place();
    });
    popups.observe(document.body, { childList: true, subtree: true });
    return () => {
      observer.disconnect();
      position.disconnect();
      popups.disconnect();
    };
  }, [covered, opened, failed]);
  useEffect(() => {
    const listener = listen<[string, string, string]>("browser-location", ({ payload: [tab, kind, url] }) => {
      if (tab !== id) return;
      if (kind === "started") {
        lastNavigation.current = url;
        setFailed("");
        setDesign(false);
      }
      if (kind === "committed") enqueue(() => action({ zoom: scale.current }));
      if (kind === "failed" && lastNavigation.current === url) setFailed(url);
      if (document.activeElement !== addressField.current && (kind === "address" || kind === "committed"))
        setAddress(url);
    });
    const pickListener = listen<[string, string, string, string]>(
      "browser-design-pick",
      ({ payload: [tab, selector, filename, encoded] }) => {
        if (tab !== id) return;
        setDesign(false);
        const bytes = Uint8Array.from(atob(encoded), (char) => char.charCodeAt(0));
        const file = new File([bytes], filename, { type: "text/markdown" });
        if (sessionRef.current && attachToComposer(sessionRef.current, [file])) {
          setNotice(`Attached ${selector}`);
        } else {
          setNotice(`Picked ${selector}`);
        }
      },
    );
    return () => {
      void listener.then((stop) => stop());
      void pickListener.then((stop) => stop());
      enqueue(() => action("close"));
    };
  }, [id]);
  const find = (text: string, forward: boolean, next: boolean) =>
    enqueue(() => action({ find: { text, forward, next } }));
  const closeFind = () => {
    setFinding(false);
    setPhrase("");
    find("", true, false);
  };
  const home = () =>
    enqueue(async () => {
      await action("close");
      setOpened(false);
      setFailed("");
      setFinding(false);
      setPhrase("");
      setDesign(false);
      setNotice("");
      setAddress("");
      scale.current = 1;
      setZoom(1);
      previous.current = "";
      void recent.refetch();
    });
  const adjust = (delta: number) => {
    const next = Math.max(0.5, Math.min(2, zoom + delta));
    scale.current = next;
    setZoom(next);
    enqueue(() => action({ zoom: next }));
  };
  return (
    <section aria-label="Browser preview" className="flex h-full flex-col">
      <form
        className="flex items-center gap-1 border-b border-border-subtle px-2 py-1"
        onSubmit={(event) => {
          event.preventDefault();
          open(address);
        }}
      >
        {opened && (
          <>
            <button type="button" aria-label="Browser home" onClick={home}>
              Home
            </button>
            <button type="button" aria-label="Go back" onClick={() => enqueue(() => action("back"))}>
              ←
            </button>
            <button type="button" aria-label="Go forward" onClick={() => enqueue(() => action("forward"))}>
              →
            </button>
            <button type="button" onClick={() => enqueue(() => action("reload"))}>
              Reload
            </button>
          </>
        )}
        <input
          ref={addressField}
          aria-label="Web address"
          placeholder="Enter a URL or file path"
          className="min-w-0 flex-1 rounded border border-border px-2 py-1 text-sm"
          value={address}
          onChange={(event) => setAddress(event.target.value)}
        />
        <button type="submit">Go</button>
      </form>
      {opened && (
        <div className="flex items-center justify-end gap-2 px-2 text-sm">
          {notice && (
            <span role="status" className="mr-auto truncate text-xs text-muted">
              {notice}
            </span>
          )}
          <button
            type="button"
            aria-pressed={design}
            onClick={() => {
              const next = !design;
              setDesign(next);
              setNotice("");
              enqueue(() => action({ design: next }));
            }}
          >
            Design mode
          </button>
          <button onClick={() => (finding ? closeFind() : setFinding(true))}>Find on page</button>
          <button aria-label="Zoom out" onClick={() => adjust(-0.25)}>
            −
          </button>
          <span>{Math.round(zoom * 100)}%</span>
          <button aria-label="Zoom in" onClick={() => adjust(0.25)}>
            +
          </button>
        </div>
      )}
      {opened && finding && (
        <form
          className="flex items-center gap-2 px-2 text-sm"
          onSubmit={(event) => {
            event.preventDefault();
            find(phrase, true, true);
          }}
        >
          <input
            aria-label="Find text on page"
            autoFocus
            value={phrase}
            onKeyDown={(event) => {
              if (event.key === "Escape") closeFind();
            }}
            onChange={(event) => {
              setPhrase(event.target.value);
              find(event.target.value, true, false);
            }}
          />
          <button type="button" onClick={() => find(phrase, false, true)}>
            Previous
          </button>
          <button type="submit">Next</button>
          <button type="button" onClick={closeFind}>
            Done
          </button>
        </form>
      )}
      {error && <p role="alert">{error}</p>}
      <div ref={viewport} className="min-h-0 flex-1">
        {opened && failed && (
          <div role="alert" className="p-3 text-sm">
            Could not reach {failed}. <button onClick={() => open(failed)}>Retry</button>
          </div>
        )}
        {!opened && (
          <div className="space-y-2 p-3 text-sm">
            {!!recent.data?.length && (
              <>
                <h2 className="font-medium">Recent URLs</h2>
                {recent.data.map((url) => (
                  <button key={url} className="block max-w-full truncate text-left" onClick={() => open(url)}>
                    {url}
                  </button>
                ))}
              </>
            )}
            <h2 className="font-medium">Local servers</h2>
            {servers.isFetching && !servers.data ? (
              <p>Looking for servers…</p>
            ) : (
              !servers.data?.length && <p>No local servers found in this worktree.</p>
            )}
            {servers.data?.map((server) => (
              <button
                key={server.port}
                className="block rounded border border-border px-3 py-2"
                onClick={() => open(`http://localhost:${server.port}`)}
              >
                localhost:{server.port} · {server.command}
              </button>
            ))}
          </div>
        )}
      </div>
    </section>
  );
}

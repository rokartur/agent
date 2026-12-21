// An MCP App in the thread, as T3 Code's McpAppFrame shows it. The app's HTML runs in a frame served from 127.0.0.1
// (ade/tauri/src/local_page.rs): another origin than the app's own, sandboxed without same-origin, popups or any
// permission, so it reaches neither the app's IPC nor the user's data. The bridge (mcp-app-host.ts) answers only the
// document that proved it is the one served (mcp-app-link.ts). A link opens only from a click in the app, a message
// reaches the thread only once the user accepts it, and full screen only follows a click.

import { Button } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { releaseMcpApp, serveMcpApp } from "./browser-ipc";
import { attachToComposer } from "./composer-attachments";
import { Icon, IconButton } from "./icon";
import { appVersion, openLink } from "./ipc";
import {
  clampMcpAppHeight,
  MCP_APP_COLOR_SCHEME_PARAM,
  MCP_APP_DEFAULT_HEIGHT,
  MCP_APP_MAX_HEIGHT,
  MCP_APP_MAX_HTML_BYTES,
  MCP_APP_THEME_SOURCES,
  mcpAppDocument,
  mcpAppStyleVariables,
  type McpApp,
} from "./mcp-app";
import {
  makeMcpAppHost,
  McpAppRefusal,
  type McpAppDisplayMode,
  type McpAppHost,
  type McpAppHostContext,
} from "./mcp-app-host";
import { attachMcpAppLink, type McpAppStop } from "./mcp-app-link";

type Phase =
  | { kind: "starting" }
  | { kind: "running"; url: string; src: string; proof: string; version: string }
  | { kind: "stopped"; reason: McpAppStop | "failed"; detail?: string }
  | { kind: "closed" };

const message = (cause: unknown) => (cause instanceof Error ? cause.message : String(cause));

/** The secret only the served document and this frame know: 128 random bits as hex. */
export function newProof(fill: (bytes: Uint8Array<ArrayBuffer>) => unknown = (bytes) => crypto.getRandomValues(bytes)) {
  const bytes = new Uint8Array(new ArrayBuffer(16));
  fill(bytes);
  return Array.from(bytes, (byte) => byte.toString(16).padStart(2, "0")).join("");
}

/** The frame's address: the served document, with the color scheme it draws in before the bridge says more. */
export function frameSource(url: string, dark: boolean) {
  const source = new URL(url);
  source.searchParams.set(MCP_APP_COLOR_SCHEME_PARAM, dark ? "dark" : "light");
  return source.toString();
}

/** What the host tells the app about where it shows. */
export function mcpAppHostContext(input: {
  dark: boolean;
  theme: Readonly<Record<string, string>>;
  mode: McpAppDisplayMode;
  width: number;
  height: number;
  locale?: string;
  timeZone?: string;
}): McpAppHostContext {
  const width = Math.max(0, Math.round(input.width));
  return {
    theme: input.dark ? "dark" : "light",
    styles: { variables: mcpAppStyleVariables(input.theme) },
    displayMode: input.mode,
    availableDisplayModes: ["inline", "fullscreen"],
    containerDimensions:
      input.mode === "fullscreen"
        ? { width, height: Math.max(0, Math.round(input.height)) }
        : { width, maxHeight: MCP_APP_MAX_HEIGHT },
    platform: "desktop",
    ...(input.locale ? { locale: input.locale } : {}),
    ...(input.timeZone ? { timeZone: input.timeZone } : {}),
    deviceCapabilities: { touch: false, hover: true },
  };
}

/** Why an app is not showing, in the words the frame uses. */
export function stoppedCopy(reason: McpAppStop | "failed", detail?: string) {
  if (reason === "missing") return "The app's page did not start.";
  if (reason === "navigated") return "The app left its page.";
  return detail ? `The app could not start: ${detail}` : "The app could not start.";
}

const isDark = () => document.documentElement.dataset.theme === "dark";

function readTheme(): Record<string, string> {
  const style = getComputedStyle(document.documentElement);
  return Object.fromEntries(MCP_APP_THEME_SOURCES.map((name) => [name, style.getPropertyValue(name)]));
}

/** The notice in the app's place while it is not running. */
export function McpAppNotice({
  phase,
  server,
  onReload,
}: {
  phase: Exclude<Phase, { kind: "running" }>;
  server: string;
  onReload: () => void;
}) {
  if (phase.kind === "starting")
    return (
      <p role="status" className="flex items-center gap-2 p-3 text-xs text-secondary">
        <Icon name="loader-circle" className="size-3.5 animate-spin" />
        {`Starting ${server}…`}
      </p>
    );
  const text = phase.kind === "closed" ? "The app is closed." : stoppedCopy(phase.reason, phase.detail);
  return (
    <div
      role={phase.kind === "closed" ? "status" : "alert"}
      className="flex items-center gap-2 p-3 text-xs text-secondary"
    >
      <Icon name={phase.kind === "closed" ? "info" : "triangle-alert"} className="size-3.5" />
      <span className="min-w-0 flex-1">{text}</span>
      <Button variant="secondary" size="sm" onClick={onReload}>
        {phase.kind === "closed" ? "Show app" : "Reload app"}
      </Button>
    </div>
  );
}

export function McpAppFrame({
  app,
  session,
  onOpenLink,
  onSendMessage,
}: {
  app: McpApp;
  /** The session whose composer a message the user accepted goes to, when nothing sends it. */
  session?: string;
  /** Opens a link the user clicked in the app; the user's browser without it. */
  onOpenLink?: (url: string) => void;
  /** Sends a message the user accepted to the thread; without it the message is attached to the composer. */
  onSendMessage?: (text: string) => Promise<void>;
}) {
  const [attempt, setAttempt] = useState(0);
  const [closed, setClosed] = useState(false);
  const [phase, setPhase] = useState<Phase>({ kind: "starting" });
  const [height, setHeight] = useState(MCP_APP_DEFAULT_HEIGHT);
  const [mode, setMode] = useState<McpAppDisplayMode>("inline");
  const [asking, setAsking] = useState<{ text: string; answer: (yes: boolean) => void } | null>(null);
  const frame = useRef<HTMLIFrameElement>(null);
  const box = useRef<HTMLDivElement>(null);
  const host = useRef<McpAppHost | null>(null);
  /** Answers the question the user has open, if any. */
  const question = useRef<((yes: boolean) => void) | null>(null);
  const live = useRef({ app, mode, session, onOpenLink, onSendMessage });
  live.current = { app, mode, session, onOpenLink, onSendMessage };

  // Serve the document, again for a reload; the route goes when the frame does.
  const csp = JSON.stringify(app.csp ?? null);
  useEffect(() => {
    if (closed) {
      setPhase({ kind: "closed" });
      return;
    }
    let gone = false;
    let served: string | undefined;
    setPhase({ kind: "starting" });
    const proof = newProof();
    const page = mcpAppDocument(app.html, app.csp, proof);
    if (new TextEncoder().encode(page).byteLength > MCP_APP_MAX_HTML_BYTES) {
      setPhase({ kind: "stopped", reason: "failed", detail: "it is larger than 5 MB." });
      return;
    }
    void Promise.all([serveMcpApp(page, app.csp), appVersion().catch(() => "")]).then(
      ([{ url }, version]) => {
        if (gone) {
          void releaseMcpApp(url).catch(() => undefined);
          return;
        }
        served = url;
        // The address stays as it is: a frame that loads another one has left the document the bridge trusts.
        setPhase({ kind: "running", url, src: frameSource(url, isDark()), proof, version });
      },
      (cause: unknown) => {
        if (!gone) setPhase({ kind: "stopped", reason: "failed", detail: message(cause) });
      },
    );
    return () => {
      gone = true;
      if (served) void releaseMcpApp(served).catch(() => undefined);
    };
    // `csp` stands for `app.csp`, which a re-render hands over as a new object.
    // oxlint-disable-next-line react-hooks/exhaustive-deps
  }, [app.html, csp, attempt, closed]);

  // The bridge to the document just served; it ends with the document, the frame or a reload.
  useLayoutEffect(() => {
    const element = frame.current;
    if (phase.kind !== "running" || !element) return;
    let bridge: McpAppHost | undefined;
    /**
     * Set once this document's bridge ends: the app closed, reloaded or replaced. The document then says goodbye as
     * the frame lets it go, which is no reason to show the app as stopped, nor to drop the bridge of the next one.
     */
    let leaving = false;
    const ask = (text: string) =>
      new Promise<boolean>((resolve) => {
        // One question at a time: a message that comes while the user decides on another is declined.
        if (question.current) {
          resolve(false);
          return;
        }
        const answer = (yes: boolean) => {
          question.current = null;
          setAsking(null);
          resolve(yes);
        };
        question.current = answer;
        setAsking({ text, answer });
      });
    const link = attachMcpAppLink(
      element,
      phase.proof,
      (data) => bridge?.receive(data),
      (reason) => {
        bridge?.dispose();
        if (leaving) return;
        host.current = null;
        setMode("inline");
        setPhase({ kind: "stopped", reason });
      },
    );
    bridge = makeMcpAppHost({
      csp: live.current.app.csp,
      hostVersion: phase.version,
      post: link.post,
      hostContext: () =>
        mcpAppHostContext({
          dark: isDark(),
          theme: readTheme(),
          mode: live.current.mode,
          width: box.current?.clientWidth ?? 0,
          height: box.current?.clientHeight ?? 0,
          locale: navigator.language,
          timeZone: Intl.DateTimeFormat().resolvedOptions().timeZone,
        }),
      openLink: async (url) => {
        // The frame has the focus and the user just clicked or typed in it: an app cannot open pages by itself.
        if (document.activeElement !== element || !navigator.userActivation?.isActive)
          throw new McpAppRefusal("Links open only from a click in the app.");
        const open = live.current.onOpenLink;
        if (open) open(url);
        else await openLink("", url);
      },
      sendMessage: async (text) => {
        const { onSendMessage: send, session: target } = live.current;
        if (!send && !target) throw new McpAppRefusal("Messages are not available here.");
        if (!(await ask(text))) throw new McpAppRefusal("Declined by the user.");
        if (send) return send(text);
        const name = `message-from-${slug(live.current.app.server)}.md`;
        attachToComposer(target!, [new File([text], name, { type: "text/markdown" })]);
      },
      requestDisplayMode: async (next) => {
        const other = document.querySelector("[data-mcp-app-fullscreen]");
        const clicked = document.activeElement === element && navigator.userActivation?.isActive === true;
        if (next === "fullscreen" && (!clicked || (other !== null && other !== box.current))) return live.current.mode;
        setMode(next);
        return next;
      },
      onRequestTeardown: () => setClosed(true),
      onSizeChanged: ({ height: next }) => {
        if (next !== undefined) setHeight(clampMcpAppHeight(next));
      },
    });
    host.current = bridge;
    bridge.setToolCall({ arguments: live.current.app.input, result: live.current.app.result });
    return () => {
      leaving = true;
      const ending = bridge;
      host.current = null;
      question.current?.(false);
      void ending.teardown().finally(() => link.dispose());
    };
  }, [phase]);

  // The call's input and result, as the thread learns them.
  useEffect(() => {
    host.current?.setToolCall({ arguments: app.input, result: app.result });
  }, [app.input, app.result]);

  // The app hears of a new theme, width or display mode.
  useEffect(() => {
    host.current?.updateHostContext();
  }, [mode]);
  useEffect(() => {
    const element = box.current;
    if (!element) return;
    const changed = () => host.current?.updateHostContext();
    const size = new ResizeObserver(changed);
    size.observe(element);
    const theme = new MutationObserver(changed);
    theme.observe(document.documentElement, { attributes: true, attributeFilter: ["data-theme", "style"] });
    return () => {
      size.disconnect();
      theme.disconnect();
    };
  }, []);

  const full = mode === "fullscreen" && phase.kind === "running";
  const title = `${app.server} · ${app.tool}`;
  return (
    <div
      ref={box}
      data-mcp-app-fullscreen={full ? "" : undefined}
      role={full ? "dialog" : undefined}
      aria-modal={full ? true : undefined}
      aria-label={full ? title : undefined}
      onKeyDown={(event) => {
        if (full && event.key === "Escape") setMode("inline");
      }}
      className={
        full
          ? "fixed inset-0 z-50 flex flex-col bg-background"
          : `my-2 flex flex-col overflow-hidden rounded-lg ${app.prefersBorder === false ? "" : "border border-border"}`
      }
    >
      <div className="flex flex-none items-center gap-1 border-b border-border-subtle px-2 py-1 text-xs text-secondary">
        <Icon name="layers" className="size-3.5" />
        <span className="min-w-0 flex-1 truncate" title={app.uri}>
          {title}
        </span>
        {full ? (
          <IconButton label="Exit full screen" icon="minimize" onClick={() => setMode("inline")} />
        ) : (
          phase.kind === "running" && <IconButton label="Close app" icon="close" onClick={() => setClosed(true)} />
        )}
        {phase.kind === "running" && !full && (
          <IconButton label="Reload app" icon="rotate-cw" onClick={() => setAttempt((count) => count + 1)} />
        )}
      </div>
      {phase.kind === "running" ? (
        <iframe
          ref={frame}
          title={`${app.server} app`}
          src={phase.src}
          sandbox="allow-scripts allow-forms"
          referrerPolicy="no-referrer"
          className={full ? "block min-h-0 w-full flex-1 border-0" : "block w-full border-0"}
          style={full ? undefined : { height }}
        />
      ) : (
        <McpAppNotice
          phase={phase}
          server={app.server}
          onReload={() => {
            setClosed(false);
            setAttempt((count) => count + 1);
          }}
        />
      )}
      <Dialog
        open={asking !== null}
        onOpenChange={(open) => {
          if (!open) asking?.answer(false);
        }}
      >
        <DialogPopup>
          <DialogHeader
            title={`Send this message from ${app.server}?`}
            description="The app wrote it. It goes to the chat as your message only if you send it."
          />
          <DialogBody>
            <div className="flex flex-col gap-3">
              <pre className="max-h-60 overflow-auto rounded-md bg-surface-muted p-2 text-xs whitespace-pre-wrap">
                {asking?.text}
              </pre>
              <div className="flex justify-end gap-2">
                <Button variant="ghost" onClick={() => asking?.answer(false)}>
                  Don't send
                </Button>
                <Button onClick={() => asking?.answer(true)}>{onSendMessage ? "Send" : "Attach to the message"}</Button>
              </div>
            </div>
          </DialogBody>
        </DialogPopup>
      </Dialog>
    </div>
  );
}

const slug = (name: string) =>
  name
    .replace(/[^a-z0-9]+/gi, "-")
    .replace(/^-|-$/g, "")
    .slice(0, 40) || "app";

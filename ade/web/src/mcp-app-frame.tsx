// An MCP App in the thread, as T3 Code's McpAppFrame shows it. The app's HTML runs in a frame served from 127.0.0.1
// (ade/host/src/local_page.rs): another origin than the app's own, sandboxed without same-origin, popups or any
// permission, so it reaches neither the app's IPC nor the user's data. The bridge (mcp-app-host.ts) answers only the
// document that proved it is the one served (mcp-app-link.ts). A link opens only from a click in the app, a message
// reaches the thread only once the user accepts it, and full screen only follows a click. When the agent connects apps
// to their server, a tool that is not read-only runs, and a file is saved, only once the user accepts that too.

import { Button } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import {
  callMcpAppTool,
  mcpAppTool,
  readMcpAppResource,
  releaseMcpApp,
  serveMcpApp,
  setMcpAppContext,
  storedMcpApp,
} from "./browser-ipc";
import { attachToComposer } from "./composer-attachments";
import { Icon, IconButton } from "./icon";
import { msg, translate, useTranslation } from "./internationalization";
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
  type McpAppToolResult,
} from "./mcp-app";
import {
  makeMcpAppHost,
  McpAppRefusal,
  mcpResourceBytes,
  type McpAppDisplayMode,
  type McpAppDownload,
  type McpAppHost,
  type McpAppHostContext,
  type McpAppServer,
} from "./mcp-app-host";
import { attachMcpAppLink, type McpAppStop } from "./mcp-app-link";

type Phase =
  | { kind: "starting" }
  | { kind: "running"; url: string; src: string; proof: string; version: string; result?: McpAppToolResult }
  | { kind: "stopped"; reason: McpAppStop | "failed"; detail?: string }
  | { kind: "closed" };

const message = (cause: unknown) => (cause instanceof Error ? cause.message : String(cause));

/** T3 Code's limit on a file an app saves. */
const MAX_DOWNLOAD_BYTES = 25 * 1024 * 1024;

/** What an app waits for the user to allow. */
type Question = { title: string; description: string; text: string; yes: string; no: string };

const wording = {
  link: (server: string, url: string): Question => ({
    title: translate("Open this link from {server}?", { server }),
    description: msg("Check the address before opening it."),
    text: url,
    yes: msg("Open link"),
    no: msg("Don't open"),
  }),
  message: (server: string, text: string, sends: boolean): Question => ({
    title: translate("Send this message from {server}?", { server }),
    description: msg("The app wrote it. It goes to the chat as your message only if you send it."),
    text,
    yes: sends ? msg("Send") : msg("Attach to the message"),
    no: msg("Don't send"),
  }),
  tool: (server: string, tool: string, args: unknown): Question => ({
    title: translate("Allow {server} to run {tool}?", { server, tool }),
    description: msg("The app asks its MCP server to run this tool, which may change something."),
    text: JSON.stringify(args, null, 2),
    yes: msg("Run tool"),
    no: msg("Don't run"),
  }),
  save: (server: string, files: McpAppDownload[]): Question => ({
    title:
      files.length === 1
        ? translate("Save this file from {server}?", { server })
        : translate("Save these files from {server}?", { server }),
    description: msg("Save only files you expect from this app."),
    text: files.map((file) => file.name).join("\n"),
    yes: msg("Save"),
    no: msg("Don't save"),
  }),
};

/** A backend command's failure as the app may read it: the bridge passes on the words of an Error alone. */
const passed = <T,>(command: Promise<T>) =>
  command.catch((cause: unknown) => {
    throw new Error(message(cause));
  });

function saveFile(name: string, bytes: Uint8Array, mimeType = "application/octet-stream") {
  const url = URL.createObjectURL(new Blob([bytes.slice()], { type: mimeType }));
  const link = document.createElement("a");
  link.href = url;
  link.download = name;
  link.click();
  setTimeout(() => URL.revokeObjectURL(url), 60_000);
}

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
  tool?: unknown;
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
    ...(input.tool === undefined ? {} : { toolInfo: { tool: input.tool } }),
  };
}

/** Why an app is not showing, in the words the frame uses. */
const tooLarge = msg("This app's page is larger than 5 MB, so Agent does not show it.");

export function stoppedCopy(reason: McpAppStop | "failed", detail?: string) {
  if (reason === "missing") return translate("The app's page did not start.");
  if (reason === "navigated") return translate("The app left its page.");
  if (detail === tooLarge) return translate(tooLarge);
  return detail
    ? translate("The app could not start: {reason}", { reason: detail })
    : translate("The app could not start.");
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
  const t = useTranslation();
  if (phase.kind === "starting")
    return (
      <p role="status" className="flex items-center gap-2 p-3 text-xs text-secondary">
        <Icon name="loader-circle" className="size-3.5 animate-spin" />
        {t("Starting {server}…", { server })}
      </p>
    );
  const text = phase.kind === "closed" ? t("The app is closed.") : stoppedCopy(phase.reason, phase.detail);
  return (
    <div
      role={phase.kind === "closed" ? "status" : "alert"}
      className="flex items-center gap-2 p-3 text-xs text-secondary"
    >
      <Icon name={phase.kind === "closed" ? "info" : "triangle-alert"} className="size-3.5" />
      <span className="min-w-0 flex-1">{text}</span>
      <Button variant="secondary" size="sm" onClick={onReload}>
        {phase.kind === "closed" ? t("Show app") : t("Reload app")}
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
  const t = useTranslation();
  const [attempt, setAttempt] = useState(0);
  const [closed, setClosed] = useState(false);
  const [phase, setPhase] = useState<Phase>({ kind: "starting" });
  const [height, setHeight] = useState(MCP_APP_DEFAULT_HEIGHT);
  const [mode, setMode] = useState<McpAppDisplayMode>("inline");
  const [asking, setAsking] = useState<(Question & { answer: (yes: boolean) => void }) | null>(null);
  /** The app's own tool as its server lists it, once the agent told. */
  const definition = useRef<unknown>(undefined);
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
    const serve = async () => {
      const saved = app.document ? await storedMcpApp(app.document) : undefined;
      const page = mcpAppDocument(saved?.html ?? app.html, app.csp, proof);
      if (new TextEncoder().encode(page).byteLength > MCP_APP_MAX_HTML_BYTES) throw new Error(tooLarge);
      const [{ url }, version] = await Promise.all([serveMcpApp(page, app.csp), appVersion().catch(() => "")]);
      return { url, version, result: saved?.result };
    };
    void serve().then(
      ({ url, version, result }) => {
        if (gone) {
          void releaseMcpApp(url).catch(() => undefined);
          return;
        }
        served = url;
        // The address stays as it is: a frame that loads another one has left the document the bridge trusts.
        setPhase({ kind: "running", url, src: frameSource(url, isDark()), proof, version, result });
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
  }, [app.html, app.document, csp, attempt, closed]);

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
    const ask = (asked: Question) =>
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
        setAsking({ ...asked, answer });
      });
    /** The user's yes to `asked`, while the app that asked is still the one shown. */
    const allow = async (asked: Question) => {
      if (!(await ask(asked))) throw new McpAppRefusal("Declined by the user.");
      if (leaving) throw new McpAppRefusal("The app was closed.");
    };
    const { server, call } = live.current.app;
    const { session: id } = live.current;
    const through: McpAppServer | undefined =
      call === undefined || id === undefined
        ? undefined
        : {
            callTool: async (name, args) => {
              const tool = await passed(mcpAppTool(id, server, name));
              if (leaving) throw new McpAppRefusal("The app was closed.");
              if (!tool.readOnly) await allow(wording.tool(server, tool.title ?? name, args));
              return passed(callMcpAppTool(id, server, name, args, !tool.readOnly));
            },
            readResource: (uri) => passed(readMcpAppResource(id, server, uri)),
            updateModelContext: (text) => passed(setMcpAppContext(id, call, text)),
          };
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
      window,
      () => {
        if (!leaving && !question.current) setMode("inline");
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
          tool: definition.current,
        }),
      ...(through ? { server: through } : {}),
      downloadFile: async (files) => {
        await allow(wording.save(server, files));
        for (const file of files) {
          let { mimeType } = file;
          let bytes = "bytes" in file ? file.bytes : undefined;
          if ("uri" in file) {
            if (!through) throw new McpAppRefusal("This agent does not connect apps to their MCP server.");
            const read = (await through.readResource(file.uri)) as { contents?: unknown[] };
            const content = read.contents?.[0] as { mimeType?: unknown } | undefined;
            bytes = mcpResourceBytes(content);
            if (typeof content?.mimeType === "string") mimeType = content.mimeType;
          }
          if (leaving) throw new McpAppRefusal("The app was closed.");
          if (bytes === undefined) throw new McpAppRefusal(`${file.name} has no contents.`);
          if (bytes.byteLength > MAX_DOWNLOAD_BYTES) throw new McpAppRefusal(`${file.name} is too large to save.`);
          saveFile(file.name, bytes, mimeType);
        }
      },
      openLink: async (url) => {
        // The frame has the focus and the user just clicked or typed in it: an app cannot open pages by itself.
        if (document.activeElement !== element || !navigator.userActivation?.isActive)
          throw new McpAppRefusal("Links open only from a click in the app.");
        await allow(wording.link(server, url));
        const open = live.current.onOpenLink;
        if (open) open(url);
        else await openLink("", url);
      },
      sendMessage: async (text) => {
        const { onSendMessage: send, session: target } = live.current;
        if (!send && !target) throw new McpAppRefusal("Messages are not available here.");
        await allow(wording.message(server, text, send !== undefined));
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
    bridge.setToolCall({ arguments: live.current.app.input, result: live.current.app.result ?? phase.result });
    // The app may run while its thread's agent does not, and then goes without its tool's definition.
    if (through)
      void mcpAppTool(id!, server, live.current.app.tool).then(
        ({ tool }) => {
          definition.current = tool;
          if (!leaving) bridge?.updateHostContext();
        },
        () => undefined,
      );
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
    // A saved page's result came with the page.
    if (!app.document) host.current?.setToolCall({ arguments: app.input, result: app.result });
  }, [app.document, app.input, app.result]);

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
          : `my-2 flex flex-col overflow-hidden rounded-panel ${app.prefersBorder === false ? "" : "border border-border"}`
      }
    >
      <div className="flex flex-none items-center gap-1 border-b border-border-subtle px-2 py-1 text-xs text-secondary">
        <Icon name="layers" className="size-3.5" />
        <span className="min-w-0 flex-1 truncate" title={app.uri}>
          {title}
        </span>
        {full ? (
          <IconButton label={t("Exit full screen")} icon="minimize" onClick={() => setMode("inline")} />
        ) : (
          phase.kind === "running" && <IconButton label={t("Close app")} icon="close" onClick={() => setClosed(true)} />
        )}
        {phase.kind === "running" && !full && (
          <IconButton label={t("Reload app")} icon="rotate-cw" onClick={() => setAttempt((count) => count + 1)} />
        )}
      </div>
      {phase.kind === "running" ? (
        <iframe
          ref={frame}
          title={t("{server} app", { server: app.server })}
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
          <DialogHeader title={asking?.title ?? ""} description={t(asking?.description ?? "")} />
          <DialogBody>
            <div className="flex flex-col gap-3">
              <pre className="max-h-60 overflow-auto rounded-md bg-surface-muted p-2 text-xs whitespace-pre-wrap">
                {asking?.text}
              </pre>
              <div className="flex justify-end gap-2">
                <Button variant="ghost" onClick={() => asking?.answer(false)}>
                  {asking && t(asking.no)}
                </Button>
                <Button onClick={() => asking?.answer(true)}>{asking && t(asking.yes)}</Button>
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

// A thread's Device panel, as T3 Code's: every host's simulators, emulators and phones, and an open device's live
// screen with Home, Back, Recents, rotate, screenshot and power, taps, swipes and typing, and the Tools drawer.
// Nothing runs for devices until "Use devices" is on. A screen streams only while this panel shows it; closing the
// panel or its device stops the stream and leaves the device running.
import { AlertContent, AlertDescription, AlertDismiss, AlertIcon, AlertRoot, AlertTitle } from "@rokartur/ui/alert";
import { Badge } from "@rokartur/ui/badge";
import { Button } from "@rokartur/ui/button";
import { SelectControl, SelectPopup, SelectRoot, SelectTrigger } from "@rokartur/ui/select";
import { Switch } from "@rokartur/ui/switch";
import { useHotkey } from "@tanstack/react-hotkeys";
import { useQueryClient } from "@tanstack/react-query";
import { useEffect, useRef, useState, type PointerEvent, type ReactNode, type RefObject } from "react";
import type { IconName } from "../icons";
import { notify } from "./add-project-toasts";
import { isMac } from "./browser-keys";
import {
  DEVICE_QUERY,
  deviceClose,
  deviceConfigure,
  deviceInput,
  deviceOpen,
  deviceRefresh,
  deviceScreenshot,
  deviceShutdown,
  openDeviceStream,
  useDeviceState,
  type DeviceButton,
  type DeviceInput,
  type DeviceSession,
  type DeviceState,
  type DeviceSummary,
  type HostSummary,
} from "./device-ipc";
import {
  booting,
  gesture,
  hostStatus,
  incompleteNote,
  keyInput,
  pasteChord,
  pastedText,
  platformName,
  screenLabel,
  screenPoint,
  sections,
  sessionDevice,
  threadSessions,
  type Point,
} from "./device-model";
import { DeviceTools, rotateDevice, useDeviceDetail } from "./device-tools";
import { Icon } from "./icon";
import "./device-panel.css";
import { useTranslation } from "./internationalization";

/** The panel's tab kind beside a thread's chat. */
export const DEVICE_TAB = "device";

type Props = {
  threadId: string;
  /** False while another tab covers the panel: its stream stops until it shows again. */
  active?: boolean;
  /** Shown over the chat, as T3 Code shows a device an agent opened. */
  floating?: boolean;
  onFloat?: (floating: boolean) => void;
  /** Closes the panel. Its devices keep running. */
  onClose?: () => void;
};

function ToolButton({
  label,
  icon,
  onClick,
  pressed,
  disabled,
}: {
  label: string;
  icon: IconName;
  onClick: () => void;
  pressed?: boolean;
  disabled?: boolean;
}) {
  return (
    <Button
      variant="ghost"
      size="icon-sm"
      aria-label={label}
      title={label}
      aria-pressed={pressed}
      disabled={disabled}
      onClick={onClick}
    >
      <Icon name={icon} />
    </Button>
  );
}

function Problem({ title, text, onDismiss }: { title: string; text: string; onDismiss?: () => void }) {
  const t = useTranslation();
  return (
    <AlertRoot tone="danger" onDismiss={onDismiss}>
      <AlertIcon />
      <AlertContent>
        <AlertTitle>{title}</AlertTitle>
        <AlertDescription>{text}</AlertDescription>
      </AlertContent>
      {onDismiss && <AlertDismiss aria-label={t("Dismiss device error")} />}
    </AlertRoot>
  );
}

export function DevicePanel({ threadId, active = true, floating = false, onFloat, onClose }: Props) {
  const t = useTranslation();
  const ref = useRef<HTMLElement>(null);
  const client = useQueryClient();
  const state = useDeviceState();
  const [error, setError] = useState("");
  const [shown, setShown] = useState<string | null>(null);
  const view = state.data;
  // A change's own answer may be older than an event heard meanwhile, so the state is asked for again.
  const reread = () => void client.invalidateQueries({ queryKey: DEVICE_QUERY });
  /** Runs a change and shows its error over the panel. */
  const run = async <T,>(work: Promise<T>) => {
    try {
      const done = await work;
      setError("");
      return done;
    } catch (failure) {
      setError(String(failure));
      return undefined;
    }
  };
  // Devices that are on are listed once the panel first shows, then on Refresh and when a device starts or stops.
  const listed = view?.enabled && view.listed_at !== null;
  const busy = view?.hosts.some((host) => host.status === "starting");
  useEffect(() => {
    if (active && view?.enabled && !listed && !busy) void run(deviceRefresh()).then((next) => next && reread());
    // oxlint-disable-next-line react-hooks/exhaustive-deps -- listing starts on these, not on every state
  }, [active, view?.enabled, listed]);

  if (state.isPending) {
    return (
      <section ref={ref} aria-label={t("Device")} className="device-panel">
        <p role="status" className="p-4 text-sm text-secondary">
          {t("Reading devices…")}
        </p>
      </section>
    );
  }
  if (!view) {
    return (
      <section ref={ref} aria-label={t("Device")} className="device-panel p-3">
        <Problem title={t("Device support could not start.")} text={String(state.error)} />
      </section>
    );
  }
  const sessions = threadSessions(view, threadId);
  const session = sessions.find((entry) => `${entry.host}/${entry.device}` === shown) ?? sessions.at(-1);
  return (
    <section ref={ref} aria-label={t("Device")} className="device-panel" data-floating={floating || undefined}>
      {view.notice && (
        <div className="p-3">
          <Problem title={t("Device settings could not be read")} text={view.notice} />
        </div>
      )}
      {error && (
        <div className="p-3 pb-0">
          <Problem title={t("Device error")} text={error} onDismiss={() => setError("")} />
        </div>
      )}
      {!view.enabled ? (
        <DeviceSetup
          onEnable={(agents) =>
            void run(deviceConfigure({ enabled: true, agent_access: agents, onboarding_completed: true })).then(
              (next) => next && reread(),
            )
          }
          disabled={!!view.notice}
        />
      ) : session ? (
        <OpenDevice
          key={`${session.host}/${session.device}`}
          panel={ref}
          view={view}
          session={session}
          sessions={sessions}
          active={active}
          floating={floating}
          onFloat={onFloat}
          onPick={setShown}
          onClose={onClose}
          run={run}
          reread={reread}
        />
      ) : (
        <DeviceList
          panel={ref}
          view={view}
          threadId={threadId}
          active={active}
          onClose={onClose}
          run={run}
          reread={reread}
        />
      )}
    </section>
  );
}

type Run = <T>(work: Promise<T>) => Promise<T | undefined>;

function DeviceSetup({ onEnable, disabled }: { onEnable: (agents: boolean) => void; disabled: boolean }) {
  const t = useTranslation();
  const [agents, setAgents] = useState(false);
  return (
    <div className="flex flex-col gap-3 p-4 text-sm">
      <h2 className="text-base font-medium">{t("Set up devices")}</h2>
      <p className="text-secondary">
        {t("Review what runs on this environment before using simulators and emulators.")}
      </p>
      <ul className="flex list-disc flex-col gap-1 pl-5 text-secondary">
        <li>{t("iOS Simulators: Xcode's simctl lists, starts and shows them.")}</li>
        <li>{t("Android Emulators and phones: adb and the Android Emulator of the Android SDK.")}</li>
        <li>
          {t(
            "Taps and typing on iOS Simulators go through AXe or idb when one is installed. Nothing is installed for you.",
          )}
        </li>
        <li>{t("Nothing runs until you turn this on, and a phone is never powered off from here.")}</li>
      </ul>
      <Switch checked={agents} onCheckedChange={setAgents} label={t("Allow agent control")} />
      <p className="text-secondary">
        {t("Leave this off to keep manual device controls without giving agents access.")}
      </p>
      <div>
        <Button variant="primary" disabled={disabled} onClick={() => onEnable(agents)}>
          {t("Use devices")}
        </Button>
      </div>
    </div>
  );
}

function HostHeader({ host, onRetry }: { host: HostSummary; onRetry: () => void }) {
  const t = useTranslation();
  const note = incompleteNote(host, t);
  const missing = host.platforms.filter((platform) => !platform.available);
  return (
    <div className="flex flex-col gap-1">
      <div className="flex items-center gap-2">
        <h3 className="flex-1 truncate text-xs font-medium text-secondary">{host.label}</h3>
        <Badge tone={host.status === "failed" ? "danger" : host.status === "ready" ? "success" : "neutral"} size="sm">
          {hostStatus(host, t)}
        </Badge>
        {host.status === "failed" && (
          <Button
            size="sm"
            variant="ghost"
            aria-label={t("Retry device discovery on {name}", { name: host.label })}
            onClick={onRetry}
          >
            {t("Retry")}
          </Button>
        )}
      </div>
      {host.status === "failed" && host.detail && <p className="text-xs text-danger">{host.detail}</p>}
      {host.status === "ready" && (note || host.detail) && (
        <p className="whitespace-pre-line text-xs text-warning">{[note, host.detail].filter(Boolean).join("\n")}</p>
      )}
      {host.status === "ready" &&
        missing.map((platform) => (
          <p key={platform.platform} className="text-xs text-secondary">
            {platformName(platform.platform)} {t("unavailable")}
            {platform.reason ? `: ${platform.reason}` : ""}
          </p>
        ))}
    </div>
  );
}

function DeviceList({
  panel,
  view,
  threadId,
  active,
  onClose,
  run,
  reread,
}: {
  panel: RefObject<HTMLElement | null>;
  view: DeviceState;
  threadId: string;
  active: boolean;
  onClose?: () => void;
  run: Run;
  reread: () => void;
}) {
  const t = useTranslation();
  const refreshing = view.hosts.some((host) => host.status === "starting");
  const refresh = (host?: string) => void run(deviceRefresh(host)).then((next) => next && reread());
  useHotkey(
    "Mod+Shift+R",
    (event) => {
      event.preventDefault();
      refresh();
    },
    { target: panel, enabled: active },
  );
  const running = view.devices.filter((device) => device.booted && !device.physical);
  const open = (device: DeviceSummary) => void run(deviceOpen(threadId, device.host, device.id));
  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <header className="flex items-center gap-1 border-b border-border px-3 py-2">
        <h2 className="flex-1 text-sm font-medium">{t("Devices")}</h2>
        <ToolButton label={t("Refresh devices")} icon="refresh-cw" disabled={refreshing} onClick={() => refresh()} />
        {running.length > 1 && (
          <Button
            size="sm"
            variant="ghost"
            onClick={() => void Promise.all(running.map((device) => run(deviceShutdown(device.host, device.id))))}
          >
            {t("Stop all devices")}
          </Button>
        )}
        {onClose && <ToolButton label={t("Close device panel")} icon="close" onClick={onClose} />}
      </header>
      <div className="flex min-h-0 flex-1 flex-col gap-4 overflow-y-auto p-3">
        {refreshing && view.devices.length === 0 && (
          <p role="status" className="text-sm text-secondary">
            {t("Finding devices…")}
          </p>
        )}
        {view.hosts.map((host) => {
          const devices = view.devices.filter((device) => device.host === host.id);
          if (host.status === "idle" && devices.length === 0) return null;
          return (
            <section key={host.id} aria-label={host.label} className="flex flex-col gap-2">
              <HostHeader host={host} onRetry={() => refresh(host.id)} />
              {sections(devices).map((section) => (
                <div key={section.title} className="flex flex-col gap-1">
                  <h4 className="text-xs text-secondary">{t(section.title)}</h4>
                  <ul className="flex flex-col">
                    {section.devices.map((device) => (
                      <DeviceRow
                        key={device.id}
                        device={device}
                        starting={booting(view, device)}
                        onOpen={() => open(device)}
                        onStop={() => void run(deviceShutdown(device.host, device.id)).then((next) => next && reread())}
                      />
                    ))}
                  </ul>
                </div>
              ))}
            </section>
          );
        })}
        {!refreshing && view.listed_at !== null && view.devices.length === 0 && (
          <p className="text-sm text-secondary">{t("No simulators or emulators were found on this environment.")}</p>
        )}
      </div>
    </div>
  );
}

function DeviceRow({
  device,
  starting,
  onOpen,
  onStop,
}: {
  device: DeviceSummary;
  starting: boolean;
  onOpen: () => void;
  onStop: () => void;
}) {
  const t = useTranslation();
  return (
    <li className="flex min-h-9 items-center gap-2 rounded-md px-2 py-1 transition-colors hover:bg-hover">
      <span className="min-w-0 flex-1 truncate text-sm">
        {device.name}
        {device.version && <span className="ml-2 text-xs text-secondary">{device.version}</span>}
      </span>
      {starting ? (
        <span role="status" className="text-xs text-secondary">
          {t("Starting device…")}
        </span>
      ) : (
        <>
          {device.booted && !device.physical && (
            <ToolButton label={t("Stop {name}", { name: device.name })} icon="square" onClick={onStop} />
          )}
          <Button
            size="sm"
            variant={device.booted ? "secondary" : "ghost"}
            aria-label={
              device.booted ? t("Open {name}", { name: device.name }) : t("Start {name}", { name: device.name })
            }
            onClick={onOpen}
          >
            {device.booted ? t("Open") : t("Start")}
          </Button>
        </>
      )}
    </li>
  );
}

type Status =
  | { kind: "connecting" }
  | { kind: "live" }
  | { kind: "stalled"; reason: string }
  | { kind: "ended"; reason: string | null };

function OpenDevice({
  panel,
  view,
  session,
  sessions,
  active,
  floating,
  onFloat,
  onPick,
  onClose,
  run,
  reread,
}: {
  panel: RefObject<HTMLElement | null>;
  view: DeviceState;
  session: DeviceSession;
  sessions: DeviceSession[];
  active: boolean;
  floating: boolean;
  onFloat?: (floating: boolean) => void;
  onPick: (key: string) => void;
  onClose?: () => void;
  run: Run;
  reread: () => void;
}) {
  const t = useTranslation();
  const device = sessionDevice(view, session) ?? {
    host: session.host,
    id: session.device,
    platform: session.platform,
    name: session.device,
    version: "",
    booted: true,
    physical: false,
  };
  const detail = useDeviceDetail(device.host, device.id);
  const input = detail.data?.input;
  const supports = detail.data?.supports ?? [];
  const [tools, setTools] = useState(false);
  const [saving, setSaving] = useState(false);
  const [saved, setSaved] = useState("");
  // Each input is its own call, and the app runs calls side by side, so one is sent only once the last is done: typed
  // text reaches the device before the Enter after it, and a tap before the Home press after it.
  const inputs = useRef<Promise<unknown>>(Promise.resolve());
  const send = (gestureInput: DeviceInput) => {
    inputs.current = inputs.current.then(() => run(deviceInput(device.host, device.id, gestureInput)));
  };
  const button = (name: DeviceButton) => send({ type: "button", button: name });
  const save = async () => {
    setSaving(true);
    const shot = await run(deviceScreenshot(device.host, device.id));
    setSaving(false);
    if (shot?.path) setSaved(t("Saved to {path}", { path: shot.path }));
  };
  useHotkey(
    "Mod+S",
    (event) => {
      event.preventDefault();
      void save();
    },
    { target: panel, enabled: active },
  );
  useHotkey(
    "Mod+Shift+H",
    (event) => {
      event.preventDefault();
      if (input?.buttons.includes("home")) button("home");
    },
    { target: panel, enabled: active },
  );
  const close = (shutdown: boolean) =>
    void run(deviceClose(session.thread, session.host, session.device, shutdown)).then((next) => next && reread());
  const has = (name: DeviceButton) => !!input?.buttons.includes(name);
  const hosts = view.hosts.length > 1 ? view.hosts.find((host) => host.id === device.host)?.label : undefined;
  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <header className="flex items-center gap-0.5 border-b border-border px-2 py-1.5">
        <ToolButton label={t("All devices")} icon="arrow-left" onClick={() => close(false)} />
        <div className="min-w-0 flex-1 px-1">
          {sessions.length > 1 ? (
            <SelectRoot
              label={t("Device")}
              options={sessions.map((entry) => ({
                value: `${entry.host}/${entry.device}`,
                label: sessionDevice(view, entry)?.name ?? entry.device,
              }))}
              value={`${session.host}/${session.device}`}
              onValueChange={onPick}
            >
              <SelectControl>
                <SelectTrigger aria-label={t("Device: {name}", { name: device.name })} className="w-auto gap-1 px-2" />
                <SelectPopup />
              </SelectControl>
            </SelectRoot>
          ) : (
            <p className="truncate text-sm font-medium" title={device.name}>
              {device.name}
              <span className="ml-2 text-xs font-normal text-secondary">
                {[platformName(device.platform), device.version, hosts].filter(Boolean).join(" · ")}
              </span>
            </p>
          )}
        </div>
        {has("home") && <ToolButton label={t("Home")} icon="layout-dashboard" onClick={() => button("home")} />}
        {has("back") && <ToolButton label={t("Back")} icon="chevron-left" onClick={() => button("back")} />}
        {has("recents") && <ToolButton label={t("Recent apps")} icon="square" onClick={() => button("recents")} />}
        {input?.rotate && <RotateButton host={device.host} device={device.id} run={run} />}
        <ToolButton
          label={saving ? t("Saving…") : t("Save screenshot")}
          icon="camera"
          disabled={saving}
          onClick={() => void save()}
        />
        {supports.length > 0 && (
          <ToolButton label={t("Tools")} icon="settings-2" pressed={tools} onClick={() => setTools(!tools)} />
        )}
        {onFloat && (
          <ToolButton
            label={floating ? t("Dock device panel") : t("Float device over chat")}
            icon="window-restore"
            pressed={floating}
            onClick={() => onFloat(!floating)}
          />
        )}
        {!device.physical && input?.power_off !== false && (
          <ToolButton label={t("Power off device")} icon="circle-x" onClick={() => close(true)} />
        )}
        {onClose && <ToolButton label={t("Close device panel")} icon="close" onClick={onClose} />}
      </header>
      {saved && (
        <p role="status" className="px-3 pt-2 text-xs text-secondary">
          {saved}
        </p>
      )}
      <div className="relative flex min-h-0 flex-1">
        <Screen
          device={device}
          thread={session.thread}
          active={active}
          touch={!!input?.touch}
          text={!!input?.text}
          reason={input?.reason ?? null}
          onInput={send}
        />
        {tools && detail.data && <DeviceTools device={device} detail={detail.data} onClose={() => setTools(false)} />}
      </div>
    </div>
  );
}

function RotateButton({ host, device, run }: { host: string; device: string; run: Run }) {
  const t = useTranslation();
  const client = useQueryClient();
  return (
    <ToolButton
      label={t("Rotate device")}
      icon="rotate-cw"
      onClick={() =>
        void run(rotateDevice(host, device)).then(
          (next) => next && client.setQueryData(["device-detail", host, device], next),
        )
      }
    />
  );
}

/** The device's live screen: frames drawn as they come, touches and keys sent back. */
function Screen({
  device,
  thread,
  active,
  touch,
  text,
  reason,
  onInput,
}: {
  device: DeviceSummary;
  thread: string;
  active: boolean;
  touch: boolean;
  text: boolean;
  reason: string | null;
  onInput: (input: DeviceInput) => void;
}) {
  const t = useTranslation();
  const canvas = useRef<HTMLCanvasElement>(null);
  const [status, setStatus] = useState<Status>({ kind: "connecting" });
  const [attempt, setAttempt] = useState(0);
  const start = useRef<(Point & { at: number }) | null>(null);
  const typed = useRef({ text: "", timer: 0 });
  useEffect(() => {
    if (!active) return;
    setStatus({ kind: "connecting" });
    let drawing = Promise.resolve();
    const stream = openDeviceStream(
      thread,
      device.host,
      device.id,
      (frame) => {
        // Frames are drawn in order; one that arrives while the last decodes waits for it.
        drawing = drawing.then(async () => {
          const target = canvas.current;
          if (!target) return;
          const bitmap = await createImageBitmap(
            new Blob([frame.bytes as Uint8Array<ArrayBuffer>], { type: frame.type }),
          );
          if (target.width !== frame.width || target.height !== frame.height) {
            target.width = frame.width;
            target.height = frame.height;
          }
          target.getContext("2d")?.drawImage(bitmap, 0, 0);
          bitmap.close();
          target.dataset.frame = String(frame.seq);
          setStatus((now) => (now.kind === "live" ? now : { kind: "live" }));
        });
      },
      (event) => {
        if (event.kind === "stalled") setStatus({ kind: "stalled", reason: event.reason });
        else if (event.kind === "resumed") setStatus({ kind: "live" });
        else if (event.kind === "ended") setStatus({ kind: "ended", reason: event.reason });
      },
    );
    stream.ready.catch((error: unknown) => setStatus({ kind: "ended", reason: String(error) }));
    return () => stream.stop();
  }, [active, thread, device.host, device.id, attempt]);
  const flush = () => {
    window.clearTimeout(typed.current.timer);
    if (typed.current.text) onInput({ type: "text", text: typed.current.text });
    typed.current.text = "";
  };
  const paste = (raw: string) => {
    flush();
    for (const piece of pastedText(raw)) onInput({ type: "text", text: piece });
  };
  const point = (event: PointerEvent<HTMLCanvasElement>) =>
    screenPoint(event.clientX, event.clientY, event.currentTarget.getBoundingClientRect());
  return (
    <div className="device-screen">
      <canvas
        ref={canvas}
        width={1}
        height={2}
        tabIndex={0}
        aria-label={screenLabel(device, t)}
        aria-describedby={`device-status-${device.id}`}
        data-live={status.kind === "live" || undefined}
        onPointerDown={(event) => {
          if (!touch || event.button !== 0) return;
          const at = point(event);
          if (!at) return;
          event.currentTarget.setPointerCapture(event.pointerId);
          event.currentTarget.focus();
          start.current = { ...at, at: event.timeStamp };
        }}
        onPointerUp={(event) => {
          const from = start.current;
          start.current = null;
          if (!from) return;
          const rect = event.currentTarget.getBoundingClientRect();
          const x = Math.min(1, Math.max(0, (event.clientX - rect.left) / rect.width));
          const y = Math.min(1, Math.max(0, (event.clientY - rect.top) / rect.height));
          flush();
          onInput(gesture(from, { x, y, at: event.timeStamp }));
        }}
        onPointerCancel={() => {
          start.current = null;
        }}
        onKeyDown={(event) => {
          if (!text && !touch) return;
          if (text && isMac() && pasteChord(event)) {
            event.preventDefault();
            void navigator.clipboard
              .readText()
              .then(paste)
              .catch(() =>
                notify({ type: "warning", title: t("Could not paste. Check clipboard access and try again.") }),
              );
            return;
          }
          const sent = keyInput(event);
          if (!sent) return;
          event.preventDefault();
          if ("text" in sent) {
            if (!text) return;
            typed.current.text += sent.text;
            window.clearTimeout(typed.current.timer);
            typed.current.timer = window.setTimeout(flush, 150);
          } else {
            flush();
            onInput({ type: "key", key: sent.key });
          }
        }}
        onPaste={(event) => {
          // As in T3 Code, Cmd+V, Ctrl+V or Shift+Insert over the screen types the pasted text on the device.
          if (!text) return;
          event.preventDefault();
          paste(event.clipboardData.getData("text/plain"));
        }}
        onBlur={flush}
      />
      <StatusLine
        id={`device-status-${device.id}`}
        status={status}
        reason={touch ? null : reason}
        onReconnect={() => setAttempt(attempt + 1)}
      />
    </div>
  );
}

function StatusLine({
  id,
  status,
  reason,
  onReconnect,
}: {
  id: string;
  status: Status;
  reason: string | null;
  onReconnect: () => void;
}) {
  const t = useTranslation();
  let line: ReactNode = null;
  if (status.kind === "connecting") line = t("Connecting video…");
  if (status.kind === "stalled") line = `${t("Waiting for device video…")} ${status.reason}`;
  if (status.kind === "ended")
    line = (
      <>
        {status.reason ? `${t("Stream failed.")} ${status.reason}` : t("Stream stopped.")}{" "}
        <Button size="sm" variant="ghost" onClick={onReconnect}>
          {t("Reconnect")}
        </Button>
      </>
    );
  return (
    <p id={id} role="status" className="device-status">
      {line}
      {reason && <span className="block">{reason}</span>}
    </p>
  );
}

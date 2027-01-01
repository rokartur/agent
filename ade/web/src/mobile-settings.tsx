// Settings of the paired device (MOB-03): the connection and what the computer allows, the Return key, appearance,
// what the device keeps, widgets, startup crashes and the build. Each is about this device only; the computer's own
// settings stay in its window and are never changed from here.
import { Button } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { Input } from "@rokartur/ui/input";
import { Kbd } from "@rokartur/ui/kbd";
import { SearchField } from "@rokartur/ui/search-field";
import { SegmentedControlList, SegmentedControlRoot } from "@rokartur/ui/segmented-control";
import { useMediaPrefs, savePrefs } from "./media-prefs";
import { browserRecorderAvailable } from "./browser-audio";
import { Switch } from "@rokartur/ui/switch";
import { useToastStack } from "@rokartur/ui/toast-stack";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { invoke } from "@tauri-apps/api/core";
import { useEffect, useState, type ReactNode } from "react";
import { AppearancePage } from "./appearance-page";
import { Icon } from "./icon";
import type { IconName } from "../icons";
import { crashReport, type Crash } from "./mobile-crash";
import { isApple, shortcutLabel, type KeyCommand } from "./mobile-keys";
import { NotOffered, ScopeList, scopesOf } from "./mobile-pair";
import {
  SECURITY_NOTES,
  certificateSteps,
  computerOrigin,
  deviceLabel,
  platformOf,
  probeHttps,
  securityOf,
} from "./mobile-pairing";
import { USAGE_WIDGET, place, placedFor, prefs, unplace, usePrefs, type ReturnKey } from "./mobile-prefs";
import { back, go, useScreen, type SettingsPage } from "./mobile-routes";
import {
  ago,
  connectionLabel,
  requestPairing,
  runtime,
  useConnection,
  useIsPrivate,
  useKnown,
  useOutbox,
  useRuntime,
} from "./mobile-runtime";
import { offers } from "./mobile-transport";
import { WIDGETS_KEY, useUsageWidget, useWidgetList } from "./mobile-widget-view";
import { widgetSummary } from "./mobile-widgets";
import { ScreenTitle, StaleNote, copyText, formatBytes } from "./mobile-ui";

const PAGES: { page: SettingsPage; title: string; icon: IconName; words: string }[] = [
  {
    page: "connection",
    title: "Connection",
    icon: "network",
    words: "computer pairing access scopes https certificate forget device",
  },
  { page: "voice", title: "Voice", icon: "mic", words: "recording raw audio WAV microphone" },
  { page: "keyboard", title: "Keyboard", icon: "a-large-small", words: "return enter send newline shortcuts keys" },
  { page: "appearance", title: "Appearance", icon: "palette", words: "theme dark light colors font read aloud" },
  {
    page: "storage",
    title: "Storage and offline",
    icon: "hard-drive",
    words: "offline saved queue drafts clear space private",
  },
  { page: "widgets", title: "Widgets", icon: "layout-dashboard", words: "home cards usage checklist counter" },
  { page: "diagnostics", title: "Diagnostics", icon: "triangle-alert", words: "crash errors report logs" },
  { page: "about", title: "About", icon: "info", words: "version build" },
];

export function SettingsScreen({ page }: { page: SettingsPage | null }) {
  if (!page) return <SettingsIndex />;
  const title = PAGES.find((each) => each.page === page)?.title ?? "Settings";
  if (page === "appearance") return <Appearance />;
  return (
    <section className="m-screen" aria-labelledby="settings-title">
      <ScreenTitle backable>
        <span id="settings-title">{title}</span>
      </ScreenTitle>
      {page === "connection" && <Connection />}
      {page === "keyboard" && <Keyboard />}
      {page === "voice" && <Voice />}
      {page === "storage" && <Storage />}
      {page === "widgets" && <Widgets />}
      {page === "diagnostics" && <Diagnostics />}
      {page === "about" && <About />}
    </section>
  );
}

function Voice() {
  const media = useMediaPrefs();
  const available = browserRecorderAvailable();
  return (
    <section className="m-card" aria-label="Voice">
      <Switch
        label="Raw audio"
        checked={media.rawAudio}
        disabled={!available}
        onCheckedChange={(rawAudio) => void savePrefs({ rawAudio })}
      />
      <p className="m-hint">
        {available
          ? "Record on this device and attach a WAV file for models that accept audio. For other models, use keyboard dictation."
          : "Recording requires HTTPS or localhost and a browser with microphone support."}
      </p>
    </section>
  );
}

function SettingsIndex() {
  const [query, setQuery] = useState("");
  const words = query.trim().toLowerCase();
  const shown = PAGES.filter((each) => !words || `${each.title} ${each.words}`.toLowerCase().includes(words));
  return (
    <section className="m-screen" aria-labelledby="settings-title">
      <ScreenTitle>
        <span id="settings-title">Settings</span>
      </ScreenTitle>
      <SearchField
        label="Search settings"
        hideLabel
        placeholder="Search settings"
        value={query}
        onValueChange={setQuery}
      />
      {shown.length > 0 && (
        <ul className="m-list m-list-card" aria-label="Settings">
          {shown.map((each) => (
            <li key={each.page}>
              <button type="button" className="m-row" onClick={() => go({ name: "settings", page: each.page })}>
                <Icon name={each.icon} />
                <span className="m-row-main">
                  <span className="m-row-title">{each.title}</span>
                </span>
                <Icon name="chevron-right" />
              </button>
            </li>
          ))}
        </ul>
      )}
      {!shown.length && <p className="m-hint">No setting matches “{query}”.</p>}
    </section>
  );
}

function Section({ title, children }: { title: string; children: ReactNode }) {
  return (
    <section className="m-card" aria-label={title}>
      <h2 className="m-section-title">{title}</h2>
      {children}
    </section>
  );
}

function Fact({ label, children }: { label: ReactNode; children: ReactNode }) {
  return (
    <div className="m-fact">
      <dt>{label}</dt>
      <dd>{children}</dd>
    </div>
  );
}

function Confirm({
  title,
  description,
  action,
  run,
  close,
}: {
  title: string;
  description: string;
  action: string;
  run: () => void | Promise<void>;
  close: () => void;
}) {
  const [busy, setBusy] = useState(false);
  return (
    <Dialog open onOpenChange={(open) => !open && close()}>
      <DialogPopup className="m-sheet">
        <DialogHeader title={title} description={description} />
        <DialogBody>
          <div className="m-form-actions">
            <Button variant="ghost" onClick={close}>
              Cancel
            </Button>
            <Button
              variant="danger-solid"
              loading={busy}
              onClick={async () => {
                setBusy(true);
                try {
                  await run();
                } finally {
                  setBusy(false);
                  close();
                }
              }}
            >
              {action}
            </Button>
          </div>
        </DialogBody>
      </DialogPopup>
    </Dialog>
  );
}

function Connection() {
  const { transport, certificate } = useRuntime();
  const connection = useConnection();
  const known = useKnown();
  const { toast } = useToastStack();
  const { nextComputer } = usePrefs();
  const [address, setAddress] = useState(nextComputer);
  const destination = computerOrigin(address, location.origin);
  const warning = destination && SECURITY_NOTES[securityOf(new URL(destination))];
  const [forgetting, setForgetting] = useState(false);
  const [httpsAddress, setHttpsAddress] = useState(location.protocol === "https:" ? location.origin : "");
  const [probe, setProbe] = useState<"" | "checking" | "trusted" | "unreachable">("");
  const security = securityOf(location);
  const note = SECURITY_NOTES[security];
  const platform = platformOf(navigator.userAgent, navigator.maxTouchPoints > 0);
  const granted = scopesOf(known).filter((scope) => known?.client.scopes.includes(scope));
  const withheld = scopesOf(known).filter((scope) => !known?.client.scopes.includes(scope));
  const check = async () => {
    setProbe("checking");
    try {
      const origin = new URL(httpsAddress.trim()).origin;
      if (!origin.startsWith("https://")) throw new Error("Enter an address that starts with https://");
      setProbe(await probeHttps(origin));
    } catch (error) {
      setProbe("");
      toast({ type: "error", title: "Not an HTTPS address", description: String(error) });
    }
  };
  return (
    <>
      <Section title="Computer">
        <dl className="m-facts">
          <Fact label="Name">{known?.host.name ?? "Unknown"}</Fact>
          <Fact label="Address">{location.host}</Fact>
          <Fact label="State">{connectionLabel(connection)}</Fact>
          {known && <Fact label="This device">{known.client.label}</Fact>}
          {known && <Fact label="Paired">{ago(known.client.created)}</Fact>}
          {known && known.client.expires > 0 && (
            <Fact label="Pairing ends">
              {new Date(known.client.expires).toLocaleDateString()} unless used before then
            </Fact>
          )}
        </dl>
        {note && (
          <p className="m-banner" data-tone="warning" role="note">
            <Icon name="triangle-alert" />
            <span className="m-banner-text">{note}</span>
          </p>
        )}
      </Section>
      <Section title="Next computer">
        <p className="m-hint">
          Pair each computer in this browser. Set the next address on each one to switch with{" "}
          {shortcutLabel("cycleHost", isApple(navigator.platform, navigator.userAgent))}. Drafts stay on this site.
        </p>
        <Input
          label="Next computer address"
          placeholder="https://"
          value={address}
          inputMode="url"
          autoCapitalize="off"
          autoCorrect="off"
          onChange={(event) => setAddress(event.target.value)}
        />
        {address && !destination && (
          <p role="alert" className="m-hint">
            Enter another computer's HTTP or HTTPS address without a pairing code.
          </p>
        )}
        {warning && <p className="m-hint">{warning}</p>}
        <div className="m-form-actions">
          <Button
            variant="secondary"
            disabled={!destination || destination === nextComputer}
            onClick={() => {
              if (!destination) return;
              prefs.update({ nextComputer: destination });
              setAddress(destination);
            }}
          >
            Save address
          </Button>
          {nextComputer && (
            <Button
              variant="ghost"
              onClick={() => {
                prefs.update({ nextComputer: "" });
                setAddress("");
              }}
            >
              Remove address
            </Button>
          )}
        </div>
      </Section>
      <Section title="What this device may do">
        <ScopeList title="Allowed" scopes={granted} allowed />
        {withheld.length > 0 && <ScopeList title="Not allowed" scopes={withheld} allowed={false} />}
        <NotOffered known={known} />
        <p className="m-hint">
          The computer decides this when it makes the pairing code. Files, settings, windows and the computer's own
          tools are never reachable from this device.
        </p>
        <div className="m-form-actions">
          <Button variant="secondary" onClick={requestPairing}>
            Pair again
          </Button>
        </div>
      </Section>
      <Section title="Secure connection">
        <p className="m-hint">
          {location.protocol === "https:"
            ? certificate === "untrusted"
              ? "This browser does not trust the computer's certificate yet. Offline use and sharing need it."
              : "This page came over HTTPS."
            : "This page came over plain HTTP. Offline use, sharing to Agent and the clipboard need HTTPS."}
        </p>
        <ol className="m-steps">
          {certificateSteps(platform).map((step) => (
            <li key={step}>{step}</li>
          ))}
        </ol>
        <Input
          label="HTTPS address of the computer"
          placeholder="https://"
          value={httpsAddress}
          inputMode="url"
          autoCapitalize="off"
          autoCorrect="off"
          onChange={(event) => setHttpsAddress(event.target.value)}
        />
        <div className="m-form-actions">
          <Button
            variant="secondary"
            loading={probe === "checking"}
            disabled={!httpsAddress.trim()}
            onClick={() => void check()}
          >
            Check
          </Button>
        </div>
        <p className="m-hint" role="status">
          {probe === "trusted" && "This browser reaches the address and trusts its certificate."}
          {probe === "unreachable" &&
            "This browser could not reach the address: its certificate is not trusted yet, or the computer does not serve HTTPS there."}
        </p>
      </Section>
      <Section title="Forget this device">
        <p className="m-hint">
          The computer stops accepting this device, and this device deletes everything it saved for the computer,
          including messages that wait to be sent.
        </p>
        <div className="m-form-actions">
          <Button variant="danger" onClick={() => setForgetting(true)}>
            Forget this device
          </Button>
        </div>
      </Section>
      {forgetting && (
        <Confirm
          title="Forget this device?"
          description="You will need a new code from the computer to pair again."
          action="Forget"
          close={() => setForgetting(false)}
          run={async () => {
            await runtime().offline.clearCache(true);
            try {
              await transport.unpair();
            } catch {
              toast({
                type: "warning",
                title: "The computer was not told",
                description: "Remove this device there too: Agent → Settings → Remote access.",
                duration: 10_000,
              });
            }
          }}
        />
      )}
    </>
  );
}

const COMMANDS: { type: KeyCommand["type"]; text: string }[] = [
  { type: "palette", text: "Command palette (type > for actions only)" },
  { type: "newTask", text: "New session" },
  { type: "find", text: "Search sessions" },
  { type: "jump", text: "Open the first to ninth session of the list" },
  { type: "back", text: "Back" },
  { type: "toggleSidebar", text: "Show or hide the list beside a session (wide screens)" },
  { type: "terminal", text: "Terminal of the open session" },
  { type: "review", text: "Pull requests" },
  { type: "copyReference", text: "Copy a reference to the open session" },
  { type: "cycleHost", text: "Next computer" },
  { type: "undo", text: "Undo a settle, an archive or an unpin while its notice shows" },
];

function Keyboard() {
  const state = usePrefs();
  const apple = isApple(navigator.platform, navigator.userAgent);
  return (
    <>
      <Section title="Return key">
        <SegmentedControlRoot
          label="Return key on a hardware keyboard"
          options={[
            { value: "send", label: "Sends" },
            { value: "newline", label: "New line" },
          ]}
          value={state.returnKey}
          onValueChange={(value) => prefs.update({ returnKey: value as ReturnKey })}
        >
          <SegmentedControlList />
        </SegmentedControlRoot>
        <p className="m-hint">
          {state.returnKey === "send"
            ? "Return sends the message and Shift+Return starts a new line."
            : "Return starts a new line and Cmd+Return or Ctrl+Return sends."}{" "}
          The on-screen keyboard's Return always starts a new line; send with the button.
        </p>
      </Section>
      <Section title="Shortcuts">
        <dl className="m-facts m-shortcuts">
          {COMMANDS.map((command) => (
            <Fact
              key={command.type}
              label={
                command.type === "jump" ? (
                  <>
                    <Kbd>{shortcutLabel("jump", apple, 0)}</Kbd>…<Kbd>{shortcutLabel("jump", apple, 8)}</Kbd>
                  </>
                ) : (
                  <Kbd>{shortcutLabel(command.type, apple)}</Kbd>
                )
              }
            >
              {command.text}
            </Fact>
          ))}
        </dl>
        <p className="m-hint">
          A browser tab may keep some of these for itself; added to the home screen they reach Agent.
        </p>
      </Section>
    </>
  );
}

function Appearance() {
  const screen = useScreen();
  const state = usePrefs();
  return (
    <section className="m-screen m-appearance" aria-label="Appearance">
      <AppearancePage close={() => back(screen)} />
      <section className="m-card" aria-label="On this device">
        <h2 className="m-section-title">On this device</h2>
        <Switch
          label="Keep reading aloud in the background"
          checked={state.readAloudBackground}
          onCheckedChange={(checked) => prefs.update({ readAloudBackground: checked })}
        />
        <p className="m-hint">
          Off, reading pauses when Agent leaves the screen. On, the browser decides how long it may go on. Colors follow
          the theme here; Android's wallpaper colors (Material You) are not open to web apps.
        </p>
      </section>
    </section>
  );
}

function Storage() {
  const { offline, durable, transport } = useRuntime();
  const host = transport.known?.host.id;
  const waiting = useOutbox(host);
  const { toast } = useToastStack();
  const client = useQueryClient();
  const [clearing, setClearing] = useState<"saved" | "everything" | null>(null);
  const usage = useQuery({
    queryKey: ["mobile-storage"],
    queryFn: async () => ({
      kept: await offline.store.usage(),
      estimate: (await navigator.storage?.estimate?.()) ?? null,
      persisted: (await navigator.storage?.persisted?.()) ?? false,
    }),
  });
  const persist = async () => {
    const granted = (await navigator.storage?.persist?.()) ?? false;
    toast({
      type: granted ? "success" : "info",
      title: granted ? "The browser keeps this data" : "The browser decides",
      description: granted
        ? undefined
        : "It may still clear it when space runs low. Adding Agent to the home screen helps.",
    });
    void usage.refetch();
  };
  return (
    <>
      <Section title="Saved on this device">
        <dl className="m-facts">
          <Fact label="Saved items">{usage.data ? String(usage.data.kept.entries) : "…"}</Fact>
          <Fact label="Size">{usage.data ? formatBytes(usage.data.kept.bytes) : "…"}</Fact>
          <Fact label="Waiting to send">{String(waiting.length)}</Fact>
          {usage.data?.estimate?.quota ? (
            <Fact label="Browser space">
              {formatBytes(usage.data.estimate.usage ?? 0)} of {formatBytes(usage.data.estimate.quota)}
            </Fact>
          ) : null}
          <Fact label="Kept after closing">
            {!durable
              ? "No: this browser keeps no site data"
              : usage.data?.persisted
                ? "Yes, protected"
                : "Yes, until the browser needs the space"}
          </Fact>
        </dl>
        {durable && !usage.data?.persisted && (
          <div className="m-form-actions">
            <Button variant="secondary" onClick={() => void persist()}>
              Ask to keep it
            </Button>
          </div>
        )}
        <p className="m-hint">
          Saved are the lists, conversations and pull requests read last, drafts and messages written offline, and files
          attached to them. Private sessions are never saved here: they work only while the computer is connected.
        </p>
      </Section>
      <Section title="Clear">
        <div className="m-form-actions m-form-actions-start">
          <Button variant="secondary" onClick={() => setClearing("saved")}>
            Clear saved answers
          </Button>
          <Button variant="danger" onClick={() => setClearing("everything")}>
            Clear everything
          </Button>
        </div>
      </Section>
      {clearing && (
        <Confirm
          title={clearing === "saved" ? "Clear saved answers?" : "Clear everything?"}
          description={
            clearing === "saved"
              ? "Lists and conversations read before are forgotten; offline they will be missing until read again."
              : `Also deletes drafts and ${waiting.length} message${waiting.length === 1 ? "" : "s"} waiting to be sent, and their files.`
          }
          action="Clear"
          close={() => setClearing(null)}
          run={async () => {
            await offline.clearCache(clearing === "everything");
            await client.invalidateQueries();
            toast({ type: "success", title: "Cleared" });
          }}
        />
      )}
    </>
  );
}

/** Settings → Widgets, as T3's Home Screen widgets settings: every widget by title and what it holds, to place on
 * Home, open its session or delete. */
function Widgets() {
  const known = useKnown();
  const host = known?.host.id ?? "";
  const state = usePrefs();
  const { list, stale } = useWidgetList();
  const usage = useUsageWidget();
  const client = useQueryClient();
  const { toast } = useToastStack();
  const [deleting, setDeleting] = useState<{ id: string; title: string } | null>(null);
  const placed = placedFor(state, host);
  const toggle = (id: string) =>
    prefs.update((current) => (placed.includes(id) ? unplace(current, host, id) : place(current, host, id)));
  // T3 disables Delete for a pairing without the permission to operate.
  const canDelete = offers(known, "widget_delete");
  const status = !offers(known, "widgets_list")
    ? `${known?.host.name ?? "The computer"} does not offer an agent's widgets to this device. Subscription usage comes from its usage limits.`
    : list.isError && !list.data
      ? String(list.error)
      : list.isPending
        ? "Loading widgets…"
        : !list.data?.length
          ? "No widgets yet."
          : null;
  return (
    <>
      <p className="m-hint">
        Ask an agent for a widget, such as “a widget with my open PRs”. Then add it to Home here, or from its card in
        the session. Android and iOS home screen widgets are not open to web apps.
      </p>
      <StaleNote at={stale} what="the widgets" />
      <ul className="m-widget-entries" aria-label="Widgets">
        <WidgetEntry
          title={usage.widget.title}
          summary={widgetSummary(usage.widget)}
          placed={placed.includes(USAGE_WIDGET)}
          onPlace={() => toggle(USAGE_WIDGET)}
        />
        {list.data?.map((widget) => (
          <WidgetEntry
            key={widget.id}
            title={widget.title}
            summary={widgetSummary(widget)}
            session={widget.threadId}
            placed={placed.includes(widget.id)}
            onPlace={() => toggle(widget.id)}
            onDelete={() => setDeleting({ id: widget.id, title: widget.title })}
            canDelete={canDelete}
          />
        ))}
      </ul>
      {status && (
        <p className="m-hint" role={list.isError && !list.data ? "alert" : undefined}>
          {status}
        </p>
      )}
      {deleting && (
        <Confirm
          title="Delete widget?"
          description={`${deleting.title}: it is deleted on the computer and on every device.`}
          action="Delete"
          close={() => setDeleting(null)}
          run={async () => {
            try {
              await invoke("widget_delete", { id: deleting.id });
              await client.invalidateQueries({ queryKey: WIDGETS_KEY });
            } catch (error) {
              toast({ type: "error", title: "Could not delete widget", description: String(error) });
            }
          }}
        />
      )}
    </>
  );
}

function WidgetEntry({
  title,
  summary,
  session,
  placed,
  onPlace,
  onDelete,
  canDelete = false,
}: {
  title: string;
  summary: string;
  /** The session that set it, which a tap on it opens. */
  session?: string;
  placed: boolean;
  onPlace: () => void;
  onDelete?: () => void;
  canDelete?: boolean;
}) {
  // A private session's widget stays off Home, as its card in the session says.
  const secret = useIsPrivate(session ?? "");
  return (
    <li className="m-widget-entry">
      <button
        type="button"
        className="m-widget-entry-text"
        disabled={!session}
        aria-label={session ? `Open the session of ${title}` : undefined}
        onClick={() => session && go({ name: "session", id: session })}
      >
        <span className="m-widget-entry-title">{title}</span>
        {summary && <span className="m-widget-summary">{summary}</span>}
      </button>
      {!secret && (
        <Button size="sm" variant={placed ? "ghost" : "secondary"} onClick={onPlace}>
          {placed ? "On Home · Remove" : "Add to Home"}
        </Button>
      )}
      {onDelete && (
        <Button size="sm" variant="ghost" disabled={!canDelete} aria-label={`Delete ${title}`} onClick={onDelete}>
          Delete
        </Button>
      )}
    </li>
  );
}

function Diagnostics() {
  const { crash, build } = useRuntime();
  const known = useKnown();
  const connection = useConnection();
  const { toast } = useToastStack();
  const [crashes, setCrashes] = useState<Crash[]>(() => crash.list());
  const report = () =>
    crashReport(crashes, {
      version: known?.host.version ?? "",
      build,
      host: known?.host.version ?? "",
      device: deviceLabel(navigator.userAgent, navigator.maxTouchPoints > 0),
    });
  const share = async () => {
    const text = report();
    if (navigator.share) {
      try {
        await navigator.share({ title: "Agent crash report", text });
        return;
      } catch (error) {
        if (error instanceof Error && error.name === "AbortError") return;
      }
    }
    const copied = await copyText(text);
    toast({ type: copied ? "success" : "warning", title: copied ? "Report copied" : "Copying is not allowed here" });
  };
  return (
    <>
      <Section title="Connection">
        <dl className="m-facts">
          <Fact label="State">{connectionLabel(connection)}</Fact>
          {connection.state === "offline" && connection.problem && (
            <Fact label="Last problem">{connection.problem}</Fact>
          )}
        </dl>
      </Section>
      <Section title="Startup crashes">
        <p className="m-hint">
          Kept for 7 days on this device only: the kind of error and where in Agent it happened, without anything you
          wrote, addresses, paths or codes. Nothing is sent unless you share it.
        </p>
        {!crashes.length && <p className="m-hint">No startup crashes in the last 7 days.</p>}
        <ul className="m-list" aria-label="Startup crashes">
          {crashes.toReversed().map((each) => (
            <li key={`${each.at}-${each.kind}`} className="m-crash">
              <span className="m-row-title">
                {each.kind === "unfinished" ? "Stopped before its first screen" : `${each.name}: ${each.message}`}
              </span>
              <span className="m-row-meta">
                {new Date(each.at).toLocaleString()} · {each.build || "dev"}
              </span>
            </li>
          ))}
        </ul>
        <div className="m-form-actions m-form-actions-start">
          <Button variant="secondary" onClick={() => void share()}>
            Share report
          </Button>
          <Button
            variant="secondary"
            onClick={() =>
              void copyText(report()).then((copied) =>
                toast({
                  type: copied ? "success" : "warning",
                  title: copied ? "Report copied" : "Copying is not allowed here",
                }),
              )
            }
          >
            Copy
          </Button>
          <Button
            variant="ghost"
            disabled={!crashes.length}
            onClick={() => {
              crash.clear();
              setCrashes([]);
            }}
          >
            Clear
          </Button>
        </div>
      </Section>
    </>
  );
}

function About() {
  const { build } = useRuntime();
  const known = useKnown();
  const [standalone, setStandalone] = useState(false);
  useEffect(() => setStandalone(matchMedia("(display-mode: standalone)").matches), []);
  return (
    <Section title="Agent on this device">
      <dl className="m-facts">
        <Fact label="Agent on the computer">{known?.host.version || "unknown"}</Fact>
        <Fact label="Build">{build || "dev"}</Fact>
        <Fact label="Installed">{standalone ? "On the home screen" : "In the browser"}</Fact>
      </dl>
      <p className="m-hint">
        The computer serves this app: it updates when Agent on the computer updates, and reloads to the new build.
      </p>
    </Section>
  );
}

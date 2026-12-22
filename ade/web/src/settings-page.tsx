// The settings page: T3 Code's settings shell over ADE's own settings. A grouped navigation with its search, a
// breadcrumb header, the sentence that says whose settings these are, and one column of sections. The pages
// generated from `Settings` (#511) still write each key to this device's settings.json or the chat project's
// override and mark where its value comes from, and every section the page had is here under the name its button had.
// The shell is adapted from T3 Code, apps/web/src/routes/_chat.settings.tsx and
// apps/web/src/components/settings/SettingsBreadcrumb.tsx at 3f4e5a218213c8885d9fe10f2c4478829385e5fc.
// Copyright (c) 2026 T3 Tools Inc. MIT license in public/licenses/t3-code-MIT.txt.
// Nothing of T3 Connect is here. Diagnostics is the app's own section (diagnostics-settings.tsx), with Doctor's
// report under it (settings-doctor.tsx); the window adds more through `sections` (settings-sections.ts).
import "./settings-page.css";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { lazy, Suspense, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { backgroundSection } from "./background-settings";
import { CliCommandRow } from "./desktop-cli-row";
import { diagnosticsSections } from "./diagnostics-settings";
import { localeStore, useTranslation } from "./internationalization";
import { addMcpServer, removeMcpServer, setSetting, setSettingText, settingsView } from "./ipc";
import { platformContext } from "./keys-context";
import { DOCTOR_SECTION, withDoctor } from "./settings-doctor";
import { GeneratedFields, McpServers } from "./settings-fields";
import { GeneralDeviceSettings, RestoreDeviceDefaults, ThreadsSettings } from "./settings-general";
import { keybindingsSection } from "./settings-keybindings";
import { SettingsIcon } from "./settings-icons";
import { BotsSettings } from "./settings-bots";
import { LabsSettings } from "./settings-labs";
import {
  revealSettingsTarget,
  SettingsGroup,
  SettingsHashContext,
  SettingsSection,
  SettingsTooltip,
} from "./settings-layout";
import { LicensesRow, OpenSourceLicenses } from "./settings-licenses";
import { SETTINGS_POPUPS, SettingsNav } from "./settings-nav";
import { escapeStep, isDrawn } from "./settings-nav-model";
import { resolveSettingsLocation, type SettingsLocation } from "./settings-routes";
import { folderName, SettingsScope } from "./settings-scope";
import {
  availableSections,
  builtInSections,
  fieldAnchor,
  GENERAL_SECTION,
  generatedSearchItems,
  isReplacedField,
  mergeSections,
  navigationEntry,
  sectionSearchItems,
  settingsNavGroups,
  withGeneratedSections,
  type SettingsSectionContext,
  type SettingsSectionDefinition,
} from "./settings-sections";
import { languageField, startSettings } from "./settings-start";
import { SideChatOpenTargetSetting } from "./side-chat-settings";
import { useDevicePreferences } from "./settings-store";
import { OpeningThreadsSettings, TranscriptAppearanceSettings } from "./settings-transcript";

const ScheduledTasksSettings = lazy(async () => ({
  default: (await import("./automations-tasks")).ScheduledTasksSettings,
}));
const AppearancePage = lazy(async () => ({ default: (await import("./appearance-page")).AppearancePage }));
const ProjectSettings = lazy(async () => ({ default: (await import("./project-settings")).ProjectSettings }));
const ToolSettingsPage = lazy(async () => ({ default: (await import("./tool-settings-page")).ToolSettingsPage }));
const VoiceSettings = lazy(async () => ({ default: (await import("./voice-settings")).VoiceSettingsPanel }));
const ForgeSettings = lazy(async () => ({ default: (await import("./forge-settings")).ForgeSettingsSection }));
const UpdateSettings = lazy(async () => ({ default: (await import("./update-settings")).UpdateSettings }));
const ProvidersPage = lazy(async () => ({ default: (await import("./providers-page")).ProvidersPage }));
const EnvironmentsSettings = lazy(async () => ({
  default: (await import("./environment-page")).EnvironmentsSettings,
}));
const LinkedHostsSettings = lazy(async () => ({
  default: (await import("./linked-hosts-settings")).LinkedHostsSettings,
}));
const DeviceSettings = lazy(async () => ({ default: (await import("./device-settings")).DeviceSettings }));
const ExternalMcpSettings = lazy(async () => ({
  default: (await import("./external-mcp-settings")).ExternalMcpSettings,
}));
const ClientAccessSettings = lazy(async () => ({
  default: (await import("./client-access-settings")).ClientAccessSettings,
}));
const WelcomePageSetting = lazy(async () => ({ default: (await import("./onboarding-settings")).WelcomePageSetting }));
const ImportProjectsSetting = lazy(async () => ({
  default: (await import("./onboarding-settings")).ImportProjectsSetting,
}));

// A window whose entry did not start Settings gets Broadcast mode and the shared language with the page's module.
startSettings();

/** A trigger whose menu, list or dialog is open: Escape is the popup's. */
const OPEN_TRIGGER = '[aria-haspopup][aria-expanded="true"], [role="combobox"][aria-expanded="true"]';

/** What marks a row of a section (settings-layout.tsx). */
const SETTINGS_ROW = 'data-slot="settings-row"';

/** How long a link's row may take to appear, in frames: a lazy section, or keys still being read. */
const REVEAL_FRAMES = 180;

/** What marks a part of the page that is still being read. */
const LOADING_PART = "[data-settings-loading]";

export interface SettingsPageProps {
  /** The chat's project, whose own settings the page can edit. */
  project: string | undefined;
  session?: string;
  /**
   * Where the page opens: `/settings/<section>`, with `#<row>` for one row, as T3 Code writes its links, or a
   * section's name such as "Scheduled tasks". General when omitted or unknown.
   */
  initialPage?: string;
  sessionTitle?: string;
  openWorkflows?: () => void;
  startOn?: (command: string[], environment: string) => void;
  /** The chat's agent command, which a triage session runs. */
  agent: string[];
  close: () => void;
  openSession: (id: string) => void;
  /**
   * Sections the app adds: diagnostics, devices, the web client, an integration. One whose `id` is a section the
   * page has takes that page over; a new one joins its `group`, after the section `after` names.
   */
  sections?: readonly SettingsSectionDefinition[];
}

export function SettingsPage({
  initialPage,
  sessionTitle,
  openWorkflows,
  session,
  startOn,
  project,
  agent,
  close,
  openSession,
  sections: added,
}: SettingsPageProps) {
  const t = useTranslation();
  const client = useQueryClient();
  const labsAccepted = useDevicePreferences().labsWarningAccepted;
  const [projectScope, setProjectScope] = useState(!!project);
  /** Where the user went; until then the page shows where `initialPage` leads, read again as the keys arrive. */
  const [navigated, setNavigated] = useState<SettingsLocation | null>(null);
  const [error, setError] = useState("");
  const root = useRef<HTMLElement>(null);
  const focusedBefore = useRef<HTMLElement | null>(null);
  /** The row each detail page was opened from, by the page's id. */
  const openers = useRef(new Map<string, string>());

  const deviceView = useQuery({ queryKey: ["settings", null], queryFn: () => settingsView(null) });
  const projectView = useQuery({
    queryKey: ["settings", project ?? null],
    queryFn: () => settingsView(project ?? null),
    enabled: !!project,
  });
  const anyView = deviceView.data ?? projectView.data;

  // The app's own sections: Diagnostics with its detail page, and Doctor's report under it. They change with the
  // words of the agent's command alone: the window hands a new array and a new function each time it draws.
  const command = JSON.stringify(agent);
  const showSession = useRef(openSession);
  useEffect(() => {
    showSession.current = openSession;
  });
  const own = useMemo(
    () => [
      ...diagnosticsSections({
        command: JSON.parse(command) as string[],
        openSession: (id) => showSession.current(id),
      }).map((section) => (section.id === DOCTOR_SECTION ? withDoctor(section) : section)),
      // Background activity follows Diagnostics; it draws keep_awake and resume_on_start itself.
      backgroundSection,
      // T3 Code's Keybindings, before Voice.
      keybindingsSection,
    ],
    [command],
  );

  const chat = !!project;
  const sections: readonly SettingsSectionDefinition[] = useMemo(
    () =>
      withGeneratedSections(
        availableSections(
          // The window's sections come last: one under an id the page has takes that page over.
          mergeSections<SettingsSectionDefinition>(builtInSections({ project: chat }), [...own, ...(added ?? [])]),
          { project: chat },
        ),
        anyView,
      ),
    [chat, own, added, anyView],
  );
  const items = useMemo(
    () =>
      [...sectionSearchItems(sections), ...generatedSearchItems(anyView, sections)]
        // The chat project's scripts are listed only while the chat has a project.
        .filter((item) => chat || item.id !== "project-scripts")
        .filter((item) => item.id !== "thread-popout-windows" || platformContext().isDesktop),
    [sections, anyView, chat],
  );
  const groups = useMemo(() => settingsNavGroups(sections), [sections]);

  const initial = useMemo(() => resolveSettingsLocation(initialPage, sections, items), [initialPage, sections, items]);
  const location = navigated ?? initial;
  const section = sections.find((known) => known.id === location.section) ?? sections[0]!;
  const { hash } = location;

  const sectionScope = section.scope ?? "scoped";
  const scope = sectionScope === "project" || (sectionScope === "scoped" && projectScope) ? project : undefined;
  const view = scope ? projectView : deviceView;
  const shown = section.generated ? view.data?.pages.find((page) => page.title === section.generated) : undefined;
  const fill = section.layout === "fill";

  const open = (id: string, row = "") => {
    // A detail page opened from a row of its parent keeps that row: its way back lands there.
    if (sections.find((known) => known.id === id)?.parent === section.id) {
      const from = document.activeElement?.closest<HTMLElement>(`[${SETTINGS_ROW}][id]`);
      if (from && root.current?.contains(from)) openers.current.set(id, from.id);
      else openers.current.delete(id);
    }
    setNavigated({ section: id, hash: row });
    if (id !== section.id) setError("");
  };
  const openTarget = (target: string) => {
    const next = resolveSettingsLocation(target, sections, items);
    open(next.section, next.hash);
  };

  /** Whether the change was written; its error shows over the page. */
  const write = async (change: Promise<unknown>) => {
    let written = true;
    try {
      await change;
      setError("");
    } catch (failure) {
      setError(String(failure));
      written = false;
    }
    await client.invalidateQueries({ queryKey: ["settings"] });
    return written;
  };

  // A device without a language of its own follows `language` of settings.json.
  const deviceLanguage = languageField(deviceView.data);
  const sharedLanguage = deviceLanguage?.value;
  const deviceRead = deviceView.data !== undefined;
  useEffect(() => {
    if (deviceRead) localeStore.setSettingsLanguage(sharedLanguage);
  }, [deviceRead, sharedLanguage]);

  // The page takes the focus when it opens, unless a section already took it, and gives it back when it closes.
  useEffect(() => {
    const node = root.current;
    const active = document.activeElement;
    if (node && !(active && node.contains(active))) {
      if (active instanceof HTMLElement && active !== document.body) focusedBefore.current = active;
      node.focus({ preventScroll: true });
    }
    return () => {
      const before = focusedBefore.current;
      const lost = !document.activeElement || document.activeElement === document.body;
      if (before?.isConnected && lost) before.focus({ preventScroll: true });
    };
  }, []);

  // Escape closes the page from anywhere in it. A popup, a field that reverts its draft, the search and a section
  // that handles Escape itself come first: each takes the key or marks it handled.
  const ownsEscape = section.ownsEscape === true;
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      // A held key that already closed a popup or cleared the search does not go on to close the page.
      if (event.key !== "Escape" || event.defaultPrevented || event.repeat) return;
      const node = root.current;
      const target = event.target instanceof Element ? event.target : null;
      if (!node || !target) return;
      // The focus is in the page, or nowhere: a key pressed in the window's own bar is the bar's.
      const nowhere = target === document.body || target === document.documentElement;
      if (!nowhere && !node.contains(target)) return;
      const step = escapeStep({
        searching: false,
        compactOpen: false,
        narrow: false,
        fromNavigation: false,
        composing: event.isComposing || event.keyCode === 229,
        popupOpen:
          !!target.closest(SETTINGS_POPUPS) ||
          !!target.closest(OPEN_TRIGGER) ||
          // One that is on screen: a select keeps its list in the page, hidden, once it was opened.
          [...document.querySelectorAll(SETTINGS_POPUPS)].some(isDrawn),
        ownedBySection: ownsEscape && !!target.closest("[data-settings-section-body]"),
      });
      if (step !== "close") return;
      // Marked handled: a section that listens on the window, as Tools does, does not close the page twice.
      event.preventDefault();
      close();
    };
    document.addEventListener("keydown", onKey);
    return () => document.removeEventListener("keydown", onKey);
  }, [close, ownsEscape]);

  // A link or a search result names a row: it is scrolled into view, focused and pulsed once it is on the page. A row
  // behind the Labs warning waits there until the warning is accepted.
  const sectionId = section.id;
  const keys = view.data;
  const locate = section.locate;
  useEffect(() => {
    if (!hash) return;
    let frame = 0;
    let tries = 0;
    const shownAt = () => setNavigated({ section: sectionId, hash: "" });
    const attempt = () => {
      const page = root.current;
      // An element by its id, or the one the section itself knows by that name.
      const target = page?.querySelector<HTMLElement>(`#${CSS.escape(hash)}`) ?? (page && locate?.(page, hash));
      if (target?.closest("[inert]")) return;
      const last = ++tries >= REVEAL_FRAMES;
      // A part of the page still being read moves the rows under it when it arrives, and may take the focus for
      // itself, as the appearance page does for its heading: a row beside it waits for that part as it would for
      // a row not yet drawn.
      const waits =
        !!target && !target.hasAttribute("data-settings-section-body") && !!page?.querySelector(LOADING_PART);
      if (target && (!waits || last)) {
        if (target.hasAttribute("data-settings-section-body")) target.focus({ preventScroll: true });
        else revealSettingsTarget(target);
        return shownAt();
      }
      if (last) return shownAt();
      frame = requestAnimationFrame(attempt);
    };
    attempt();
    return () => cancelAnimationFrame(frame);
  }, [hash, sectionId, labsAccepted, keys, locate]);

  const context: SettingsSectionContext = { project: scope, chatProject: project, hash, close, open: openTarget };
  const title = t(section.title);
  const parent = section.parent ? sections.find((known) => known.id === section.parent) : undefined;

  const hasKeys = shown?.fields.some((field) => !isReplacedField(field)) === true;
  const generated = shown && hasKeys && (
    <GeneratedFields
      fields={shown.fields}
      scope={scope ? "project" : "device"}
      projectName={project ? folderName(project) : undefined}
      device={scope ? deviceView.data?.pages.find((page) => page.title === shown.title)?.fields : undefined}
      overrides={
        !scope && project ? projectView.data?.pages.find((page) => page.title === shown.title)?.fields : undefined
      }
      set={(field, value) => void write(setSetting(scope ?? null, field.path, value))}
      type={(field, typed) => write(setSettingText(scope ?? null, field.path, typed))}
      resetOverride={(field) => void write(setSetting(project ?? null, field.path, null))}
      openProject={(field) => {
        setProjectScope(true);
        open(section.id, fieldAnchor(field.path));
      }}
    />
  );
  const waiting = (words: string) => (
    <p role="status" data-settings-loading className="settings-waiting">
      {words}
    </p>
  );
  const reading = !view.data && (view.isError ? null : waiting(t("Reading settings…")));

  let body: ReactNode;
  if (section.render) body = section.render(context);
  else
    switch (section.id) {
      case GENERAL_SECTION:
        body = (
          <GeneralDeviceSettings
            readOnly={!!scope}
            languageField={deviceLanguage}
            writeLanguage={(value) => void write(setSetting(null, ["language"], value))}
          />
        );
        break;
      case "appearance":
        body = (
          <Suspense fallback={waiting(t("Reading appearance…"))}>
            <AppearancePage close={close} />
          </Suspense>
        );
        break;
      case "chat":
        // T3 Code's sections in its order. The first row is the side chat's own, on the element T3 Code's has.
        body = (
          <>
            <SettingsSection id="side-threads" title={t("Subagents and side chats")}>
              <SettingsGroup>
                <div id="side-thread-open-target" tabIndex={-1} className="settings-anchor">
                  <SideChatOpenTargetSetting />
                </div>
              </SettingsGroup>
            </SettingsSection>
            <OpeningThreadsSettings />
          </>
        );
        break;
      case "voice":
        body = (
          <Embedded title={title}>
            <Suspense fallback={waiting(t("Reading voice settings…"))}>
              <VoiceSettings />
            </Suspense>
          </Embedded>
        );
        break;
      case "providers":
        body = (
          <Embedded title={title}>
            <Suspense fallback={waiting(t("Reading providers…"))}>
              <ProvidersPage session={session} />
            </Suspense>
          </Embedded>
        );
        break;
      case "bots":
        body = (
          <SettingsSection title={title} hideTitle>
            <SettingsGroup>
              <BotsSettings />
            </SettingsGroup>
          </SettingsSection>
        );
        break;
      case "tools":
        body = (
          <Suspense fallback={waiting(t("Reading tools…"))}>
            <ToolSettingsPage close={close} project={scope} />
          </Suspense>
        );
        break;
      case "mcp-servers":
        body = view.data ? (
          <SettingsSection title={title} hideTitle>
            <McpServers
              view={view.data}
              add={(name, target) => write(addMcpServer(scope ?? null, name, target))}
              remove={(at) => void write(removeMcpServer(scope ?? null, at))}
            />
          </SettingsSection>
        ) : (
          reading
        );
        break;
      case "threads":
        body = <ThreadsSettings />;
        break;
      case "devices":
        body = (
          <Embedded title={title}>
            <Suspense fallback={waiting(t("Reading device settings…"))}>
              <DeviceSettings />
            </Suspense>
          </Embedded>
        );
        break;
      case "scheduled-tasks":
        body = (
          <Embedded title={title}>
            <Suspense fallback={waiting(t("Reading tasks…"))}>
              <ScheduledTasksSettings
                project={scope}
                agent={agent}
                session={session ? { id: session, title: sessionTitle || session } : undefined}
                openSession={openSession}
              />
            </Suspense>
          </Embedded>
        );
        break;
      case "projects":
        body = (
          <>
            <SettingsSection title={title} hideTitle>
              <SettingsGroup id="import-projects">
                <div className="settings-block">
                  <Suspense fallback={waiting(t("Reading projects…"))}>
                    <ImportProjectsSetting />
                  </Suspense>
                </div>
              </SettingsGroup>
            </SettingsSection>
            {project && (
              <SettingsSection id="project-scripts" title={t("Project scripts")}>
                <div className="settings-embed">
                  <Suspense fallback={waiting(t("Reading project scripts…"))}>
                    <ProjectSettings project={project} />
                  </Suspense>
                </div>
              </SettingsSection>
            )}
          </>
        );
        break;
      case "source-control":
        body = (
          <Embedded title={title}>
            <Suspense fallback={waiting(t("Reading source control settings…"))}>
              <ForgeSettings project={scope} />
            </Suspense>
          </Embedded>
        );
        break;
      case "connections":
        body = (
          <Embedded title={title}>
            <Suspense fallback={waiting(t("Reading environments…"))}>
              <EnvironmentsSettings start={startOn} />
              {/* T3 Code's Connections page in its order: the linked environments after the remote ones. */}
              <LinkedHostsSettings />
            </Suspense>
          </Embedded>
        );
        break;
      case "access":
        body = (
          <Embedded title={title}>
            <Suspense fallback={waiting(t("Reading client access…"))}>
              <ClientAccessSettings />
              <ExternalMcpSettings
                onManageAccess={() => document.getElementById("authorized-clients")?.scrollIntoView()}
              />
            </Suspense>
          </Embedded>
        );
        break;
      case "labs":
        body = <LabsSettings openWorkflows={openWorkflows} leave={() => open(GENERAL_SECTION)} />;
        break;
      case "about":
        // T3 Code's two sections. App: the version and the updates, the CLI command, the welcome page.
        body = (
          <>
            <SettingsSection id="about" title={t("App")}>
              <div className="settings-embed">
                <Suspense fallback={waiting(t("Reading update information…"))}>
                  <UpdateSettings />
                </Suspense>
              </div>
              <SettingsGroup>
                {/* The row draws itself once the command's state is read, and not where there is nothing to say. */}
                <CliCommandRow />
                <div id="welcome-page" tabIndex={-1} className="settings-block settings-anchor">
                  <Suspense fallback={waiting(t("Reading the welcome page…"))}>
                    <WelcomePageSetting />
                  </Suspense>
                </div>
              </SettingsGroup>
            </SettingsSection>
            <SettingsSection id="legal" title={t("Legal")}>
              <SettingsGroup>
                <LicensesRow open={() => open("open-source-licenses")} />
              </SettingsGroup>
            </SettingsSection>
          </>
        );
        break;
      case "open-source-licenses":
        body = <OpenSourceLicenses />;
        break;
      default:
        // A page generated from `Settings` alone: its keys are the whole section.
        body = !shown && !view.data ? reading : null;
    }

  // A section that draws the view says when the view could not be read; the others have errors of their own.
  const drawsView = !!section.generated || section.id === "mcp-servers";
  const failed = error || (drawsView && view.isError ? String(view.error) : "");
  const alert = failed && (
    <p role="alert" className="settings-alert">
      {failed}
    </p>
  );
  const scopeStrip = sectionScope === "scoped" && (
    <SettingsScope project={project} projectScope={projectScope} select={setProjectScope} notice={view.data?.notice} />
  );
  // The keys of a page under a hidden title: the breadcrumb already names the page.
  const generatedSection = generated && (
    <SettingsSection title={title} hideTitle>
      {generated}
    </SettingsSection>
  );
  const empty = shown && !hasKeys && !body && <p className="settings-waiting">{t("This page has no settings yet.")}</p>;
  // Rows the settings page itself draws under a section that fills the column: T3 Code's two of Appearance.
  const below = !section.render && section.id === "appearance" ? <TranscriptAppearanceSettings /> : null;

  return (
    <section aria-label={t("Settings")} ref={root} tabIndex={-1} className="settings-page">
      <h1 className="settings-sr-only">{t("Settings")}</h1>
      <SettingsNav
        groups={groups}
        sections={sections}
        items={items}
        current={navigationEntry(sections, section.id)}
        open={open}
      />
      <div className="settings-main">
        <header className="settings-header">
          {parent && (
            <SettingsTooltip label={t("Back to {section}", { section: t(parent.title) })}>
              <button
                type="button"
                aria-label={t("Back to {section}", { section: t(parent.title) })}
                className="settings-header-button settings-close"
                // Back on the row that led here; a page opened by a link lands on the row named as the page is.
                onClick={() => open(parent.id, openers.current.get(section.id) ?? section.id)}
              >
                <SettingsIcon name="arrow-left" />
              </button>
            </SettingsTooltip>
          )}
          <nav aria-label={t("Settings breadcrumb")} className="settings-breadcrumb">
            <ol>
              <li>{t("Settings")}</li>
              <li aria-hidden="true">
                <SettingsIcon name="chevron-right" />
              </li>
              <li aria-current="page">
                <span id="settings-breadcrumb-current">{title}</span>
              </li>
            </ol>
          </nav>
          <div className="settings-header-actions">
            {section.id === GENERAL_SECTION && <RestoreDeviceDefaults />}
            <SettingsTooltip label={t("Done (Esc)")}>
              <button
                type="button"
                aria-label={t("Done")}
                className="settings-header-button settings-close"
                onClick={close}
              >
                <SettingsIcon name="x" />
              </button>
            </SettingsTooltip>
          </div>
        </header>
        <SettingsHashContext value={hash}>
          {fill ? (
            <div key={section.id} data-settings-page-scroll className="settings-fill">
              <div className="settings-fill-top">
                {alert}
                {scopeStrip}
              </div>
              <div
                id={`settings-page-${section.id}`}
                tabIndex={-1}
                data-settings-section-body
                className="settings-fill-body"
              >
                {body}
              </div>
              {(below || generatedSection) && (
                <div className="settings-fill-bottom">
                  {below}
                  {generatedSection}
                </div>
              )}
            </div>
          ) : (
            <div key={section.id} data-settings-page-scroll className="settings-scroll">
              <div
                id={`settings-page-${section.id}`}
                tabIndex={-1}
                data-settings-section-body
                className="settings-column"
              >
                {alert}
                {scopeStrip}
                {shown?.note && <p className="settings-note">{shown.note}</p>}
                {generatedSection}
                {body}
                {empty}
              </div>
            </div>
          )}
        </SettingsHashContext>
      </div>
    </section>
  );
}

/** A section another file draws whole, under a title only assistive tech needs: the breadcrumb already shows it. */
function Embedded({ title, children }: { title: string; children: ReactNode }) {
  return (
    <SettingsSection title={title} hideTitle>
      <div className="settings-embed">{children}</div>
    </SettingsSection>
  );
}

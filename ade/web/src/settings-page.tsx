import { ThreadGenerator } from "./text-generators";
import { LimitRecoverySettings } from "./limit-recovery";
import { usePhones } from "./phones";
import { SessionLimits } from "./settings-session-limits";
import { AgentDefaults } from "./agent-defaults";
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
import type { Value } from "./linked-hosts-bindings";
import { refreshOwnSettings } from "./linked-hosts-ipc";
import type { SkillScope } from "./skill-visibility";
import { toolSettingsView } from "./tool-settings-ipc";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { lazy, Suspense, useEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { backgroundSection } from "./background-settings";
import { CliCommandRow } from "./desktop-cli-row";
import { diagnosticsSections } from "./diagnostics-settings";
import { SidebarLayoutEditor } from "./sidebar-layout-editor";
import { repositoryQuery } from "./sidebar-ipc";
import { useSidebarPrefs } from "./sidebar-prefs";
import { SettingRow } from "./sidebar-settings";
import { localeStore, useTranslation } from "./internationalization";
import { addMcpServer, removeMcpServer, resetProjectOverrides, setSetting, setSettingText, settingsView } from "./ipc";
import { platformContext } from "./keys-context";
import { DOCTOR_SECTION, withDoctor } from "./settings-doctor";
import { GeneratedFields, HostFields, McpServers } from "./settings-fields";
import { ArchiveSettings } from "./settings-archive";
import { GeneralDeviceSettings, RestoreDeviceDefaults, ThreadsSettings } from "./settings-general";
import { snapshotSection } from "./settings-snapshots";
import { keybindingsSection } from "./settings-keybindings";
import { HostNotes, HostScopeNotice, HostScopeSelect, useHostNotice, useHostScopes } from "./settings-hosts-view";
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
import { THIS_DEVICE } from "./settings-hosts";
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
import { ComposerSettings, OpeningThreadsSettings, TranscriptAppearanceSettings } from "./settings-transcript";
import { PanelText } from "./panel-text";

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
  skillScope?: SkillScope;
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
  skillScope,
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
  const [jump, setJump] = useState<{ section: string; path: string; origin?: string }>();
  const bySetting = useMemo(() => {
    const groups = new Map<string, { path: string; project: string; value: string }[]>();
    for (const [path, keys, value] of deviceView.data?.project_overrides ?? []) {
      const key = JSON.stringify(keys);
      const entries = groups.get(key) ?? [];
      entries.push({ path, project: folderName(path), value });
      groups.set(key, entries);
    }
    for (const entries of groups.values()) {
      const names = new Set<string>();
      const duplicate = new Set<string>();
      for (const entry of entries) {
        if (names.has(entry.project)) duplicate.add(entry.project);
        names.add(entry.project);
      }
      for (const entry of entries) if (duplicate.has(entry.project)) entry.project = entry.path;
    }
    return groups;
  }, [deviceView.data]);
  const selectedProject = jump && jump.section === navigated?.section && jump.origin === project ? jump.path : project;
  const projectView = useQuery({
    queryKey: ["settings", selectedProject ?? null],
    queryFn: () => settingsView(selectedProject ?? null),
    enabled: !!selectedProject,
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
      ...(platformContext().isDesktop && platformContext().isMac ? [snapshotSection] : []),
    ],
    [command],
  );

  const chat = !!project;
  const phones = usePhones();
  const [scoped, setScoped] = useState(false);
  const hosts = useHostScopes({
    active: scoped,
    project: selectedProject,
    projectShown: projectScope,
    local: setProjectScope,
  });
  const hostNotice = useHostNotice(hosts);
  // A page only other computers' settings have, such as each agent's starting mode, is there while they are shown.
  const extraPages = JSON.stringify(
    (hosts?.pages ?? [])
      .map((page) => page.title)
      .filter((name) => !anyView?.pages.some((known) => known.title === name)),
  );
  const navView = useMemo(() => {
    const titles = JSON.parse(extraPages) as string[];
    if (!anyView || titles.length === 0) return anyView;
    return {
      ...anyView,
      pages: [...anyView.pages, ...titles.map((name) => ({ title: name, note: null, fields: [] }))],
    };
  }, [anyView, extraPages]);
  const sections: readonly SettingsSectionDefinition[] = useMemo(
    () =>
      withGeneratedSections(
        availableSections(
          // The window's sections come last: one under an id the page has takes that page over.
          mergeSections<SettingsSectionDefinition>(builtInSections({ project: chat, phones }), [
            ...own,
            ...(added ?? []),
          ]),
          { project: chat },
        ),
        navView,
      ),
    [chat, phones, own, added, navView],
  );
  const items = useMemo(
    () =>
      [...sectionSearchItems(sections), ...generatedSearchItems(anyView, sections)]
        // The chat project's scripts are listed only while the chat has a project.
        .filter((item) => chat || item.id !== "project-scripts")
        .filter((item) => !["thread-popout-windows", "app-icon"].includes(item.id) || platformContext().isDesktop),
    [sections, anyView, chat],
  );
  const groups = useMemo(() => settingsNavGroups(sections), [sections]);

  const initial = useMemo(() => resolveSettingsLocation(initialPage, sections, items), [initialPage, sections, items]);
  const location = navigated ?? initial;
  const section = sections.find((known) => known.id === location.section) ?? sections[0]!;
  const { hash } = location;

  const sectionScope = section.scope ?? "scoped";
  useEffect(() => setScoped(sectionScope === "scoped"), [sectionScope]);
  /** The other computers' settings this section edits; null on a section of this device and at its own scopes. */
  const remote = sectionScope === "scoped" && hosts?.reads ? hosts : null;
  const mcpProject = projectScope ? (project ?? null) : null;
  const mcpErrors = useQuery({
    queryKey: ["tool-settings", mcpProject],
    queryFn: () => toolSettingsView(mcpProject),
    enabled: !skillScope?.remote_host,
    select: (view) => view.mcp.errors.length,
    staleTime: 30_000,
  });
  const scope = sectionScope === "project" || (sectionScope === "scoped" && projectScope) ? selectedProject : undefined;
  const view = scope ? projectView : deviceView;
  const ownGroup = section.generated ? view.data?.pages.find((page) => page.title === section.generated) : undefined;
  const deviceGroup = section.generated
    ? deviceView.data?.pages.find((page) => page.title === section.generated)
    : undefined;
  // A device-only field is deliberately absent from the project's writable schema.
  // Keep the control visible with the effective device value and no reset action.
  const inherited =
    scope && view.data && sectionScope === "scoped" && deviceGroup
      ? deviceGroup.fields
          .filter((field) => !ownGroup?.fields.some((own) => JSON.stringify(own.path) === JSON.stringify(field.path)))
          .map((field) => ({
            ...field,
            locked: true,
            set_here: false,
            marker: field.locked ? field.marker : t("Only editable in device settings."),
          }))
      : [];
  const shown =
    inherited.length && deviceGroup
      ? { ...(ownGroup ?? deviceGroup), fields: [...(ownGroup?.fields ?? []), ...inherited] }
      : ownGroup;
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
    await refreshOwnSettings(client);
    return written;
  };

  // A device without a language of its own follows `language` of settings.json.
  const sharedLanguage = languageField(deviceView.data)?.value;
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
  const hostPage = remote?.pages.find((page) => page.title === section.generated);
  const generated = !remote && shown && hasKeys && (
    <GeneratedFields
      key={scope ?? ""}
      fields={shown.fields}
      projects={scope ? undefined : bySetting}
      scope={scope ? "project" : "device"}
      projectName={selectedProject ? folderName(selectedProject) : undefined}
      device={scope ? deviceGroup?.fields : undefined}
      overrides={
        !scope && selectedProject
          ? projectView.data?.pages.find((page) => page.title === shown.title)?.fields
          : undefined
      }
      set={(field, value) => void write(setSetting(scope ?? null, field.path, value))}
      type={(field, typed) => write(setSettingText(scope ?? null, field.path, typed))}
      resetOverride={(field) => {
        const entries = bySetting.get(JSON.stringify(field.path));
        if (entries)
          void write(
            resetProjectOverrides(
              field.path,
              entries.map((entry) => entry.path),
            ),
          );
        else if (selectedProject) void write(setSetting(selectedProject, field.path, null));
      }}
      openProject={(field, path) => {
        if (path) setJump({ section: section.id, path, origin: project });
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

  // One computer's own list or map: several at once have no value to show for all of them.
  const oneOnly = section.generated === "Environment" || section.id === "mcp-servers";
  const thisDevice = () => hosts?.select(THIS_DEVICE);
  const [single, another] = remote?.reads ?? [];
  let hostBody: ReactNode;
  if (remote && oneOnly && another)
    hostBody = <HostScopeNotice text={t("Choose one computer: each has its own list here.")} device={thisDevice} />;
  else if (remote && section.id === "mcp-servers")
    hostBody = single?.settings && (
      <SettingsSection title={title} hideTitle>
        <McpServers
          servers={single.settings.mcp_servers}
          locked={single.settings.mcp_locked}
          add={(name, target) => remote.change(null, { kind: "add_server", name, target })}
          remove={(at) => {
            const name = single.settings?.mcp_servers[at]?.name;
            if (name !== undefined) void remote.change(null, { kind: "remove_server", name });
          }}
        />
      </SettingsSection>
    );
  else if (remote && hostPage)
    hostBody = (
      <SettingsSection title={title} hideTitle>
        <HostFields
          key={remote.value}
          fields={hostPage.fields}
          project={remote.reads!.some((read) => read.target.project !== null)}
          set={(field, value) =>
            void remote.change(field, { kind: "set", path: field.path, value: (value ?? null) as Value })
          }
          type={(field, typed) => remote.change(field, { kind: "type", path: field.path, typed })}
        />
      </SettingsSection>
    );
  else if (remote && remote.reads!.every((read) => read.settings || read.error))
    hostBody = <HostScopeNotice text={t("Nothing here can be changed on another computer.")} device={thisDevice} />;
  // What General keeps is this window's own, whichever computer the rest of the page edits.
  if (remote && section.id === GENERAL_SECTION)
    hostBody = (
      <>
        {hostBody}
        <GeneralDeviceSettings readOnly />
      </>
    );

  let body: ReactNode;
  if (remote) body = hostBody;
  else if (section.render) body = section.render(context);
  else
    switch (section.id) {
      case GENERAL_SECTION:
        body = (
          <>
            <GeneralDeviceSettings readOnly={!!scope} />
            <AgentDefaults area="general" locked={!!scope} />
          </>
        );
        break;
      case "appearance":
        body = (
          <Suspense fallback={waiting(t("Reading appearance…"))}>
            <AppearancePage close={close} target={hash} />
          </Suspense>
        );
        break;
      case "chat":
        body = (
          <>
            <ComposerSettings
              enterSends={
                (projectView.data ?? deviceView.data)?.pages
                  .flatMap((page) => page.fields)
                  .find((field) => field.path.join(".") === "enter_sends")?.value !== false
              }
            />
            <ThreadGenerator key={project} project={project} />
            <SettingsSection id="side-threads" title={t("Subagents and side chats")}>
              <SettingsGroup>
                <div id="side-thread-open-target" tabIndex={-1} className="settings-anchor">
                  <SideChatOpenTargetSetting />
                </div>
              </SettingsGroup>
            </SettingsSection>
            <SessionLimits group="subagents" />
            <AgentDefaults area="chat" />
            <OpeningThreadsSettings />
          </>
        );
        break;
      case "voice":
        body = (
          <Embedded title={title}>
            <Suspense fallback={waiting(t("Reading voice settings…"))}>
              <VoiceSettings project={project} />
            </Suspense>
          </Embedded>
        );
        break;
      case "providers":
        body = (
          <Embedded title={title}>
            <Suspense fallback={waiting(t("Reading providers…"))}>
              <ProvidersPage session={session} project={project} openSession={openSession} />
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
            <ToolSettingsPage close={close} project={scope} skillScope={skillScope} />
          </Suspense>
        );
        break;
      case "mcp-servers":
        body = view.data ? (
          <SettingsSection title={title} hideTitle>
            <McpServers
              servers={view.data.mcp_servers}
              add={(name, target) => write(addMcpServer(scope ?? null, name, target))}
              remove={(at) => void write(removeMcpServer(scope ?? null, at))}
            />
          </SettingsSection>
        ) : (
          reading
        );
        break;
      case "archive":
        body = <ArchiveSettings />;
        break;
      case "threads":
        body = (
          <>
            <ThreadsSettings />
            <LimitRecoverySettings />
            <SessionLimits group="prune_sessions" />
          </>
        );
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
              <SettingsGroup id="project-order">
                <ProjectOrderSettings />
              </SettingsGroup>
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
  const failed = error || (drawsView && !remote && view.isError ? String(view.error) : "");
  const alert = failed && (
    <p role="alert" className="settings-alert">
      <PanelText text={failed} session="" />
    </p>
  );
  const scopeStrip = sectionScope === "scoped" && (
    <>
      <SettingsScope
        project={selectedProject}
        projectScope={projectScope}
        select={setProjectScope}
        notice={remote ? hostNotice : view.data?.notice}
        menu={hosts && <HostScopeSelect scopes={hosts} project={selectedProject} />}
      />
      {remote && <HostNotes scopes={remote} />}
    </>
  );
  // The keys of a page under a hidden title: the breadcrumb already names the page.
  const generatedSection = generated && (
    <SettingsSection title={title} hideTitle>
      {generated}
    </SettingsSection>
  );
  const empty = !remote && shown && !hasKeys && !body && (
    <p className="settings-waiting">{t("This page has no settings yet.")}</p>
  );
  // Device preferences drawn below the appearance editor.
  const below =
    !section.render && section.id === "appearance" ? (
      <>
        <TranscriptAppearanceSettings />
        <AgentDefaults area="appearance" />
        <SidebarLayoutEditor />
      </>
    ) : null;

  return (
    <section aria-label={t("Settings")} ref={root} tabIndex={-1} className="settings-page">
      <h1 className="settings-sr-only">{t("Settings")}</h1>
      <SettingsNav
        mcpErrors={skillScope?.remote_host ? 0 : mcpErrors.data}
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
                {!remote && shown?.note && <p className="settings-note">{shown.note}</p>}
                {remote && hostPage?.note && <p className="settings-note">{hostPage.note}</p>}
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

function ProjectOrderSettings() {
  const t = useTranslation();
  const [prefs, set] = useSidebarPrefs();
  const hints = useQuery(repositoryQuery).data;
  const keys = [
    ...new Set([...Array.from(hints?.values() ?? [], (hint) => hint.key), ...Object.keys(prefs.groupingOverrides)]),
  ].sort();
  const grouping = (key?: string) => (
    <select
      className="sb-input"
      aria-label={key ?? t("Project grouping")}
      value={key ? (prefs.groupingOverrides[key] ?? "inherit") : prefs.grouping}
      onChange={({ target: { value } }) => {
        const overrides = { ...prefs.groupingOverrides };
        if (value === "inherit" && key) delete overrides[key];
        else if (value === "repository" || value === "repository_path" || value === "separate") {
          if (!key) {
            void set("grouping", value);
            return;
          }
          overrides[key] = value;
        } else return;
        void set("groupingOverrides", overrides);
      }}
    >
      {key && <option value="inherit">{t("Use global grouping")}</option>}
      <option value="repository">{t("Group by repository")}</option>
      <option value="repository_path">{t("Group by repository path")}</option>
      <option value="separate">{t("Keep separate")}</option>
    </select>
  );
  return (
    <div className="sb-settings">
      <SettingRow
        title={t("Project grouping")}
        description={t("Combine matching repositories across environments.")}
        control={grouping()}
      />
      {keys.length > 0 && (
        <details>
          <summary>{t("Repository overrides")}</summary>
          {keys.map((key) => (
            <SettingRow
              key={key}
              title={key}
              description={t("Overrides the global grouping for this repository.")}
              control={grouping(key)}
            />
          ))}
        </details>
      )}
      <SettingRow
        title={t("Project order")}
        description={t("In Manual order, drag project folders in the sidebar.")}
        control={
          <select
            className="sb-input"
            aria-label={t("Project order")}
            value={prefs.projectSort}
            onChange={(event) => {
              const value = event.target.value;
              if (value === "updated_at" || value === "created_at" || value === "manual")
                void set("projectSort", value);
            }}
          >
            <option value="updated_at">{t("Recently updated")}</option>
            <option value="created_at">{t("Recently created")}</option>
            <option value="manual">{t("Manual")}</option>
          </select>
        }
      />
      <SettingRow
        title={t("Thread order")}
        control={
          <select
            className="sb-input"
            aria-label={t("Thread order")}
            value={prefs.threadSort}
            onChange={(event) => {
              const value = event.target.value;
              if (value === "updated_at" || value === "created_at") void set("threadSort", value);
            }}
          >
            <option value="updated_at">{t("Recently updated")}</option>
            <option value="created_at">{t("Recently created")}</option>
          </select>
        }
      />
    </div>
  );
}

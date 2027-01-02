// The settings page: T3 Code's settings shell over ADE's own settings. A grouped navigation with its search, a
// breadcrumb header, the sentence that says whose settings these are, and one column of sections. The keys of
// settings.json (#511) are read here for the picked scope, and each section draws its own rows of them.
// The shell is adapted from T3 Code, apps/web/src/routes/_chat.settings.tsx and
// apps/web/src/components/settings/SettingsBreadcrumb.tsx at 3f4e5a218213c8885d9fe10f2c4478829385e5fc.
// Copyright (c) 2026 T3 Tools Inc. MIT license in public/licenses/t3-code-MIT.txt.
// Nothing of T3 Connect is here. The window adds more sections through `sections` (settings-sections.ts).
import "./settings-page.css";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { lazy, Suspense, useEffect, useLayoutEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { AgentDefaults } from "./agent-defaults";
import { localeStore, useTranslation } from "./internationalization";
import {
  addMcpServer,
  removeMcpServer,
  resetProjectOverrides,
  setSetting,
  setSettingText,
  settingsView,
  type SettingField,
  type SettingsView,
} from "./ipc";
import { platformContext } from "./keys-context";
import type { Value } from "./linked-hosts-bindings";
import { refreshOwnSettings } from "./linked-hosts-ipc";
import { ease, ms, play } from "./motion";
import { PanelText } from "./panel-text";
import { usePhones } from "./phones";
import { ArchiveSettings } from "./settings-archive";
import { BotsSettings } from "./settings-bots";
import { ChatSettings } from "./settings-chat";
import { DiffsSettings } from "./settings-diffs";
import {
  DEVICE_ONLY_REASON,
  GeneratedFields,
  KeyRow,
  McpServers,
  SettingKeysContext,
  type SettingKeys,
} from "./settings-fields";
import { GeneralSettings, RestoreDeviceDefaults } from "./settings-general";
import { THIS_DEVICE } from "./settings-hosts";
import { HostNotes, HostScopeNotice, useHostNotice, useHostScopes, type HostScopes } from "./settings-hosts-view";
import { SettingsIcon } from "./settings-icons";
import type { FieldInheritance } from "./settings-inheritance";
import { keybindingsSection } from "./settings-keybindings";
import { isPlacedField } from "./settings-keys";
import { LabsNotice, LabsSettings } from "./settings-labs";
import {
  revealSettingsTarget,
  SettingsGroup,
  SettingsHashContext,
  SettingsLoading,
  SettingsLockContext,
  SettingsSection,
  SettingsTooltip,
} from "./settings-layout";
import { LicensesRow, OpenSourceLicenses } from "./settings-licenses";
import { maintenanceSections } from "./settings-maintenance";
import { SETTINGS_POPUPS, SettingsNav } from "./settings-nav";
import { escapeStep, isDrawn } from "./settings-nav-model";
import { resolveSettingsLocation, type SettingsLocation } from "./settings-routes";
import { folderName } from "./settings-scope";
import { ScopeSentence } from "./settings-scope-sentence";
import {
  builtInSections,
  fieldAnchor,
  GENERAL_SECTION,
  generatedSearchItems,
  mergeSections,
  navigationEntry,
  sectionOfRemote,
  sectionSearchItems,
  settingsNavGroups,
  withGeneratedSections,
  type SettingsSectionContext,
  type SettingsSectionDefinition,
} from "./settings-sections";
import { snapshotSection } from "./settings-snapshots";
import { languageField, startSettings } from "./settings-start";
import { ThreadsSettings } from "./settings-threads";
import { WorktreesSettings } from "./settings-worktrees";
import type { SkillScope } from "./skill-visibility";
import { toolSettingsView } from "./tool-settings-ipc";

const ScheduledTasksSettings = lazy(async () => ({
  default: (await import("./automations-tasks")).ScheduledTasksSettings,
}));
const AppearancePage = lazy(async () => ({ default: (await import("./appearance-page")).AppearancePage }));
const ProjectsSettings = lazy(async () => ({ default: (await import("./projects-settings")).ProjectsSettings }));
const AgentDocumentsPage = lazy(async () => ({
  default: (await import("./agent-documents-page")).AgentDocumentsPage,
}));
const ToolSettingsPage = lazy(async () => ({ default: (await import("./tool-settings-page")).ToolSettingsPage }));
const VoiceSettings = lazy(async () => ({ default: (await import("./voice-settings")).VoiceSettingsPanel }));
const ForgeSettings = lazy(async () => ({ default: (await import("./forge-settings")).ForgeSettingsSection }));
const UpdateSettings = lazy(async () => ({ default: (await import("./update-settings")).UpdateSettings }));
const ProvidersPage = lazy(async () => ({ default: (await import("./providers-page")).ProvidersPage }));
const EnvironmentsSettings = lazy(async () => ({
  default: (await import("./environment-page")).EnvironmentsSettings,
}));
const TailnetDevices = lazy(async () => ({ default: (await import("./environment-page")).TailnetDevices }));
const DeviceSettings = lazy(async () => ({ default: (await import("./device-settings")).DeviceSettings }));
const PendingSignIns = lazy(async () => ({ default: (await import("./external-mcp-settings")).PendingSignIns }));
const WebhooksSection = lazy(async () => ({ default: (await import("./external-mcp-settings")).WebhooksSection }));
const ClientAccessSettings = lazy(async () => ({
  default: (await import("./client-access-settings")).ClientAccessSettings,
}));
const WelcomePageSetting = lazy(async () => ({ default: (await import("./onboarding-settings")).WelcomePageSetting }));

// A window whose entry did not start Settings gets Broadcast mode and the shared language with the page's module.
startSettings();

/** A trigger whose menu, list or dialog is open: Escape is the popup's. */
const OPEN_TRIGGER = '[aria-haspopup][aria-expanded="true"], [role="combobox"][aria-expanded="true"]';

/** How long a link's row may take to appear, in frames: a lazy section, or keys still being read. */
const REVEAL_FRAMES = 180;

/** What marks a part of the page that is still being read. */
const LOADING_PART = "[data-settings-loading]";

/** Pages whose rows are this device's: at a project's scope they take no input. The other pages guard their own. */
const LOCKED_PAGES = new Set([GENERAL_SECTION, "chat", "diffs", "threads", "worktrees", "maintenance", "labs"]);

export interface SettingsPageProps {
  /** The chat's project. */
  project: string | undefined;
  session?: string;
  /**
   * Where the page opens: `/settings/<section>`, with `#<row>` for one row, as T3 Code writes its links, or a
   * section's name such as "Scheduled tasks". General when omitted or unknown.
   */
  initialPage?: string;
  /** The project picked when the page opens. */
  initialProject?: string;
  addProject?: () => void;
  sessionTitle?: string;
  skillScope?: SkillScope;
  openWorkflows?: () => void;
  startOn?: (command: string[], environment: string) => void;
  /** The chat's agent command, which a triage session runs. */
  agent: string[];
  close: () => void;
  openSession: (id: string) => void;
  /** Saves what is unsent before an update restarts the app. */
  prepareRestart: () => Promise<void>;
  /**
   * Sections the app adds: the browser, an integration. One whose `id` is a section the page has takes that page
   * over; a new one joins its `group`, after the section `after` names.
   */
  sections?: readonly SettingsSectionDefinition[];
}

export function SettingsPage({
  initialPage,
  initialProject,
  addProject,
  sessionTitle,
  skillScope,
  openWorkflows,
  session,
  startOn,
  project,
  agent,
  close,
  openSession,
  prepareRestart,
  sections: added,
}: SettingsPageProps) {
  const t = useTranslation();
  const client = useQueryClient();
  /** The project the scoped pages edit; null for all of them, where the page starts, as in T3 Code. */
  const [picked, setPicked] = useState<string | null>(initialProject ?? null);
  /** On a quiet page: the project a row's layers button led to. */
  const [jump, setJump] = useState<string | null>(null);
  /** Where the user went; until then the page shows where `initialPage` leads, read again as the keys arrive. */
  const [navigated, setNavigated] = useState<SettingsLocation | null>(null);
  const [error, setError] = useState("");
  const root = useRef<HTMLElement>(null);

  const deviceView = useQuery({ queryKey: ["settings", null], queryFn: () => settingsView(null) });
  const overrides = useMemo(() => projectOverrides(deviceView.data), [deviceView.data]);

  // The app's own sections. They change with the words of the agent's command alone: the window hands a new array
  // and a new function each time it draws.
  const command = JSON.stringify(agent);
  const showSession = useRef(openSession);
  useEffect(() => {
    showSession.current = openSession;
  });
  const own = useMemo(
    () => [
      ...maintenanceSections({
        command: JSON.parse(command) as string[],
        openSession: (id) => showSession.current(id),
      }),
      keybindingsSection,
      ...(platformContext().isDesktop && platformContext().isMac ? [snapshotSection] : []),
    ],
    [command],
  );

  const phones = !!usePhones();
  const sections: readonly SettingsSectionDefinition[] = useMemo(
    () =>
      withGeneratedSections(
        // The window's sections come last: one under an id the page has takes that page over.
        mergeSections<SettingsSectionDefinition>(builtInSections({ phones }), [...own, ...(added ?? [])]),
        deviceView.data,
      ),
    [phones, own, added, deviceView.data],
  );
  const items = useMemo(
    () =>
      [...sectionSearchItems(sections), ...generatedSearchItems(deviceView.data, sections)].filter(
        (item) => !["thread-popout-windows", "app-icon"].includes(item.id) || platformContext().isDesktop,
      ),
    [sections, deviceView.data],
  );
  const groups = useMemo(() => settingsNavGroups(sections), [sections]);

  const initial = useMemo(() => resolveSettingsLocation(initialPage, sections, items), [initialPage, sections, items]);
  const location = navigated ?? initial;
  const section = sections.find((known) => known.id === location.section) ?? sections[0]!;
  const { hash } = location;

  const sectionScope = section.scope ?? "scoped";
  const hosts = useHostScopes({ active: sectionScope !== "device", project: picked, local: setPicked });
  const hostNotice = useHostNotice(hosts);
  const scoped = sectionScope === "scoped" || (sectionScope === "quiet" && !!hosts);
  const scopePath = scoped ? picked : sectionScope === "quiet" ? jump : null;
  const scope = scopePath ?? undefined;
  const pickScope = (path: string | null) => (scoped ? setPicked(path) : setJump(path));
  /** The other computers' settings this section edits; null on a section of this device and at its own scopes. */
  const remote = scoped && hosts?.reads ? hosts : null;
  const projectView = useQuery({
    queryKey: ["settings", scopePath],
    queryFn: () => settingsView(scopePath),
    enabled: scopePath !== null,
  });
  const view = scope ? projectView : deviceView;
  const mcpErrors = useQuery({
    queryKey: ["tool-settings", picked],
    queryFn: () => toolSettingsView(picked),
    enabled: !skillScope?.remote_host,
    select: (tools) => tools.mcp.errors.length,
    staleTime: 30_000,
  });

  const open = (id: string, row = "") => {
    setNavigated({ section: id, hash: row });
    if (id === section.id) return;
    setError("");
    setJump(null);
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

  const deviceFields = fieldsOf(deviceView.data);
  const fields = scope ? fieldsOf(projectView.data) : deviceFields;
  const keys: SettingKeys = remote
    ? remoteKeys(remote)
    : {
        scope: scope ? "project" : "device",
        fields,
        // A key only this device sets is absent from the project's own; it is drawn with the value in effect.
        inherited:
          scope && projectView.data
            ? deviceFields.filter((field) => !fields.some((other) => samePath(other, field)))
            : [],
        projectName: scope && folderName(scope),
        device: scope ? deviceFields : undefined,
        projects: scope ? undefined : overrides,
        set: (field, value) => void write(setSetting(scopePath, field.path, value)),
        type: (field, typed) => write(setSettingText(scopePath, field.path, typed)),
        resetOverride: (field) => {
          const paths = overrides.get(JSON.stringify(field.path))?.flatMap((entry) => entry.path ?? []) ?? [];
          void write(resetProjectOverrides(field.path, paths));
        },
        openProject: (field, path) => {
          if (!path) return;
          pickScope(path);
          open(section.id, fieldAnchor(field.path));
        },
      };

  // A device without a language of its own follows `language` of settings.json.
  const sharedLanguage = languageField(deviceView.data)?.value;
  const deviceRead = deviceView.data !== undefined;
  useEffect(() => {
    if (deviceRead) localeStore.setSettingsLanguage(sharedLanguage);
  }, [deviceRead, sharedLanguage]);

  // The page takes the focus when it opens, unless a section already took it. PageModal gives it back.
  useEffect(() => {
    const node = root.current!;
    if (!node.contains(document.activeElement)) node.focus({ preventScroll: true });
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
      // Marked handled: a section that listens on the window does not close the page twice.
      event.preventDefault();
      close();
    };
    document.addEventListener("keydown", onKey);
    return () => document.removeEventListener("keydown", onKey);
  }, [close, ownsEscape]);

  const sectionId = section.id;
  const shownSection = useRef(sectionId);
  useLayoutEffect(() => {
    if (shownSection.current === sectionId) return;
    shownSection.current = sectionId;
    const drawn = root.current!.querySelector("[data-settings-section-body]")!;
    play(drawn, [{ opacity: 0, translate: "0 4px" }, {}], { duration: ms.fast, ease: ease.enter });
  }, [sectionId]);

  // A link or a search result names a row: it is scrolled into view, focused and flashed once it is on the page.
  const read = view.data;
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
  }, [hash, sectionId, read, locate]);

  const title = t(section.title);
  const context: SettingsSectionContext = { project: scope, chatProject: project, hash, close, open: openTarget };
  const sectionBody = (): ReactNode => {
    if (section.render) return section.render(context);
    switch (section.id) {
      case GENERAL_SECTION:
        return (
          <>
            <GeneralSettings />
            <AgentDefaults area="general" />
          </>
        );
      case "appearance":
        return (
          <>
            <AppearancePage close={close} target={hash} embedded />
            <AgentDefaults area="appearance" />
          </>
        );
      case "chat":
        return <ChatSettings project={project} />;
      case "diffs":
        return <DiffsSettings />;
      case "voice":
        return <VoiceSettings project={project} />;
      case "providers":
        return (
          <Embedded title={title}>
            <ProvidersPage session={session} project={project} openSession={openSession} />
          </Embedded>
        );
      case "bots":
        return (
          <SettingsSection title={title} hideTitle>
            <SettingsGroup>
              <BotsSettings />
            </SettingsGroup>
          </SettingsSection>
        );
      case "tools":
        return (
          <ToolSettingsPage
            shared={{
              servers: view.data?.mcp_servers ?? [],
              add: (name, target) => write(addMcpServer(scopePath, name, target)),
              remove: (at) => write(removeMcpServer(scopePath, at)),
            }}
            project={scope}
            skillScope={skillScope}
          />
        );
      case "instructions":
        return <AgentDocumentsPage key={scope} project={scopePath} />;
      case "threads":
        return <ThreadsSettings project={scope} />;
      case "devices":
        return <DeviceSettings />;
      case "scheduled-tasks":
        return (
          <ScheduledTasksSettings
            project={scope}
            agent={agent}
            session={session ? { id: session, title: sessionTitle || session } : undefined}
            openSession={openSession}
          />
        );
      case "projects":
        return <ProjectsSettings project={scope} pick={pickScope} addProject={addProject} />;
      case "source-control":
        return <ForgeSettings project={scope} />;
      case "worktrees":
        return <WorktreesSettings project={scope} chatProject={project} />;
      case "connections":
        return <EnvironmentsSettings start={startOn} />;
      case "access":
        return (
          <>
            <PendingSignIns />
            <ClientAccessSettings />
            <WebhooksSection />
            <TailnetDevices />
          </>
        );
      case "labs":
        return <LabsSettings openWorkflows={openWorkflows} />;
      case "archive":
        return <ArchiveSettings project={picked} />;
      case "about":
        return (
          <>
            <SettingsSection id="about" title={t("App")}>
              <SettingsGroup>
                <UpdateSettings prepareRestart={prepareRestart} />
                <WelcomePageSetting />
              </SettingsGroup>
            </SettingsSection>
            <SettingsSection id="legal" title={t("Legal")}>
              <SettingsGroup>
                <LicensesRow open={() => open("open-source-licenses")} />
              </SettingsGroup>
            </SettingsSection>
          </>
        );
      case "open-source-licenses":
        return <OpenSourceLicenses />;
      default:
        // A page generated from `Settings` alone: its keys are the whole section.
        return null;
    }
  };

  const leftOver = generatedPages(section, view.data)
    .map((page) => ({ ...page, fields: page.fields.filter((field) => !isPlacedField(field)) }))
    .filter((page) => page.fields.length > 0);
  // The one built-in page that is its keys alone.
  const waits = section.id === "environment" && !view.data && !view.isError;
  const readsKeys = sectionScope !== "device" || !!section.generated;
  const failed = error || (readsKeys && !remote && view.isError ? String(view.error) : "");
  const top = (
    <>
      {failed && (
        <p role="alert" className="settings-alert">
          <PanelText text={failed} session="" />
        </p>
      )}
      {section.id === "labs" && <LabsNotice />}
      {(scoped || scope) && (
        <ScopeSentence
          project={scopePath}
          pick={pickScope}
          scopes={scoped ? hosts : null}
          notice={remote ? hostNotice : view.data?.notice}
        />
      )}
      {remote && <HostNotes scopes={remote} />}
    </>
  );
  const page = remote ? (
    <RemoteSection section={section} title={title} remote={remote} />
  ) : (
    <Suspense fallback={<SettingsLoading />}>
      {waits && <SettingsLoading />}
      {sectionBody()}
      {leftOver.map((kept) => (
        <SettingsSection key={kept.title} title={title} hideTitle>
          {kept.note && <p className="settings-note">{t(kept.note)}</p>}
          <GeneratedFields fields={kept.fields} />
        </SettingsSection>
      ))}
    </Suspense>
  );
  const locked = scope && LOCKED_PAGES.has(section.id) ? t(DEVICE_ONLY_REASON) : "";
  const body = { id: `settings-page-${section.id}`, tabIndex: -1, "data-settings-section-body": true };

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
          <nav aria-label={t("Settings breadcrumb")} className="settings-breadcrumb">
            <ol>
              <li>{t("Settings")}</li>
              <li aria-hidden="true">/</li>
              <li aria-current="page">
                <span id="settings-breadcrumb-current">{title}</span>
              </li>
            </ol>
          </nav>
          <div className="settings-header-actions">
            {section.id === GENERAL_SECTION && <RestoreDeviceDefaults />}
            <SettingsTooltip label={t("Close (Esc)")}>
              <button
                type="button"
                aria-label={t("Close")}
                className="settings-header-button settings-close"
                onClick={close}
              >
                <SettingsIcon name="x" />
              </button>
            </SettingsTooltip>
          </div>
        </header>
        <SettingsHashContext value={hash}>
          <SettingKeysContext value={keys}>
            <SettingsLockContext value={locked}>
              {section.layout === "fill" ? (
                <div key={section.id} data-settings-page-scroll className="settings-fill">
                  <div className="settings-fill-top">{top}</div>
                  <div {...body} className="settings-fill-body">
                    {page}
                  </div>
                </div>
              ) : (
                <div key={section.id} data-settings-page-scroll className="settings-scroll">
                  <div {...body} className="settings-column">
                    {top}
                    {page}
                  </div>
                </div>
              )}
            </SettingsLockContext>
          </SettingKeysContext>
        </SettingsHashContext>
      </div>
    </section>
  );
}

const samePath = (left: SettingField, right: SettingField) => JSON.stringify(left.path) === JSON.stringify(right.path);

const fieldsOf = (view: SettingsView | undefined) => view?.pages.flatMap((page) => page.fields) ?? [];

const generatedPages = (section: SettingsSectionDefinition, view: SettingsView | undefined) =>
  view?.pages.filter((page) => section.generated?.includes(page.title)) ?? [];

/** The projects whose own settings win over this device's, by the key's path as JSON. */
function projectOverrides(view: SettingsView | undefined) {
  const byKey = new Map<string, FieldInheritance["overriddenBy"][number][]>();
  for (const [path, key, value] of view?.project_overrides ?? []) {
    const entries = byKey.get(JSON.stringify(key)) ?? [];
    entries.push({ path, project: folderName(path), value });
    byKey.set(JSON.stringify(key), entries);
  }
  // Two projects of one folder name are told apart by their paths.
  for (const [key, entries] of byKey) {
    const named = entries.map((entry) => {
      const shared = entries.filter((other) => other.project === entry.project).length > 1;
      return shared ? { ...entry, project: entry.path ?? entry.project } : entry;
    });
    byKey.set(key, named);
  }
  return byKey;
}

/** The keys as the picked computers hold them; a change goes to each. */
function remoteKeys(remote: HostScopes): SettingKeys {
  const fields = remote.pages.flatMap((page) => page.fields);
  const known = (field: SettingField) => fields.find((other) => samePath(other, field)) ?? null;
  return {
    scope: remote.reads!.some((read) => read.target.project !== null) ? "project" : "device",
    fields,
    inherited: [],
    set: (field, value) =>
      void remote.change(known(field), { kind: "set", path: field.path, value: (value ?? null) as Value }),
    type: (field, typed) => remote.change(known(field), { kind: "type", path: field.path, typed }),
    resetOverride: () => undefined,
    openProject: () => undefined,
  };
}

/** What another computer lets this one change on a page: the keys of settings.json, and nothing of the page's own. */
function RemoteSection({
  section,
  title,
  remote,
}: {
  section: SettingsSectionDefinition;
  title: string;
  remote: HostScopes;
}) {
  const t = useTranslation();
  const thisDevice = () => remote.select(THIS_DEVICE);
  const [single, another] = remote.reads!;
  // One computer's own list or map: several at once have no value to show for all of them.
  if (another && (section.id === "environment" || section.id === "tools"))
    return <HostScopeNotice text={t("Choose one computer: each has its own list here.")} device={thisDevice} />;
  if (section.id === "tools") {
    const settings = single?.settings;
    if (!settings) return null;
    return (
      <SettingsSection title={title} hideTitle>
        <SettingsGroup>
          <McpServers
            servers={settings.mcp_servers}
            locked={settings.mcp_locked}
            add={(name, target) => remote.change(null, { kind: "add_server", name, target })}
            remove={(at) => {
              const name = settings.mcp_servers[at]?.name;
              if (name !== undefined) void remote.change(null, { kind: "remove_server", name });
            }}
          />
        </SettingsGroup>
      </SettingsSection>
    );
  }
  const { keys, pages } = sectionOfRemote(section, remote.pages);
  const rows = (fields: readonly SettingField[]) => (
    <SettingsGroup>
      {fields.map((field) => (
        <KeyRow key={field.path.join(".")} path={field.path.join(".")} />
      ))}
    </SettingsGroup>
  );
  if (keys.length > 0 || pages.length > 0)
    return (
      <>
        {keys.length > 0 && (
          <SettingsSection title={title} hideTitle>
            {rows(keys)}
          </SettingsSection>
        )}
        {pages.map((page) => (
          <SettingsSection
            key={page.title}
            title={t(page.title)}
            hideTitle={page.title === section.title}
            description={page.note && t(page.note)}
          >
            {rows(page.fields)}
          </SettingsSection>
        ))}
      </>
    );
  if (!remote.reads!.every((read) => read.settings || read.error)) return null;
  return <HostScopeNotice text={t("Nothing here can be changed on another computer.")} device={thisDevice} />;
}

/** A section another file draws whole, under a title only assistive tech needs: the breadcrumb already shows it. */
function Embedded({ title, children }: { title: string; children: ReactNode }) {
  return (
    <SettingsSection title={title} hideTitle>
      <div className="settings-embed">{children}</div>
    </SettingsSection>
  );
}

// What the command palette offers with what is open now: the actions before anything is typed, and what typing finds.
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { notify } from "./add-project-toasts";
import { appearanceStore, useAppearance } from "./appearance";
import { knownThemes } from "./appearance-store";
import { paletteFor, SHIPPED_PALETTES, supportsMode, type Mode, type Palette, type Theme } from "./appearance-themes";
import { openBots } from "./bots-events";
import { useBots } from "./bots-ipc";
import { roomsOf } from "./bots-model";
import { useServers } from "./browser-servers";
import { composerDraft } from "./desktop-linked-prompt";
import { TRIAGE_ACTION } from "./diagnostics-triage";
import { useTranslation } from "./internationalization";
import { projects, setProject, type Row, type SessionInfo } from "./ipc";
import { COMMANDS, labelParts, type CommandId, type Stroke } from "./keys";
import { isScratch } from "./navigation";
import {
  ACTIONS,
  applies,
  commandIcon,
  NEW_HERE,
  NEW_IN,
  NO_PROJECT,
  projectRows,
  recentSessions,
  THEME_PICKER,
  threadEntry,
  threadMenuEntries,
  type Entry,
  type PaletteKind,
} from "./palette-model";
import { usePhones } from "./phones";
import { usePreviewPorts } from "./preview-ports";
import { restartFor } from "./session-restart";
import { settingsPath } from "./settings-routes";
import { builtInSections, sectionLabel, sectionSearchItems } from "./settings-sections";
import { useDevicePreferences } from "./settings-store";
import type { MenuNode } from "./sidebar-model";
import { useCanMarkUnread, useSidebarPrefs } from "./sidebar-prefs";
import { paletteItems, type Action } from "./worktrees";

export type PaletteActions = {
  keys: Map<CommandId, Stroke | null>;
  run: (id: CommandId) => void;
  /** The project's scripts. */
  actions: Action[];
  runScript: (action: Action) => void;
  /** Thread `id`'s title menu; null for a draft, which has none. */
  threadMenu: (id: string) => { entries: MenuNode[]; run: (choice: string) => void } | null;
  openMcp: () => void;
  openPanel: (kind: "linked_items" | "subagents") => void;
  openProject: (path: string) => void;
  openProjectSettings: (path: string) => void;
  openSettings: (section: string) => void;
  newProject: () => void;
  newProjectSession: (path: string) => void;
  openBrowser: (url: string) => void;
  sessions: SessionInfo[];
  openSession: (id: string) => void;
  /** Each session's row in the sidebar. */
  rows: Map<string, Row>;
  /** The chat's session, whose folder the two file views read. */
  chat: string | undefined;
};

/** What runs on after the palette has closed. */
export type PaletteStarts = {
  triage: () => void;
  coordinator: (source: string) => void;
  ports: () => void;
  linkPullRequest: () => void;
};

const VIEWS: Partial<Record<CommandId, PaletteKind>> = {
  "ade::QuickOpen": "files",
  "ade::SearchFiles": "search",
  "ade::SearchSessions": "found",
  "ade::JumpPalette": "sessions",
};

const WORDS: Partial<Record<CommandId, string[]>> = {
  "ade::NewScratchSession": ["new thread", "no project", "none", "chat"],
  "ade::QuickOpen": ["open file", "file picker", "find file", "quick open"],
  "ade::SearchFiles": ["find in files", "grep", "content search", "text search"],
  "ade::OpenSettings": ["preferences", "configuration", "keybindings"],
  "ade::ShowUsage": ["tokens", "cost", "spend", "limits", "stats"],
  "ade::ShowWrapped": ["wrapped", "year", "recap", "review", "2026", "stats", "share"],
  "ade::OpenWorkflows": ["runs", "automation", "definitions", "schedule"],
};

const baseName = (path: string) => path.split(/[\\/]/).filter(Boolean).at(-1) ?? path;

function previews(theme: Theme) {
  return (["light", "dark"] as const)
    .filter((mode) => supportsMode(theme, mode))
    .map((mode) => {
      const shipped = SHIPPED_PALETTES[mode];
      const colors: Palette = { ...shipped, ...paletteFor(theme, mode) };
      const accent = colors["primary.background"]!;
      return [
        colors.background!,
        colors.foreground!,
        accent.startsWith("ACCENT") ? "var(--system-accent)" : accent,
      ] as const;
    });
}

export function usePaletteEntries(props: PaletteActions, start: PaletteStarts, on: boolean) {
  const { keys, run, sessions, rows, chat } = props;
  const t = useTranslation();
  const client = useQueryClient();
  const [sidebar, setSidebar, views] = useSidebarPrefs();
  const active = sessions.find((session) => session.id === chat);
  const local = active && !isScratch(active) && !active.remote_host ? active : undefined;
  const forwards = usePreviewPorts(active?.remote_host ? active.id : undefined, on);
  const folders = useQuery({ queryKey: ["projects"], queryFn: projects, enabled: on });
  const servers = useServers(local?.id, on);
  const appearance = useAppearance();
  const { data: botsView } = useBots(useDevicePreferences().showBots && on);
  const phones = usePhones();
  const unread = views?.sessions.find((session) => session.id === chat)?.unread;
  const canMark = useCanMarkUnread(on && !unread ? chat : undefined);

  const keysOf = (id: CommandId) => {
    const key = keys.get(id);
    return key ? labelParts(key) : undefined;
  };
  const failed = (title: string) => (error: unknown) =>
    notify({ type: "error", title: t(title), description: String(error) });

  const entryOf = (session: SessionInfo): Entry => {
    const row = rows.get(session.id);
    return {
      ...threadEntry(session, {
        project: row?.project_label ?? session.folder,
        mark: sidebar.projectIcons[session.project],
        scratch: isScratch(session),
        host: session.remote_host ?? "",
        branch: session.branch ?? "",
        worktree: !session.remote_host && session.cwd !== session.project,
        agent: row?.agent,
        current: session.id === chat,
      }),
      session: session.id,
      status: row?.status,
      time:
        row && (/\d/.test(row.ago) ? t(`{count}${row.ago.at(-1)} ago`, { count: row.ago.slice(0, -1) }) : t(row.ago)),
    };
  };
  const recent = recentSessions(sessions, chat).map((session) => ({ ...entryOf(session), group: "Recent Threads" }));

  const known = (folders.data ?? []).map((project) => ({ ...project, name: project.name || baseName(project.path) }));
  const here = local && known.find((project) => project.path === local.project);
  const hereName = local && (here?.name ?? baseName(local.project));
  const pinProject = (path: string, pinned: boolean) =>
    void setProject(path, { pinned })
      .then(() => Promise.all(["projects", "sidebar"].map((key) => client.invalidateQueries({ queryKey: [key] }))))
      .catch(failed("Could not save the project"));
  const mark = (name: string, path: string) => ({ label: name, icon: sidebar.projectIcons[path] });
  const isHere = ({ path }: { path: string }) => path === local?.project;

  const command = (id: CommandId, label: string): Entry => {
    const view = VIEWS[id];
    const entry: Entry = {
      id,
      group: ACTIONS,
      label: t(label),
      icon: commandIcon(id),
      keys: keysOf(id),
      keywords: WORDS[id],
      description: id === "desktop::CopyReference" ? active?.title : undefined,
    };
    return view ? { ...entry, view } : { ...entry, select: () => run(id) };
  };

  const menu = chat ? props.threadMenu(chat) : null;
  const open = { project: !!local, thread: !!active, draft: !!chat && !!composerDraft(chat)?.text.trim() };
  const actions = COMMANDS.filter(({ id }) => applies(id, open)).map(({ id, title }) => command(id, title));
  const act = (entry: Omit<Entry, "group">) => actions.push({ ...entry, group: ACTIONS });

  if (local && hereName)
    act({
      id: NEW_HERE,
      label: t("New thread in {project}", { project: hereName }),
      strong: hereName,
      icon: "square-pen",
      keywords: ["chat", "create", "draft"],
      // The key starts in the open checkout, which is the project only outside a worktree.
      keys: local.cwd === local.project ? keysOf("ade::NewLocalSession") : undefined,
      select: () => props.newProjectSession(local.project),
    });
  const currentFirst = known.toSorted((a, b) => Number(isHere(b)) - Number(isHere(a)));
  const inProject = currentFirst.map(({ name, path, pinned }): Entry => ({
    id: "new-in:" + path,
    group: "Projects",
    label: name,
    description: [isHere({ path }) && t("Current"), t("Local"), path].filter(Boolean).join(" · "),
    below: true,
    mark: mark(name, path),
    pin: { pinned, toggle: () => pinProject(path, !pinned) },
    jumps: true,
    select: () => props.newProjectSession(path),
  }));
  const noProject: Entry = {
    id: "new-in",
    group: "Projects",
    label: t("No project"),
    icon: "message-square-dashed",
    keywords: ["without project", "none", "chat"],
    keys: keysOf(NO_PROJECT),
    select: () => run(NO_PROJECT),
  };
  const addProject: Entry = {
    id: "new-in",
    group: "Projects",
    label: t("Add project"),
    icon: "folder-plus",
    keys: keysOf("ade::AddProject"),
    select: () => run("ade::AddProject"),
  };
  act({
    id: NEW_IN,
    label: t("New thread in..."),
    icon: "square-pen",
    keywords: ["project", "pick", "choose", "select"],
    submenu: folders.data && !inProject.length ? [addProject] : projectRows(inProject, noProject),
  });
  act({
    id: TRIAGE_ACTION.id,
    label: t(TRIAGE_ACTION.label),
    description: t("An agent investigates an Agent problem and helps file an issue"),
    icon: "bug",
    keywords: [...TRIAGE_ACTION.keywords],
    select: start.triage,
  });
  if (active?.remote_host && forwards.data && !forwards.data.reason)
    act({
      id: "ports",
      label: t("Forwarded ports"),
      icon: "network",
      keywords: ["preview tunnel", "remote localhost"],
      select: start.ports,
    });
  const linked = !!active?.pull_requests?.length;
  if (menu && linked)
    act({
      id: "action:copy-thread-link",
      label: t("Copy thread link"),
      description: active.title,
      icon: "link",
      keywords: ["share", "link"],
      select: () => menu.run("copy-thread"),
    });
  if (local || linked)
    act({
      id: "action:linked-items",
      label: t("Show linked items"),
      icon: "link-2",
      keywords: ["pull requests", "issues", "stack", "prs"],
      disabled: !linked,
      select: () => props.openPanel("linked_items"),
    });
  if (local)
    act({
      id: "action:link-pull-request",
      label: t("Link pull request to thread"),
      icon: "link-2",
      keywords: ["pr", "attach", "stack"],
      select: start.linkPullRequest,
    });
  if (active)
    act({
      id: "action:subagents",
      label: t("Show subagents"),
      icon: "bot",
      keywords: ["agents", "delegated", "children", "panel"],
      disabled: !rows.get(active.id)?.children,
      select: () => props.openPanel("subagents"),
    });
  const restart = restartFor(chat);
  if (restart)
    act({
      id: "action:restart-agent-session",
      label: t("Restart agent session"),
      icon: "rotate-ccw",
      keywords: ["reset", "reload", "skills", "plugins", "mcp"],
      select: restart,
    });
  if (active && !active.private && !active.remote_host)
    act({
      id: "action:new-coordinator-session",
      label: t("New coordinator thread"),
      icon: "users",
      keywords: ["crew", "tasks", "agents"],
      select: () => start.coordinator(active.id),
    });
  if (menu)
    actions.push(
      ...threadMenuEntries(menu.entries, { run: menu.run, keysOf, label: t }).filter(
        ({ id }) => id !== "thread:mark-unread" || canMark,
      ),
    );
  act({
    id: "action:new-project",
    label: t("New project"),
    icon: "folder-git-2",
    keywords: ["create project", "empty", "repository", "git init"],
    select: props.newProject,
  });
  act({
    id: THEME_PICKER,
    label: t("Change theme"),
    icon: "palette",
    keys: keysOf("theme.select"),
    keywords: ["appearance", "colors", "palette"],
    submenu: knownThemes(appearance).map((theme) => {
      const modes = (["light", "dark"] as const).filter((mode) => supportsMode(theme, mode));
      const slots = { light: "lightTheme", dark: "darkTheme" } as const;
      let only: string | undefined;
      if (modes.length === 1) only = modes[0] === "light" ? t("For light mode") : t("For dark mode");
      return {
        id: "theme:" + theme.id,
        group: "Change theme",
        label: theme.name,
        description: only,
        icon: "palette" as const,
        keywords: ["theme", "appearance"],
        previews: previews(theme),
        tag: appearance.settings[slots[shownMode()]] === theme.id ? t("Current") : undefined,
        select: () => appearanceStore().update(Object.fromEntries(modes.map((mode) => [slots[mode], theme.id]))),
      };
    }),
  });
  act({
    id: "appearance-picker",
    label: t("Change appearance"),
    icon: "monitor",
    keys: keysOf("appearance.cycle"),
    keywords: ["light", "dark", "system", "mode", "toggle"],
    submenu: (
      [
        ["system", "System", "monitor"],
        ["light", "Light", "sun"],
        ["dark", "Dark", "moon"],
      ] as const
    ).map(([scheme, name, icon]) => ({
      id: "appearance:" + scheme,
      group: "Change appearance",
      label: t(name),
      icon,
      keywords: ["appearance", "mode"],
      tag: appearance.settings.scheme === scheme ? t("Current") : undefined,
      select: () => appearanceStore().update({ scheme }),
    })),
  });
  act({
    id: "action:theme-editor",
    label: t("Toggle theme editor"),
    icon: "palette",
    keys: keysOf("themeEditor.toggle"),
    keywords: ["theme", "appearance", "colors", "palette", "customize"],
    select: () => run("themeEditor.toggle"),
  });
  if (views)
    act({
      id: "action:toggle-boring-sidebar",
      label: sidebar.boring ? t("Turn off boring sidebar") : t("Turn on boring sidebar"),
      icon: "folder",
      keywords: [
        "toggle boring sidebar",
        "project folders",
        "group by project",
        t("Boring sidebar (group by project)"),
      ],
      select: () => void setSidebar("boring", !sidebar.boring).catch(failed("Could not save sidebar settings")),
    });
  act({
    id: "connect-agent-mcp",
    label: t("Use Agent in another app (MCP)"),
    icon: "plug",
    keywords: ["OAuth", "MCP", "endpoint"],
    select: props.openMcp,
  });
  if (local && here) {
    act({
      id: "action:project-pin",
      label: here.pinned ? t("Unpin project") : t("Pin project"),
      description: here.name,
      icon: here.pinned ? "pin-off" : "pin",
      keywords: ["favorite"],
      select: () => pinProject(here.path, !here.pinned),
    });
  }
  if (local)
    act({
      id: "action:project-settings",
      label: t("Project settings"),
      description: hereName,
      icon: "folder",
      keywords: ["scripts", "worktrees"],
      select: () => props.openProjectSettings(local.project),
    });
  for (const item of paletteItems(props.actions)) {
    const action = props.actions.find((action) => item.id === `script.${action.id}.run`)!;
    act({ ...item, icon: "play", select: () => props.runScript(action) });
  }

  const sections = builtInSections({ phones: !!phones });
  const found: Entry[] = [
    ...known.map(({ name, path }): Entry => ({
      id: "project:" + path,
      group: "Projects",
      label: name,
      description: `${t("Local")} · ${path}`,
      below: true,
      mark: mark(name, path),
      submenu: [
        { id: "open", group: name, label: t("Open project"), icon: "folder", select: () => props.openProject(path) },
        {
          id: "new",
          group: name,
          label: t("New thread in project"),
          icon: "square-pen",
          select: () => props.newProjectSession(path),
        },
        {
          id: "settings",
          group: name,
          label: t("Project settings"),
          icon: "settings",
          select: () => props.openProjectSettings(path),
        },
      ],
    })),
    ...sections.map((section): Entry => ({
      id: "settings:" + section.id,
      group: "Settings",
      label: t(section.title),
      icon: "settings",
      select: () => props.openSettings(section.id),
    })),
    ...sectionSearchItems(sections).flatMap((item): Entry[] => {
      const section = sectionLabel(sections, item.section);
      if (item.title === section) return [];
      return [
        {
          id: `setting:${item.section}#${item.id}`,
          group: "Settings",
          label: t(item.title),
          description: t(section),
          icon: "settings",
          keywords: item.searchTerms?.map((term) => t(term)),
          select: () => props.openSettings(settingsPath({ section: item.section, hash: item.id })),
        },
      ];
    }),
    ...(forwards.data?.items ?? []).map((item): Entry => ({
      id: "forward:" + item.port,
      group: "Forwarded ports",
      label: "localhost:" + item.port,
      icon: "network",
      description: active?.remote_host ?? undefined,
      select: () => props.openBrowser("http://127.0.0.1:" + item.local),
    })),
    ...(servers.data ?? []).map((server): Entry => ({
      id: "local:" + server.port,
      group: "Local servers",
      label: "localhost:" + server.port,
      icon: "globe",
      description: server.command,
      select: () => props.openBrowser("http://localhost:" + server.port),
    })),
    ...(botsView?.bots ?? []).map((bot): Entry => ({
      id: "bot:" + bot.id,
      group: "Bots",
      label: bot.name,
      description: bot.role,
      icon: "bot",
      select: () => openBots({ page: "bot", id: bot.id }),
    })),
    ...(botsView ? roomsOf(botsView) : []).map((room): Entry => ({
      id: "bot:" + room.id,
      group: "Group conversations",
      label: room.name,
      description: room.members.flatMap((id) => botsView?.bots.find((bot) => bot.id === id)?.name ?? []).join(", "),
      icon: "users",
      select: () => openBots({ page: "room", id: room.id }),
    })),
  ];
  return { actions, recent, found, entryOf, active, project: rowLabel(active, rows) };
}

const shownMode = (): Mode => (document.documentElement.dataset.theme === "dark" ? "dark" : "light");
const rowLabel = (session: SessionInfo | undefined, rows: Map<string, Row>) =>
  session && (rows.get(session.id)?.project_label ?? session.folder);

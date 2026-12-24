import { describe, expect, test } from "vitest";
import type { SettingField, SettingsView } from "./ipc";
import {
  availableSections,
  builtInSections,
  fieldAnchor,
  isAdvancedField,
  isReplacedField,
  mergeSections,
  REPLACED_FIELDS,
  sectionForGenerated,
  settingsNavGroups,
  withGeneratedSections,
  type SettingsSectionMeta,
} from "./settings-sections";

const titles = (sections: readonly SettingsSectionMeta[]) => sections.map((section) => section.title);
const field = (path: string[], value: unknown): SettingField =>
  ({
    path,
    label: path.at(-1),
    kind: "text",
    choices: [],
    value,
    own: "",
    set_here: false,
    marker: "",
    locked: false,
  }) as SettingField;
const view = (pages: string[]) =>
  ({
    pages: pages.map((title) => ({ title, note: null, fields: [] })),
    mcp_servers: [],
    diagnostics: { version: "", policy: "", log: "", tail: "" },
    notice: "",
  }) as unknown as SettingsView;

describe("the sections of Settings", () => {
  test("the navigation keeps T3 Code's five groups and their order, two of them without a visible heading", () => {
    const groups = settingsNavGroups(builtInSections({ project: true, phones: true }));
    expect(groups.map((group) => [group.heading, group.headingHidden ?? false])).toEqual([
      ["Preferences", true],
      ["Agents", false],
      ["Code", false],
      ["Connections", false],
      ["More", true],
    ]);
    expect(groups.map((group) => titles(group.sections))).toEqual([
      // T3 Code's order: General, Appearance, Chat. Notifications and Voice are pages ADE had.
      ["General", "Appearance", "Chat", "Notifications", "Voice"],
      // T3 Code's order, with the bots after the agents they run on: Providers, Tools, Threads, Devices, then the scheduled work.
      ["Providers", "Bots", "Tools", "MCP servers", "Archive", "Threads", "Devices", "Scheduled tasks", "Wake"],
      ["Projects", "Scripts", "Source control", "Worktree"],
      // T3 Code's order: Environments, Sharing & access, then the secrets, which is Environment here.
      ["Environments", "Sharing & access", "Environment"],
      // Maintenance, which is Diagnostics here, then Labs and About.
      ["Diagnostics", "Labs", "About"],
    ]);
  });

  test("every page the settings had before is still listed under the name its button had", () => {
    const listed = new Set(
      settingsNavGroups(builtInSections({ project: true, phones: true })).flatMap((group) => titles(group.sections)),
    );
    for (const title of [
      "General",
      "Worktree",
      "Scripts",
      "Notifications",
      "Wake",
      "Environment",
      "Appearance",
      "Voice",
      "Providers",
      "Environments",
      "Source control",
      "Tools",
      "MCP servers",
      "Scheduled tasks",
      "Labs",
      "Diagnostics",
      "About",
    ])
      expect(listed.has(title), title).toBe(true);
    // Project scripts is on Projects, T3 Code's name for the page, and still answers to its own.
    expect(builtInSections({ project: true, phones: true }).find((section) => section.id === "projects")).toMatchObject(
      {
        title: "Projects",
        aliases: expect.arrayContaining(["Project scripts", "project-scripts"]),
      },
    );
  });

  test("Projects is listed without a project too, and a detail page has no entry of its own", () => {
    const device = settingsNavGroups(builtInSections({ project: false })).flatMap((group) => titles(group.sections));
    expect(device).toContain("Projects");
    expect(device).not.toContain("Open source licenses");
    expect(builtInSections({ project: false }).some((section) => section.id === "open-source-licenses")).toBe(true);
  });

  test("a section that edits the project alone is listed only while the chat has a project", () => {
    const sections: SettingsSectionMeta[] = [
      { id: "general", title: "General", group: "preferences", icon: "settings-2" },
      { id: "hooks", title: "Project hooks", group: "code", icon: "blocks", scope: "project" },
    ];
    expect(titles(availableSections(sections, { project: true }))).toEqual(["General", "Project hooks"]);
    expect(titles(availableSections(sections, { project: false }))).toEqual(["General"]);
  });

  test("Devices is listed only while the phone options are on", () => {
    const ids = (phones?: boolean) => builtInSections({ project: true, phones }).map((section) => section.id);
    expect(ids(true)).toContain("devices");
    expect(ids(false)).toEqual(ids(true).filter((id) => id !== "devices"));
    expect(ids()).toEqual(ids(false));
  });

  test("the pages saved on this device alone carry no project scope", () => {
    const scope = Object.fromEntries(
      builtInSections({ project: true, phones: true }).map((section) => [section.id, section.scope]),
    );
    for (const id of [
      "appearance",
      "voice",
      "providers",
      "bots",
      "archive",
      "threads",
      "devices",
      "projects",
      "connections",
      "access",
      "labs",
      "about",
      "open-source-licenses",
    ])
      expect(scope[id], id).toBe("device");
    for (const id of [
      "general",
      "notifications",
      "scripts",
      "worktrees",
      "wake",
      "environment",
      "mcp-servers",
      "tools",
    ])
      expect(scope[id] ?? "scoped", id).toBe("scoped");
  });

  test("nothing in the navigation depends on T3 Connect", () => {
    const ids = builtInSections({ project: true, phones: true }).map((section) => section.id);
    for (const connect of ["t3-connect", "account", "guest-links"]) expect(ids).not.toContain(connect);
  });

  test("Sharing & access is where T3 Code lists it: this computer's own pairing links and paired devices", () => {
    // The page needs no account and no tunnel: who may reach this computer is this device's to say.
    for (const project of [true, false]) {
      const access = builtInSections({ project }).find((section) => section.id === "access");
      expect(access).toMatchObject({
        title: "Sharing & access",
        group: "connections",
        icon: "shield-check",
        scope: "device",
      });
      // The names the page goes by in the app: client access, and T3 Code's anchor for the paired devices.
      expect(access?.aliases).toEqual(expect.arrayContaining(["client-access", "Client access", "clients"]));
    }
  });

  test("a generated page takes the section that draws it, and one the schema adds later gets a section of its own", () => {
    const sections = builtInSections({ project: true, phones: true });
    expect(sectionForGenerated(sections, "Worktree")?.id).toBe("worktrees");
    expect(sectionForGenerated(sections, "General")?.id).toBe("general");
    expect(sectionForGenerated(sections, "Appearance")?.id).toBe("appearance");
    const grown = withGeneratedSections(sections, view(["General", "Worktree", "Sidebar card", "Environment"]));
    const added = grown.find((section) => section.id === "sidebar-card");
    expect(added).toMatchObject({ title: "Sidebar card", group: "preferences", generated: "Sidebar card" });
    expect(grown.length).toBe(sections.length + 1);
    // Reading the view twice adds nothing twice.
    expect(withGeneratedSections(grown, view(["Sidebar card"])).length).toBe(grown.length);
  });

  test("a section handed to the page joins its group, and one with a built-in id takes that page over in place", () => {
    const base = builtInSections({ project: true, phones: true });
    const merged = mergeSections(base, [
      { id: "integrations", title: "Integrations", group: "agents", icon: "blocks", scope: "device" },
      { id: "diagnostics", title: "Diagnostics", group: "more", icon: "wrench", scope: "device" },
      { id: "web-client", title: "Web client", group: "connections", icon: "app-window", after: "connections" },
    ]);
    const groups = settingsNavGroups(merged);
    expect(titles(groups[1]!.sections)).toEqual([
      "Providers",
      "Bots",
      "Tools",
      "MCP servers",
      "Archive",
      "Threads",
      "Devices",
      "Scheduled tasks",
      "Wake",
      "Integrations",
    ]);
    expect(titles(groups[3]!.sections)).toEqual(["Environments", "Web client", "Sharing & access", "Environment"]);
    expect(titles(groups[4]!.sections)).toEqual(["Diagnostics", "Labs", "About"]);
    expect(merged.find((section) => section.id === "diagnostics")?.scope).toBe("device");
    expect(merged.filter((section) => section.id === "diagnostics")).toHaveLength(1);
  });

  test("Diagnostics holds its place in the navigation for the app's own section, which brings its rows", () => {
    const section = builtInSections({ project: false }).find((known) => known.id === "diagnostics");
    expect(section).toMatchObject({
      title: "Diagnostics",
      group: "more",
      scope: "device",
      aliases: ["maintenance"],
    });
    expect(section?.search).toBeUndefined();
  });

  test("Chat is T3 Code's section after Appearance, kept on this device, with its composer, follow-up and reading preferences in search", () => {
    for (const project of [true, false]) {
      const section = builtInSections({ project }).find((known) => known.id === "chat");
      expect(section).toMatchObject({
        title: "Chat",
        group: "preferences",
        icon: "message-square-text",
        scope: "device",
      });
      // No page generated from `Settings` is drawn here: what the section holds is this device's.
      expect(section?.generated).toBeUndefined();
      expect(section?.search).toEqual([
        {
          id: "agent-defaults-chat",
          title: "Reasoning effort",
          searchTerms: ["thinking model high low medium minimal max"],
        },
        {
          id: "agent-subagents",
          title: "Agent CLI subagents",
          searchTerms: [
            "subagents concurrency implementation_effort max_running max_sessions model children StartSession",
          ],
        },
        {
          id: "agent-compaction",
          title: "Context management",
          searchTerms: [
            "auto_compact precompute_compaction reserve_tokens condense.enabled automatic compaction background summaries reserved tokens old tool results",
          ],
        },
        {
          id: "agent-style",
          title: "Response style",
          searchTerms: ["ponytail caveman ultracave megacave output_style Claude Code concise"],
        },
        {
          id: "show-skills-in-slash-menu",
          title: "Show skills in the slash menu",
          searchTerms: ["slash commands skills"],
        },
        {
          id: "composer-rich-text",
          title: "Rich text composer",
          searchTerms: ["live markdown formatting editor"],
        },
        {
          id: "resize-image-attachments",
          title: "Resize image attachments",
          searchTerms: ["photos pictures scale 2000 pixels"],
        },
        {
          id: "send-shortcut",
          title: "Send shortcut",
          searchTerms: ["enter multiline prompt new line composer"],
        },
        {
          id: "follow-up-behavior",
          title: "Follow-up behavior",
          searchTerms: ["steer queue alternate message running turn"],
        },
        {
          id: "side-thread-open-target",
          title: "Open subagents and side chats in",
          searchTerms: [
            "subagent side chat linked thread click right panel side panel main view command ctrl middle click",
          ],
        },
        {
          id: "open-threads-at-last-user-message",
          title: "Open threads at your last message",
          searchTerms: ["scroll position anchor jump bottom end last message reply start reading"],
        },
      ]);
    }
  });

  test("a key with a row of its own elsewhere leaves its generated row out: the window's two and Background activity's three", () => {
    expect(REPLACED_FIELDS).toEqual([
      "language",
      "thread_details",
      "keep_awake",
      "resume_on_start",
      "run_in_background",
    ]);
    for (const key of REPLACED_FIELDS) expect(isReplacedField(field([key], false)), key).toBe(true);
    expect(isReplacedField(field(["hibernate_minutes"], 120))).toBe(false);
    // The key itself only: one of the same name inside a group is another key.
    expect(isReplacedField(field(["wake", "keep_awake"], false))).toBe(false);
  });

  test("a field's anchor is its key path, safe as an element id", () => {
    expect(fieldAnchor(["hibernate_minutes"])).toBe("setting-hibernate_minutes");
    expect(fieldAnchor(["worktree", "branchPrefix"])).toBe("setting-worktree-branchPrefix");
    expect(fieldAnchor(["agents", "Claude Code", "env"])).toBe("setting-agents-Claude_Code-env");
  });

  test("lists and maps a menu elsewhere edits fold under Advanced; plain values and the environment do not", () => {
    expect(isAdvancedField(field(["hidden_projects"], []))).toBe(true);
    expect(isAdvancedField(field(["views"], [{ name: "Mine" }]))).toBe(true);
    expect(isAdvancedField(field(["hibernate_minutes"], 120))).toBe(false);
    expect(isAdvancedField(field(["worktree", "branchPrefix"], "ade/"))).toBe(false);
    expect(isAdvancedField(field(["env"], { TOKEN: "[secret]" }))).toBe(false);
  });
});

import { describe, expect, test } from "vitest";
import { backgroundSection } from "./background-settings";
import { diagnosticsSections } from "./diagnostics-settings";
import { resolveSettingsLocation, settingsPath } from "./settings-routes";
import {
  availableSections,
  builtInSearchItems,
  builtInSections,
  mergeSections,
  sectionSearchItems,
  type SettingsSectionMeta,
} from "./settings-sections";

const sections = builtInSections({ project: true, phones: true });
const items = builtInSearchItems();
const at = (target?: string, known: readonly SettingsSectionMeta[] = sections) =>
  resolveSettingsLocation(target, known, items);

describe("where a settings link lands", () => {
  test("Settings opens on General", () => {
    for (const target of [undefined, "", "/settings", "/settings/", "settings", "#/settings"])
      expect(at(target), String(target)).toEqual({ section: "general", hash: "" });
    expect(at("/settings#language")).toEqual({ section: "general", hash: "language" });
  });

  test("a section opens by its path, with or without the hash router's prefix, in any case", () => {
    expect(at("/settings/labs")).toEqual({ section: "labs", hash: "" });
    expect(at("#/settings/about/")).toEqual({ section: "about", hash: "" });
    expect(at("/Settings/Scheduled-Tasks")).toEqual({ section: "scheduled-tasks", hash: "" });
    expect(at("/settings/tools?project=%2Frepo#mcp")).toEqual({ section: "tools", hash: "mcp" });
  });

  test("the titles the app already opens Settings with still land on their pages", () => {
    const titles: Record<string, string> = {
      Appearance: "appearance",
      Tools: "tools",
      Providers: "providers",
      Environments: "connections",
      Environment: "environment",
      "Scheduled tasks": "scheduled-tasks",
      Voice: "voice",
      "MCP servers": "mcp-servers",
      "Project scripts": "projects",
      Projects: "projects",
      Devices: "devices",
      Worktree: "worktrees",
      "Source control": "source-control",
      Diagnostics: "diagnostics",
      General: "general",
    };
    for (const [title, section] of Object.entries(titles)) expect(at(title), title).toEqual({ section, hash: "" });
  });

  test("the paths T3 Code renamed redirect, and keep the hash", () => {
    expect(at("/settings/beta")).toEqual({ section: "labs", hash: "" });
    expect(at("/settings/beta#broadcast-mode")).toEqual({ section: "labs", hash: "broadcast-mode" });
    // Storage became Maintenance, which is Diagnostics here.
    expect(at("/settings/storage")).toEqual({ section: "diagnostics", hash: "" });
    expect(at("/settings/maintenance")).toEqual({ section: "diagnostics", hash: "" });
    expect(at("/settings/worktree")).toEqual({ section: "worktrees", hash: "" });
  });

  test("Integrations became Browser: it lands there once that page exists, and on General until then", () => {
    expect(at("/settings/integrations")).toEqual({ section: "general", hash: "" });
    const withBrowser = [...sections, { id: "browser", title: "Browser", group: "agents", icon: "globe" } as const];
    expect(at("/settings/integrations", withBrowser)).toEqual({ section: "browser", hash: "" });
    // A page registered under the old name is not redirected away from itself.
    const withIntegrations = [
      ...sections,
      { id: "integrations", title: "Integrations", group: "connections", icon: "plug" } as const,
    ];
    expect(at("/settings/integrations", withIntegrations)).toEqual({ section: "integrations", hash: "" });
  });

  test("open source licenses is a page of its own under About", () => {
    expect(at("/settings/open-source-licenses")).toEqual({ section: "open-source-licenses", hash: "" });
    expect(sections.find((section) => section.id === "open-source-licenses")?.parent).toBe("about");
  });

  test("an unknown settings path goes to General and drops a hash that names nothing", () => {
    expect(at("/settings/nowhere")).toEqual({ section: "general", hash: "" });
    expect(at("/settings/nowhere#nothing")).toEqual({ section: "general", hash: "" });
    expect(at("../../etc/passwd")).toEqual({ section: "general", hash: "" });
    expect(at("/settings/__proto__")).toEqual({ section: "general", hash: "" });
  });

  test("an old link's anchor finds the page its row moved to", () => {
    // Bots left Labs for a page of their own.
    expect(at("/settings/labs#bots")).toEqual({ section: "bots", hash: "bots" });
    // Broadcast mode sat on General before Labs took it.
    expect(at("/settings/general#broadcast-mode")).toEqual({ section: "labs", hash: "broadcast-mode" });
    expect(at("/settings/nowhere#time-format")).toEqual({ section: "general", hash: "time-format" });
    // A row that still lives on the page asked for stays there.
    expect(at("/settings/general#language")).toEqual({ section: "general", hash: "language" });
  });

  test("a link to a row another file draws lands on the element that holds the row", () => {
    expect(at("/settings/general#unpin-confirmation")).toEqual({ section: "general", hash: "confirmations" });
    expect(at("/settings/labs#thread-groups")).toEqual({ section: "labs", hash: "sidebar-labs" });
    // The terminal's confirmation is a row of its own, under T3 Code's id.
    expect(at("/settings/general#terminal-close-confirmation")).toEqual({
      section: "general",
      hash: "terminal-close-confirmation",
    });
    expect(at("/settings/nowhere#terminal-close-confirmation")).toEqual({
      section: "general",
      hash: "terminal-close-confirmation",
    });
    // T3 Code's anchor for the color scheme: here the appearance page draws it.
    expect(at("/settings/general#color-scheme")).toEqual({ section: "appearance", hash: "settings-page-appearance" });
    expect(at("/settings/nowhere#snooze-options")).toEqual({ section: "threads", hash: "settings-page-threads" });
  });

  test("T3 Code's links to the access page, and the names the app has for it, land on Sharing & access", () => {
    expect(at("/settings/access")).toEqual({ section: "access", hash: "" });
    for (const name of ["Sharing & access", "Client access", "/settings/client-access", "#/settings/clients"])
      expect(at(name), name).toEqual({ section: "access", hash: "" });
    // The paired devices sat on Environments before T3 Code split the page; the client access page draws them.
    expect(at("/settings/connections#authorized-clients")).toEqual({ section: "access", hash: "settings-page-access" });
    expect(at("/settings/access#network-access")).toEqual({ section: "access", hash: "settings-page-access" });
  });

  test("the app's diagnostics pages: the old names land on Diagnostics, a row of the detail page on that page", () => {
    const app = mergeSections<SettingsSectionMeta>(
      sections,
      diagnosticsSections({ command: [], openSession: () => undefined }),
    );
    const rows = sectionSearchItems(app);
    const to = (target: string) => resolveSettingsLocation(target, app, rows);
    for (const target of ["/settings/maintenance", "/settings/storage", "Diagnostics", "maintenance"])
      expect(to(target), target).toEqual({ section: "diagnostics", hash: "" });
    // What the section's own button asks for, and the page's path.
    for (const target of ["diagnostics-details", "/settings/diagnostics-details", "Processes and traces"])
      expect(to(target), target).toEqual({ section: "diagnostics-details", hash: "" });
    expect(to("/settings/maintenance#triage")).toEqual({ section: "diagnostics", hash: "triage" });
    expect(to("/settings/general#agent-feedback")).toEqual({ section: "diagnostics", hash: "agent-feedback" });
    // The export is a section of the detail page: a link to Diagnostics with its anchor finds it there.
    expect(to("/settings/diagnostics#telemetry-export")).toEqual({
      section: "diagnostics-details",
      hash: "telemetry-export",
    });
  });

  test("the CLI command's row is an element of its own on About", () => {
    expect(at("/settings/about#cli-command")).toEqual({ section: "about", hash: "cli-command" });
    expect(at("/settings/general#cli-command")).toEqual({ section: "about", hash: "cli-command" });
  });

  test("linked environments are a section of Environments under T3 Code's anchor, from any page", () => {
    expect(at("/settings/connections#linked-environments")).toEqual({
      section: "connections",
      hash: "linked-environments",
    });
    expect(at("Environments")).toEqual({ section: "connections", hash: "" });
    // A link that names another page still finds the section.
    expect(at("/settings/general#linked-environments")).toEqual({
      section: "connections",
      hash: "linked-environments",
    });
    expect(at("/settings/access#linked-environments")).toEqual({
      section: "connections",
      hash: "linked-environments",
    });
  });

  test("how a thread reads: T3 Code's anchors land on Appearance, Chat and Threads, from any page", () => {
    const rows: Record<string, string> = {
      "math-rendering": "appearance",
      "word-wrap": "appearance",
      "open-threads-at-last-user-message": "chat",
      "response-streaming": "threads",
    };
    for (const [row, section] of Object.entries(rows)) {
      expect(at(`/settings/${section}#${row}`), row).toEqual({ section, hash: row });
      // A link that names another page still finds the row's own.
      expect(at(`/settings/general#${row}`), row).toEqual({ section, hash: row });
      expect(at(`#/settings/nowhere#${row}`), row).toEqual({ section, hash: row });
    }
  });

  test("Chat opens by T3 Code's path, and a link to its row from another page lands on Chat", () => {
    expect(at("/settings/chat")).toEqual({ section: "chat", hash: "" });
    expect(at("Chat")).toEqual({ section: "chat", hash: "" });
    expect(at("/settings/chat#side-thread-open-target")).toEqual({
      section: "chat",
      hash: "side-thread-open-target",
    });
    expect(at("/settings/general#side-thread-open-target")).toEqual({
      section: "chat",
      hash: "side-thread-open-target",
    });
    expect(at("/settings/chat", builtInSections({ project: false }))).toEqual({ section: "chat", hash: "" });
  });

  test("Background activity opens by its path and its name, and a link to one of its rows lands on it", () => {
    const page = mergeSections(sections, [backgroundSection]);
    const rows = sectionSearchItems(page);
    const to = (target: string) => resolveSettingsLocation(target, page, rows);
    expect(to("/settings/background")).toEqual({ section: "background", hash: "" });
    expect(to("Background activity")).toEqual({ section: "background", hash: "" });
    expect(to("/settings/general#keep-awake-while-agents-work")).toEqual({
      section: "background",
      hash: "keep-awake-while-agents-work",
    });
    // A row that shows under Custom alone lands on the profile's.
    expect(to("/settings/background#git-fetch-interval")).toEqual({
      section: "background",
      hash: "background-activity",
    });
  });

  test("a page that needs a project is General without one", () => {
    const hooks: SettingsSectionMeta = {
      id: "hooks",
      title: "Project hooks",
      group: "code",
      icon: "blocks",
      scope: "project",
    };
    const all = [...builtInSections({ project: true }), hooks];
    expect(at("/settings/hooks", all)).toEqual({ section: "hooks", hash: "" });
    const device = availableSections(all, { project: false });
    expect(at("Project hooks", device)).toEqual({ section: "general", hash: "" });
    expect(at("/settings/hooks", device)).toEqual({ section: "general", hash: "" });
    // Projects needs none: the way back to the import is there for every chat.
    expect(at("Project scripts", builtInSections({ project: false }))).toEqual({ section: "projects", hash: "" });
  });

  test("a location reads back as the path T3 Code uses", () => {
    expect(settingsPath({ section: "labs", hash: "" })).toBe("/settings/labs");
    expect(settingsPath({ section: "general", hash: "time-format" })).toBe("/settings/general#time-format");
    expect(at(settingsPath({ section: "scheduled-tasks", hash: "" }))).toEqual({
      section: "scheduled-tasks",
      hash: "",
    });
  });
});

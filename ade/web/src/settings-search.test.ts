import { describe, expect, test } from "vitest";
import { backgroundSection } from "./background-settings";
import type { SettingsView } from "./ipc";
import { normalizeSearchText, searchSettings, type SettingsSearchItem } from "./settings-search";
import {
  builtInSearchItems,
  builtInSections,
  fieldAnchor,
  generatedSearchItems,
  mergeSections,
  sectionLabel,
  sectionSearchItems,
} from "./settings-sections";

const sections = builtInSections({ project: true, phones: true });
const label = (id: string) => sectionLabel(sections, id);
const english = { label, translate: (source: string) => source };
const polish: Record<string, string> = {
  Language: "Język",
  "Time format": "Format czasu",
  "Broadcast mode": "Tryb transmisji",
  Labs: "Laboratorium",
  General: "Ogólne",
};
const inPolish = { label, translate: (source: string) => polish[source] ?? source };
const ids = (found: readonly SettingsSearchItem[]) => found.map((item) => item.id);
const items = builtInSearchItems();

const field = (path: string[], fieldLabel: string, value: unknown = "") => ({
  path,
  label: fieldLabel,
  kind: "text" as const,
  choices: [],
  value,
  own: "",
  set_here: false,
  marker: "",
  locked: false,
});
const view = {
  pages: [
    {
      title: "General",
      note: null,
      fields: [
        field(["hibernate_minutes"], "Hibernate minutes", 120),
        field(["hidden_projects"], "Hidden projects", []),
        // Background activity draws these two: they have no generated row to land on.
        field(["keep_awake"], "Keep awake", false),
        field(["resume_on_start"], "Resume on start", false),
      ],
    },
    { title: "Worktree", note: null, fields: [field(["worktree", "branchPrefix"], "Branch prefix")] },
    { title: "Sidebar card", note: null, fields: [field(["sidebar_card", "style"], "Style")] },
  ],
  mcp_servers: [],
  diagnostics: { version: "", policy: "", log: "", tail: "" },
  notice: "",
} as unknown as SettingsView;

describe("settings search", () => {
  test("an empty query finds nothing", () => {
    expect(searchSettings("", items, english)).toEqual([]);
    expect(searchSettings("   ", items, english)).toEqual([]);
  });

  test("a title match ranks exact, then prefix, then inside, ahead of a match in the search terms", () => {
    expect(ids(searchSettings("language", items, english))[0]).toBe("language");
    expect(ids(searchSettings("lang", items, english))[0]).toBe("language");
    expect(ids(searchSettings("format", items, english))[0]).toBe("time-format");
    const clock = ids(searchSettings("clock", items, english));
    expect(clock).toContain("time-format");
  });

  test("every word of the query must match somewhere, in any order", () => {
    expect(ids(searchSettings("time format", items, english))[0]).toBe("time-format");
    expect(ids(searchSettings("format time", items, english))).toContain("time-format");
    expect(ids(searchSettings("time nonsense", items, english))).toEqual([]);
  });

  test("a section's name finds the settings on it", () => {
    const labs = searchSettings("labs", items, english);
    expect(labs.length).toBeGreaterThan(0);
    // ElevenLabs, a voice that reads aloud, has the word in its name.
    expect(labs.filter((item) => item.section !== "labs").map((item) => item.id)).toEqual(["read-aloud"]);
    expect(ids(labs)).toContain("broadcast-mode");
  });

  test("thread pop-outs are listed in Labs under their title and alternate names", () => {
    for (const query of ["Thread pop-out windows", "popout", "pop out", "detach thread", "floating window"]) {
      expect(searchSettings(query, items, english)[0], query).toMatchObject({
        section: "labs",
        id: "thread-popout-windows",
      });
    }
  });

  test("the active language finds a setting, and so does English while it is active", () => {
    expect(ids(searchSettings("język", items, inPolish))[0]).toBe("language");
    expect(ids(searchSettings("jezyk", items, inPolish))[0]).toBe("language");
    expect(ids(searchSettings("language", items, inPolish))[0]).toBe("language");
    expect(ids(searchSettings("laboratorium", items, inPolish))).toContain("broadcast-mode");
    // Polish words do not match while English is active.
    expect(ids(searchSettings("język", items, english))).toEqual([]);
  });

  test("search terms reach a setting its title does not name", () => {
    expect(ids(searchSettings("privacy", items, english))).toContain("broadcast-mode");
    expect(ids(searchSettings("sidebar links", items, english))).toContain("navigation-entries");
    expect(ids(searchSettings("licenses", items, english))).toContain("open-source-licenses");
  });

  test("the words T3 Code searches a shared row by find it here too", () => {
    expect(ids(searchSettings("tonight", items, english))).toEqual(["snooze-options"]);
    expect(ids(searchSettings("deutsch", items, english))).toEqual(["language"]);
    expect(ids(searchSettings("polski", items, english))).toEqual(["language"]);
    expect(ids(searchSettings("squash", items, english))).toEqual(["pull-request-merge-method"]);
    expect(ids(searchSettings("xcode", items, english))).toEqual(["device-platform-support"]);
    expect(ids(searchSettings("inbox shelf", items, english))).toEqual(["working-shelf"]);
  });

  test("rows another file draws share the element they sit in, each under an id of its own", () => {
    const held = (targetId: string) => items.filter((item) => item.targetId === targetId).map((item) => item.id);
    expect(held("confirmations")).toEqual(["unpin-confirmation", "archive-confirmation", "delete-confirmation"]);
    expect(held("sidebar-labs")).toEqual([
      "boring-sidebar",
      "boring-sidebar-multiline",
      "thread-groups",
      "thread-group-tint",
    ]);
    expect(held("workflows")).toEqual(["workflows-beta", "workflow-skipped-runs"]);
    expect(held("settings-page-devices")).toEqual([
      "device-hub",
      "agent-device-access",
      "device-sources",
      "device-platform-support",
    ]);
    expect(held("settings-page-access")).toEqual(["network-access", "authorized-clients"]);
    expect(held("settings-page-about")).toEqual(["app-version", "update-track", "agent-cli-update"]);
  });

  test("the terminal's confirmation is found by T3 Code's words for it, a row of its own with the others", () => {
    const row = items.find((item) => item.id === "terminal-close-confirmation");
    expect(row).toMatchObject({ title: "Terminal close confirmation", section: "general" });
    expect(row?.targetId).toBeUndefined();
    expect(ids(searchSettings("terminal close", items, english))[0]).toBe("terminal-close-confirmation");
    expect(ids(searchSettings("shell console", items, english))).toEqual(["terminal-close-confirmation"]);
    const confirmations = ids(searchSettings("confirmations", items, english));
    expect(confirmations.filter((id) => id.endsWith("-confirmation"))).toEqual([
      "unpin-confirmation",
      "archive-confirmation",
      "delete-confirmation",
      "quit-confirmation",
      "terminal-close-confirmation",
    ]);
  });

  test("the CLI command and the client access page are found by T3 Code's words for them", () => {
    // The row is an element of its own, drawn by the desktop integration under T3 Code's id.
    expect(items.find((item) => item.id === "cli-command")).toMatchObject({ title: "CLI command", section: "about" });
    expect(items.find((item) => item.id === "cli-command")?.targetId).toBeUndefined();
    expect(ids(searchSettings("shell path", items, english))).toEqual(["cli-command"]);
    expect(ids(searchSettings("cli command", items, english))[0]).toBe("cli-command");
    // The update of the CLI that agent serve runs is another row of About.
    expect(ids(searchSettings("agent cli", items, english))[0]).toBe("agent-cli-update");

    expect(ids(searchSettings("qr code", items, english))).toEqual(["authorized-clients"]);
    expect(ids(searchSettings("codex html", items, english))).toEqual(["tool-permissions"]);
    expect(ids(searchSettings("revoke", items, english))).toEqual(["authorized-clients"]);
    expect(ids(searchSettings("interfaces", items, english))).toEqual(["network-access"]);
    expect(ids(searchSettings("client access", items, english))[0]).toBe("network-access");
    for (const id of ["network-access", "authorized-clients"])
      expect(items.find((item) => item.id === id)?.section, id).toBe("access");
  });

  test("linked environments are found on Environments by T3 Code's words, a section of its own beside the remote ones", () => {
    // The section the linked hosts' own file draws, under T3 Code's id for it.
    expect(items.find((item) => item.id === "linked-environments")).toMatchObject({
      title: "Linked environments",
      section: "connections",
      targetId: "linked-environments",
    });
    expect(ids(searchSettings("vps", items, english))).toEqual(["linked-environments"]);
    expect(ids(searchSettings("peer handoff", items, english))).toEqual(["linked-environments"]);
    expect(ids(searchSettings("linked environments", items, english))[0]).toBe("linked-environments");
    expect(ids(searchSettings("pairing code", items, english))).toContain("linked-environments");
    // The remote environments keep the page's own element, and the paired devices their page.
    expect(items.find((item) => item.id === "remote-environments")?.targetId).toBe("settings-page-connections");
    expect(ids(searchSettings("qr code", items, english))).toEqual(["authorized-clients"]);
  });

  test("how a thread reads is found where T3 Code has each row: Appearance, Chat and Threads, each a row of its own", () => {
    const row = (id: string) => items.find((item) => item.id === id);
    expect(row("math-rendering")).toMatchObject({ title: "Render math", section: "appearance" });
    expect(row("word-wrap")).toMatchObject({ title: "Word wrap", section: "appearance" });
    expect(row("open-threads-at-last-user-message")).toMatchObject({
      title: "Open threads at your last message",
      section: "chat",
    });
    expect(row("response-streaming")).toMatchObject({ title: "Response streaming", section: "threads" });
    // Each is an element the settings page draws: none lands on the element of another file's page.
    for (const id of ["math-rendering", "word-wrap", "open-threads-at-last-user-message", "response-streaming"])
      expect(row(id)?.targetId, id).toBeUndefined();
    // T3 Code's words for them.
    expect(ids(searchSettings("latex", items, english))).toEqual(["math-rendering"]);
    expect(ids(searchSettings("equations", items, english))).toEqual(["math-rendering"]);
    expect(ids(searchSettings("long lines", items, english))).toEqual(["word-wrap"]);
    expect(ids(searchSettings("word wrap", items, english))[0]).toBe("word-wrap");
    expect(ids(searchSettings("scroll position", items, english))).toEqual(["open-threads-at-last-user-message"]);
    expect(ids(searchSettings("last message", items, english))[0]).toBe("open-threads-at-last-user-message");
    expect(ids(searchSettings("buffered", items, english))).toEqual(["response-streaming"]);
    expect(ids(searchSettings("response streaming", items, english))[0]).toBe("response-streaming");
    // And ADE's own word for the mode T3 Code does not have.
    expect(ids(searchSettings("live", items, english))).toContain("response-streaming");
  });

  test("text is matched as typed: case, accents and spacing fold away", () => {
    expect(normalizeSearchText("  Język   INTERFEJSU ")).toBe("jezyk interfejsu");
    expect(normalizeSearchText("Português (Brasil)")).toBe("portugues (brasil)");
  });

  test("every key of the settings schema is searchable and lands on its generated page", () => {
    const generated = generatedSearchItems(view, sections);
    expect(generated.map((item) => [item.id, item.section])).toEqual([
      [fieldAnchor(["hibernate_minutes"]), "general"],
      [fieldAnchor(["hidden_projects"]), "general"],
      [fieldAnchor(["worktree", "branchPrefix"]), "worktrees"],
      [fieldAnchor(["sidebar_card", "style"]), "sidebar-card"],
    ]);
    const all = [...items, ...generated];
    expect(ids(searchSettings("hibernate", all, english))).toEqual([fieldAnchor(["hibernate_minutes"])]);
    expect(ids(searchSettings("branch prefix", all, english))[0]).toBe(fieldAnchor(["worktree", "branchPrefix"]));
    // A key is found by its name in settings.json too.
    expect(ids(searchSettings("hibernate_minutes", all, english))).toEqual([fieldAnchor(["hibernate_minutes"])]);
  });

  test("the keys Background activity draws are found on its rows, not as generated keys of General", () => {
    const page = mergeSections(sections, [backgroundSection]);
    const all = [...sectionSearchItems(page), ...generatedSearchItems(view, page)];
    const context = { label: (id: string) => sectionLabel(page, id), translate: (source: string) => source };
    expect(ids(searchSettings("keep awake", all, context))).toEqual(["keep-awake-while-agents-work"]);
    expect(ids(searchSettings("resume", all, context))).toEqual([
      "auto-resume-limited-threads",
      "continue-threads-after-server-update",
    ]);
    expect(all.find((item) => item.id === "keep-awake-while-agents-work")?.section).toBe("background");
    for (const id of [fieldAnchor(["keep_awake"]), fieldAnchor(["resume_on_start"])])
      expect(
        all.some((item) => item.id === id),
        id,
      ).toBe(false);
  });

  test("a secondary result sorts after the others whatever its rank", () => {
    const list: SettingsSearchItem[] = [
      { id: "shortcut", title: "Language", section: "general", secondary: true },
      { id: "row", title: "Interface language", section: "general" },
    ];
    expect(ids(searchSettings("language", list, english))).toEqual(["row", "shortcut"]);
  });

  test("where subagents and side chats open is found on Chat by T3 Code's words", () => {
    for (const query of ["side chat", "subagents", "middle click", "side panel main view", "chat"])
      expect(ids(searchSettings(query, items, english)), query).toContain("side-thread-open-target");
    expect(ids(searchSettings("open subagents and side chats in", items, english))).toEqual([
      "side-thread-open-target",
    ]);
    const row = items.find((item) => item.id === "side-thread-open-target");
    expect(row).toMatchObject({ section: "chat" });
    // The row is an element of its own on the page: a result lands on it.
    expect(row?.targetId).toBeUndefined();
  });

  test("nothing that only T3 Connect offers is listed", () => {
    const known = new Set(items.map((item) => item.id));
    for (const id of [
      "t3-connect",
      "connect-device-approval",
      "hold-webhooks-while-offline",
      "publish-agent-activity",
      "guest-links",
    ])
      expect(known.has(id), id).toBe(false);
    expect(searchSettings("t3 connect", items, english)).toEqual([]);
  });

  test("every listed setting names a section that exists, and ids do not repeat", () => {
    const known = new Set(sections.map((section) => section.id));
    for (const item of items) expect(known.has(item.section), `${item.id} → ${item.section}`).toBe(true);
    expect(new Set(items.map((item) => item.id)).size).toBe(items.length);
  });
});

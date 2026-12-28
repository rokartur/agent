import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { ComponentProps } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";
import { CLI_STATE_KEY, type CliCommandState } from "./desktop-ipc";
import {
  ABOUT_KEY,
  FEEDBACK_SETTINGS_KEY,
  LOGS_KEY,
  type DiagnosticsAbout,
  type FeedbackSettings,
  type LogView,
} from "./diagnostics-ipc";
import type { SettingField, SettingsView } from "./ipc";
import * as keysContext from "./keys-context";
import { setPhones } from "./phones";
import { SettingsPage } from "./settings-page";
import { devicePreferences } from "./settings-store";

const field = (over: Partial<SettingField> & Pick<SettingField, "path" | "label" | "kind">): SettingField =>
  ({ choices: [], value: "", own: "", set_here: false, marker: "Not set", locked: false, ...over }) as SettingField;

const general = (project: boolean): SettingField[] => [
  field({
    path: ["resume_on_start"],
    label: "Resume on start",
    kind: "switch",
    value: false,
    marker: "false, from default",
  }),
  field({
    path: ["keep_awake"],
    label: "Keep awake",
    kind: "switch",
    value: false,
    marker: "false, from default",
  }),
  field({
    path: ["enter_sends"],
    label: "Enter sends",
    kind: "switch",
    value: true,
    marker: "true, from default",
  }),
  field({
    path: ["tool_calls"],
    label: "Tool calls",
    kind: "choice",
    choices: ["all", "failed", "none", "zen"],
    value: "all",
    marker: "all, from default",
  }),
  field(
    project
      ? {
          path: ["hibernate_minutes"],
          label: "Hibernate minutes",
          kind: "whole",
          value: 120,
          marker: "120, from settings.json",
        }
      : {
          path: ["hibernate_minutes"],
          label: "Hibernate minutes",
          kind: "whole",
          value: 120,
          own: "120",
          set_here: true,
          marker: "Overrides default",
        },
  ),
  field({
    path: ["language"],
    label: "Language",
    kind: "choice",
    choices: ["english", "polish"],
    value: "english",
    marker: "english, from default",
  }),
  field({
    path: ["hidden_projects"],
    label: "Hidden projects",
    kind: "text",
    value: [],
    marker: "Empty, from default",
  }),
  field({
    path: ["handoff_tokens"],
    label: "Handoff tokens",
    kind: "whole",
    value: 8000,
    locked: true,
    marker: "Locked by /etc/agent/policy.json",
  }),
];

const view = (project: boolean): SettingsView =>
  ({
    pages: [
      { title: "General", note: null, fields: general(project) },
      {
        title: "Worktree",
        note: null,
        fields: [
          field({
            path: ["worktree", "branchPrefix"],
            label: "Branch prefix",
            kind: "text",
            value: "ade/",
            marker: "ade/, from default",
          }),
        ],
      },
      { title: "Scripts", note: null, fields: [] },
      { title: "Notifications", note: null, fields: [] },
      { title: "Wake", note: null, fields: [] },
      {
        title: "Environment",
        note: "Variables every agent gets.",
        fields: [
          field({
            path: ["env"],
            label: "Env",
            kind: "text",
            value: { TOKEN: "[secret]" },
            own: "TOKEN=[secret]",
            set_here: true,
            marker: "From settings.json",
          }),
        ],
      },
    ],
    mcp_servers: [{ name: "files", target: "npx server-files /tmp" }],
    diagnostics: {
      version: "0.1.149 on macos aarch64",
      policy: "No mode limit",
      log: "/home/.agents/app/ade.log",
      tail: "",
    },
    notice: project
      ? "Saved for repo only. These win over settings.json and the repo's agent.json."
      : "Saved in settings.json on this device. A project's own settings win over these.",
  }) as unknown as SettingsView;

type Props = Partial<ComponentProps<typeof SettingsPage>>;
const nothing = () => undefined;

/** The page as it first paints. `seed` puts what another file's row has already read into the cache. */
function render(props: Props = {}, seed?: (client: QueryClient) => void) {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false, staleTime: Infinity } } });
  client.setQueryData(["settings", "/home/me/repo"], view(true));
  client.setQueryData(["settings", null], view(false));
  seed?.(client);
  return renderToStaticMarkup(
    <QueryClientProvider client={client}>
      <SettingsPage project="/home/me/repo" agent={[]} close={nothing} openSession={nothing} {...props} />
    </QueryClientProvider>,
  );
}

/** What the app's diagnostics section has read by the time it paints. */
function diagnosticsRead(client: QueryClient) {
  client.setQueryData<DiagnosticsAbout>(ABOUT_KEY, {
    version: "9.9.9",
    os: "macos aarch64 (macOS 26.1)",
    state_dir: "/home/.agents/app",
    log_path: "/home/.agents/app/ade.log",
    trace_path: "/home/.agents/app/traces/ade.trace.ndjson",
    triage_command: "Agent triage",
    trace_summary_command: "Agent trace summary",
    feedback_list_command: "Agent feedback list",
  });
  client.setQueryData<LogView>(LOGS_KEY, {
    path: "/home/.agents/app/ade.log",
    folder: "/home/.agents/app",
    lines: [{ at: "2026-12-20 17:05:09", level: "info", text: "ade: started" }],
    size_bytes: 64,
    truncated: false,
    rotated: false,
    error: null,
  });
  client.setQueryData<FeedbackSettings>(FEEDBACK_SETTINGS_KEY, {
    mode: "on-request",
    effective_mode: "on-request",
    locked: false,
    telemetry: { enabled: true, reason: "default", variable: null },
    off_because: null,
    reports_path: "/home/.agents/app/feedback/reports.json",
  });
}

const count = (html: string, part: string | RegExp) => html.split(part).length - 1;
const attribute = (tag: string, name: string) => new RegExp(`\\s${name}="([^"]*)"`).exec(tag)?.[1];
const tags = (html: string, name: string) => html.match(new RegExp(`<${name}\\b[^>]*>`, "g")) ?? [];
/** The text of the element with `id` as it reads on the page: tags dropped, `&amp;` an ampersand again. */
function textOf(html: string, id: string) {
  const start = html.indexOf(`id="${id}"`);
  if (start < 0) return "";
  const open = html.lastIndexOf("<", start);
  const tag = /^<([a-z0-9]+)/.exec(html.slice(open))?.[1] ?? "span";
  const end = html.indexOf(`</${tag}>`, start);
  return html
    .slice(html.indexOf(">", start) + 1, end)
    .replace(/<[^>]+>/g, " ")
    .replace(/&amp;/g, "&")
    .replace(/\s+/g, " ")
    .trim();
}
/** The control a `<label for>` or an `aria-label` names. */
function control(html: string, label: string) {
  const labelled = new RegExp(`<label[^>]*for="([^"]+)"[^>]*>(?:<[^>]+>)*${label}(?:<[^>]+>)*</label>`).exec(html)?.[1];
  const byId =
    labelled && [...tags(html, "input"), ...tags(html, "button")].find((tag) => attribute(tag, "id") === labelled);
  return (
    byId || [...tags(html, "input"), ...tags(html, "button")].find((tag) => attribute(tag, "aria-label") === label)
  );
}
const described = (html: string, tag: string | undefined) =>
  (attribute(tag ?? "", "aria-describedby") ?? "")
    .split(" ")
    .filter(Boolean)
    .map((id) => textOf(html, id))
    .join(" ");
const navButtons = (html: string) =>
  tags(html, "button")
    .filter((tag) => attribute(tag, "data-settings-section"))
    .map((tag) => attribute(tag, "data-settings-section"));
const current = (html: string) =>
  tags(html, "button")
    .filter((tag) => attribute(tag, "aria-current") === "page")
    .map((tag) => attribute(tag, "data-settings-section"));

afterEach(() => devicePreferences.reset());

describe("the settings page", () => {
  // The whole list, Devices included; the test of Devices covers the default without it.
  beforeEach(() => setPhones(true));

  test("is one region with the section navigation, a search field, a breadcrumb and one way out", () => {
    const html = render();
    expect(count(html, '<section aria-label="Settings"')).toBe(1);
    expect(html).toContain('<nav aria-label="Settings pages"');
    const search = tags(html, "input").find((tag) => attribute(tag, "aria-label") === "Search settings");
    expect(attribute(search ?? "", "role")).toBe("combobox");
    expect(attribute(search ?? "", "placeholder")).toBe("Search");
    expect(html).toContain('aria-label="Settings breadcrumb"');
    expect(count(html, /<button[^>]*aria-label="Done"/)).toBe(1);
  });

  test("lists the sections in their groups, each a button named as before, and marks the open one", () => {
    const html = render();
    expect(navButtons(html)).toEqual([
      "/settings/general",
      "/settings/appearance",
      "/settings/chat",
      "/settings/notifications",
      "/settings/keybindings",
      "/settings/voice",
      "/settings/providers",
      "/settings/bots",
      "/settings/tools",
      "/settings/mcp-servers",
      "/settings/archive",
      "/settings/threads",
      "/settings/devices",
      "/settings/scheduled-tasks",
      "/settings/wake",
      "/settings/projects",
      "/settings/scripts",
      "/settings/source-control",
      "/settings/worktrees",
      "/settings/connections",
      "/settings/access",
      "/settings/environment",
      "/settings/diagnostics",
      "/settings/background",
      "/settings/labs",
      "/settings/about",
    ]);
    expect(current(html)).toEqual(["/settings/general"]);
    for (const heading of ["Preferences", "Agents", "Code", "Connections", "More"])
      expect(html).toMatch(new RegExp(`<h3 id="settings-nav-group-\\d"[^>]*>${heading}</h3>`));
    expect(count(html, /role="group" aria-labelledby="settings-nav-group-\d"/)).toBe(5);
    for (const title of [
      "General",
      "Worktree",
      "Scripts",
      "Notifications",
      "MCP servers",
      "Environment",
      "Diagnostics",
    ])
      expect(html, title).toMatch(
        new RegExp(`<button[^>]*data-settings-section[^>]*>(?:<[^>]+>)*${title}(?:<[^>]+>)*</button>`),
      );
  });

  test("opens on General at project scope when the chat has a project, and says whose settings these are", () => {
    const html = render();
    expect(html).toContain("Applying settings for");
    expect(html).toContain('role="tablist" aria-label="Scope"');
    const tabs = tags(html, "button").filter((tag) => attribute(tag, "role") === "tab");
    expect(tabs.map((tag) => attribute(tag, "aria-selected"))).toEqual(["false", "true"]);
    expect(html).toMatch(/role="tab"[^>]*>(?:<[^>]+>)*This device/);
    expect(html).toMatch(/role="tab"[^>]*>(?:<[^>]+>)*repo/);
    expect(html).toContain("Saved for repo only.");
  });

  test("a generated key keeps its label on the control and its source as the control's description", () => {
    const html = render();
    const minutes = control(html, "Hibernate minutes");
    expect(minutes, "the input labelled Hibernate minutes").toBeTruthy();
    expect(described(html, minutes)).toMatch(/120, from settings\.json/);
    const calls = control(html, "Tool calls");
    expect(attribute(calls ?? "", "role")).toBe("combobox");
    expect(described(html, calls)).toMatch(/all, from default/);
    const enter = tags(html, "button").find((tag) => attribute(tag, "aria-label") === "Enter sends");
    expect(attribute(enter ?? "", "role")).toBe("switch");
    expect(html).toContain('id="setting-hibernate_minutes"');
  });

  test("a key the policy locks is drawn but cannot be edited", () => {
    const html = render();
    const tokens = control(html, "Handoff tokens");
    expect(tokens).toMatch(/\sdisabled(=""|\s|>)/);
    expect(described(html, tokens)).toMatch(/Locked by/);
  });

  test("a key set at this scope offers its reset, described by its row; an inherited one does not", () => {
    const resets = (html: string) =>
      tags(html, "button")
        .filter((tag) => /^Reset to (default|inherited value)$/.test(attribute(tag, "aria-label") ?? ""))
        .map((tag) => `${attribute(tag, "aria-label")}: ${described(html, tag)}`);
    const device = render({ project: undefined });
    expect(resets(device)).toEqual(["Reset to default: Hibernate minutes"]);
    expect(resets(render())).toEqual([]);
    // settings.e2e.ts finds the field with getByLabel("Hibernate minutes"): no other control may carry that name.
    expect(device).not.toMatch(/aria-label="[^"]*Hibernate minutes[^"]*"/);
    const title = /<h3 id="([^"]+)"[^>]*>Hibernate minutes<\/h3>/.exec(device)?.[1] ?? "";
    expect(title).not.toBe("");
    expect(
      tags(device, "[a-z0-9]+").filter((tag) => (attribute(tag, "aria-labelledby") ?? "").split(" ").includes(title)),
    ).toEqual([]);
  });

  test("every generated row shows where its value comes from behind one layers button", () => {
    const html = render();
    expect(html).toContain('aria-label="Inherited from this device. Show where this value comes from"');
    expect(html).toContain('aria-label="Built-in default. Show where this value comes from"');
    expect(render({ project: undefined })).toContain(
      'aria-label="Set on this device. Show where this value comes from"',
    );
  });

  test("the language has one row: the device's eleven languages, not the two of settings.json beside it", () => {
    const html = render({ project: undefined });
    expect(count(html, /<label[^>]*>(?:<[^>]+>)*Language(?:<[^>]+>)*<\/label>/)).toBe(1);
    expect(html).toContain('id="language"');
    expect(html).toContain('id="time-format"');
    expect(html).toContain('id="navigation-entries"');
    expect(html).toContain("System default follows your browser or OS language.");
  });

  test("the sidebar's own settings are mounted where T3 Code has them, from the sidebar's preferences", () => {
    const general = render({ project: undefined });
    expect(general).toContain('aria-label="Navigation entries: 3 of 3 on"');
    expect(general).toContain("Settings always stays visible.");
    for (const title of ["Unpin confirmation", "Archive confirmation", "Delete confirmation"]) {
      const toggle = tags(general, "button").find((tag) => attribute(tag, "aria-label") === title);
      expect(attribute(toggle ?? "", "role"), title).toBe("switch");
    }
    expect(general).toContain('id="confirmations"');

    const threads = render({ initialPage: "/settings/threads" });
    expect(current(threads)).toEqual(["/settings/threads"]);
    expect(textOf(threads, "settings-breadcrumb-current")).toBe("Threads");
    expect(threads).toContain("Snooze options");
    expect(threads).toContain("Working section");

    devicePreferences.set({ labsWarningAccepted: true });
    const labs = render({ initialPage: "Labs" });
    const boring = tags(labs, "button").find(
      (tag) => attribute(tag, "aria-label") === "Boring sidebar (group by project)",
    );
    expect(attribute(boring ?? "", "role")).toBe("switch");
  });

  test("General offers to restore this device's defaults, and no other page does", () => {
    expect(render({ project: undefined })).toMatch(/>(?:<[^>]+>)*Restore device defaults/);
    expect(render({ initialPage: "Voice" })).not.toContain("Restore device defaults");
  });

  test("a preference saved on this device is read-only at project scope and says where to change it", () => {
    const html = render();
    expect(html).toContain('aria-description="Saved on this device. Select This device to change it."');
    expect(render({ project: undefined })).not.toContain("Select This device to change it.");
  });

  test("list keys fold under Advanced, closed until asked for or searched", () => {
    const html = render();
    expect(html).toMatch(/<button[^>]*aria-expanded="false"[^>]*>(?:<[^>]+>)*Advanced/);
    expect(control(html, "Hidden projects")).toBeUndefined();
    const searched = render({ initialPage: "/settings/general#setting-hidden_projects" });
    expect(searched).toMatch(/<button[^>]*aria-expanded="true"[^>]*>(?:<[^>]+>)*Advanced/);
    expect(control(searched, "Hidden projects")).toBeTruthy();
  });

  test("the environment's values arrive masked and stay a text field labelled Env", () => {
    const html = render({ initialPage: "Environment", project: undefined });
    expect(current(html)).toEqual(["/settings/environment"]);
    const env = control(html, "Env");
    expect(attribute(env ?? "", "value")).toBe("TOKEN=[secret]");
    expect(attribute(env ?? "", "type")).toBe("text");
    expect(html).toContain("Variables every agent gets.");
  });

  test("MCP servers keep their controls", () => {
    const servers = render({ initialPage: "MCP servers" });
    expect(servers).toMatch(/<ul[^>]*aria-label="MCP servers"/);
    expect(servers).toMatch(/<li[^>]*aria-label="files"/);
    expect(control(servers, "Name")).toBeTruthy();
    expect(control(servers, "Command and arguments, or an http URL")).toBeTruthy();
    expect(servers).toMatch(/>(?:<[^>]+>)*Add server/);
  });

  test("Diagnostics is the app's own section: feedback, the way to the details, triage, this install, its log", () => {
    for (const target of ["Diagnostics", "/settings/diagnostics", "/settings/maintenance", "/settings/storage"]) {
      const html = render({ initialPage: target, agent: ["codex"] }, diagnosticsRead);
      expect(current(html), target).toEqual(["/settings/diagnostics"]);
      expect(textOf(html, "settings-breadcrumb-current")).toBe("Diagnostics");
      for (const row of ["agent-feedback", "view-diagnostics", "triage"]) expect(html, row).toContain(`id="${row}"`);
      // settings.e2e.ts presses the one button named Triage.
      expect(count(html, /<button[^>]*>(?:<[^>]+>)*Triage(?:<[^>]+>)*<\/button>/)).toBe(1);
      expect(html).toMatch(/<button[^>]*>(?:<[^>]+>)*View diagnostics/);
      expect(html).toContain('aria-label="Last lines of the log"');
      expect(html).toContain("ade: started");
      // The install's facts come from the app, the policy's limit from the settings the page already read.
      expect(html).toContain("<dd>9.9.9</dd>");
      expect(html).toContain("<dd>No mode limit</dd>");
      // Saved on this device: there is no scope to pick.
      expect(html).not.toContain('role="tablist"');
    }
  });

  test("Doctor's report follows Diagnostics, and waits there for the file that draws it", () => {
    const html = render({ initialPage: "Diagnostics" }, diagnosticsRead);
    expect(html).toMatch(/<p role="status"[^>]*>Checking the store…<\/p>/);
    // T3 Code's Maintenance lists its database storage under the rest of the page.
    expect(html.indexOf("Checking the store…")).toBeGreaterThan(html.indexOf('aria-label="Last lines of the log"'));
    for (const page of ["General", "About", "/settings/diagnostics-details"])
      expect(render({ initialPage: page }), page).not.toContain("Checking the store…");
  });

  test("Processes and traces is a detail page under Diagnostics, with the way back", () => {
    for (const target of [
      "/settings/diagnostics-details",
      "Processes and traces",
      "/settings/diagnostics#telemetry-export",
    ]) {
      const html = render({ initialPage: target });
      expect(current(html), target).toEqual(["/settings/diagnostics"]);
      expect(textOf(html, "settings-breadcrumb-current")).toBe("Processes and traces");
      expect(count(html, /<button[^>]*aria-label="Back to Diagnostics"/)).toBe(1);
      expect(html).toContain('id="settings-page-diagnostics-details"');
      expect(html).not.toContain('role="tablist"');
    }
    // It has no entry of its own in the navigation.
    expect(navButtons(render())).not.toContain("/settings/diagnostics-details");
  });

  test("a section the app hands in under the id of Diagnostics takes the page over, Doctor's report with it", () => {
    const html = render({
      initialPage: "Diagnostics",
      sections: [
        {
          id: "diagnostics",
          title: "Diagnostics",
          group: "more",
          icon: "wrench",
          scope: "device",
          render: () => <p>Another diagnostics page</p>,
        },
      ],
    });
    expect(html).toContain("Another diagnostics page");
    expect(html).not.toContain('id="triage"');
    expect(html).not.toContain("Checking the store…");
    expect(navButtons(html).filter((path) => path === "/settings/diagnostics")).toHaveLength(1);
  });

  test("General asks before a terminal closes, as T3 Code does, until this device turns that off", () => {
    const toggle = (html: string) =>
      tags(html, "button").find((tag) => attribute(tag, "aria-label") === "Confirm terminal closing");
    const html = render({ project: undefined });
    expect(html).toContain('id="terminal-close-confirmation"');
    expect(html).toContain("Ask before closing terminals and stopping their running processes.");
    expect(attribute(toggle(html) ?? "", "role")).toBe("switch");
    expect(attribute(toggle(html) ?? "", "aria-checked")).toBe("true");
    expect(html).not.toContain('aria-label="Reset terminal close confirmation to default"');
    // With the other confirmations, after the sidebar's three and before the display's rows.
    const at = html.indexOf('id="terminal-close-confirmation"');
    expect(at).toBeGreaterThan(html.indexOf('id="confirmations"'));
    expect(at).toBeGreaterThan(html.indexOf("Delete confirmation"));
    expect(at).toBeLessThan(html.indexOf('id="language"'));

    devicePreferences.set({ confirmTerminalClose: false });
    const off = render({ project: undefined });
    expect(attribute(toggle(off) ?? "", "aria-checked")).toBe("false");
    expect(off).toContain('aria-label="Reset terminal close confirmation to default"');
    // At a project's scope the row shows its value and takes no input.
    const scoped = render();
    expect(attribute(toggle(scoped) ?? "", "aria-checked")).toBe("false");
    expect(scoped).not.toContain('aria-label="Reset terminal close confirmation to default"');
  });

  test("Chat holds where subagents and side chats open: T3 Code's section, the row another file draws", () => {
    for (const target of ["/settings/chat", "Chat", "/settings/chat#side-thread-open-target"]) {
      const html = render({ initialPage: target });
      expect(textOf(html, "settings-breadcrumb-current"), target).toBe("Chat");
      expect(current(html), target).toEqual(["/settings/chat"]);
      // The section T3 Code has it in, under its name.
      expect(html, target).toMatch(/<section id="side-threads"[^>]*>.*?<h2[^>]*>Subagents and side chats<\/h2>/s);
      // The row is the side chat's own, on an element a link and a search result land on.
      const row = textOf(html, "side-thread-open-target");
      expect(row, target).toContain("Open subagents and side chats in");
      expect(row, target).toContain(
        "Where a click opens a subagent, a side chat, or a thread on a linked environment.",
      );
      expect(html, target).toMatch(/<div id="side-thread-open-target" tabindex="-1"/);
      expect(control(html, "Open subagents and side chats in"), target).toBeDefined();
      // The choice is this device's: no scope to pick.
      expect(html, target).not.toContain('role="tablist"');
    }
  });

  test("Chat opens threads at the last message once this device asks: T3 Code's section and row, after the side chat's", () => {
    const toggle = (html: string) =>
      tags(html, "button").find((tag) => attribute(tag, "aria-label") === "Open threads at your last message");
    for (const target of ["/settings/chat", "/settings/chat#open-threads-at-last-user-message"]) {
      const html = render({ initialPage: target });
      expect(textOf(html, "settings-breadcrumb-current"), target).toBe("Chat");
      expect(html, target).toMatch(/<section id="opening-threads"[^>]*>.*?<h2[^>]*>Opening threads<\/h2>/s);
      expect(html.indexOf('id="opening-threads"'), target).toBeGreaterThan(html.indexOf('id="side-threads"'));
      expect(html, target).toMatch(
        /<div id="open-threads-at-last-user-message" tabindex="-1" data-slot="settings-row"/,
      );
      expect(html, target).toContain(
        "Show your last message at the top with the reply below it, instead of jumping to the end.",
      );
      expect(attribute(toggle(html) ?? "", "role"), target).toBe("switch");
      expect(attribute(toggle(html) ?? "", "aria-checked"), target).toBe("false");
      expect(html, target).not.toContain('aria-label="Reset open threads at your last message to default"');
      expect(html, target).not.toContain('role="tablist"');
    }
    devicePreferences.set({ openAtLastPrompt: true });
    const on = render({ initialPage: "Chat" });
    expect(attribute(toggle(on) ?? "", "aria-checked")).toBe("true");
    expect(on).toContain('aria-label="Reset open threads at your last message to default"');
  });

  test("Threads keeps how a reply streams under Advanced, as T3 Code does: folded until a link or the search asks", () => {
    const folded = render({ initialPage: "/settings/threads" });
    expect(folded).toMatch(/<button[^>]*aria-expanded="false"[^>]*>(?:<[^>]+>)*Advanced/);
    expect(folded).not.toContain('id="response-streaming"');
    // The sidebar's rows come first, in the same group.
    expect(folded.indexOf("Snooze options")).toBeGreaterThan(0);
    expect(folded.indexOf("Snooze options")).toBeLessThan(folded.indexOf("settings-advanced-trigger"));

    const html = render({ initialPage: "/settings/threads#response-streaming" });
    expect(textOf(html, "settings-breadcrumb-current")).toBe("Threads");
    expect(html).toMatch(/<button[^>]*aria-expanded="true"[^>]*>(?:<[^>]+>)*Advanced/);
    expect(html).toMatch(/<div id="response-streaming" tabindex="-1" data-slot="settings-row"/);
    expect(attribute(control(html, "Response streaming") ?? "", "role")).toBe("combobox");
    // ADE's own mode until this device picks another; the row says what the picked mode does.
    expect(html).toContain("Show text as it arrives");
    expect(html).toContain("Text appears as the agent writes it.");
    expect(html).not.toContain('aria-label="Reset response streaming to default"');
    expect(html).not.toContain('role="tablist"');

    devicePreferences.set({ responseStreamingMode: "paragraph" });
    const paragraph = render({ initialPage: "/settings/threads#response-streaming" });
    expect(paragraph).toContain("Show finished paragraphs");
    expect(paragraph).toContain("Each paragraph or code block appears as soon as it is complete.");
    expect(paragraph).not.toContain("Text appears as the agent writes it.");
    expect(paragraph).toContain('aria-label="Reset response streaming to default"');
    devicePreferences.set({ responseStreamingMode: "turn" });
    const turn = render({ initialPage: "/settings/threads#response-streaming" });
    expect(turn).toContain("Wait for the full response");
    expect(turn).toContain("Text appears once the agent finishes its turn.");
  });

  test("Appearance holds whether math is typeset and code wraps, under the appearance page: T3 Code's two rows", () => {
    const toggle = (html: string, name: string) =>
      tags(html, "button").find((tag) => attribute(tag, "aria-label") === name);
    for (const target of ["/settings/appearance", "Appearance", "/settings/appearance#math-rendering"]) {
      const html = render({ initialPage: target });
      expect(textOf(html, "settings-breadcrumb-current"), target).toBe("Appearance");
      expect(html, target).toMatch(/<div id="math-rendering" tabindex="-1" data-slot="settings-row"/);
      expect(html, target).toMatch(/<div id="word-wrap" tabindex="-1" data-slot="settings-row"/);
      // T3 Code's order: math, then wrapping. Both come after the appearance page itself.
      expect(html.indexOf('id="math-rendering"'), target).toBeLessThan(html.indexOf('id="word-wrap"'));
      expect(html.indexOf('id="math-rendering"'), target).toBeGreaterThan(
        html.indexOf('id="settings-page-appearance"'),
      );
      expect(attribute(toggle(html, "Render math") ?? "", "aria-checked"), target).toBe("false");
      expect(attribute(toggle(html, "Wrap code blocks by default") ?? "", "aria-checked"), target).toBe("true");
      // What the rows promise is what the transcript does with them here: messages and their code blocks.
      expect(html, target).toContain("in messages. The composer keeps TeX source editable.");
      expect(html, target).toContain("Wrap long lines in code blocks by default.");
      expect(html, target).not.toContain("file previews");
      expect(html, target).not.toContain('aria-label="Reset math rendering to default"');
      expect(html, target).not.toContain('aria-label="Reset word wrapping to default"');
      expect(html, target).not.toContain('role="tablist"');
    }
    devicePreferences.set({ math: true, wordWrap: false });
    const changed = render({ initialPage: "Appearance" });
    expect(attribute(toggle(changed, "Render math") ?? "", "aria-checked")).toBe("true");
    expect(attribute(toggle(changed, "Wrap code blocks by default") ?? "", "aria-checked")).toBe("false");
    expect(changed).toContain('aria-label="Reset math rendering to default"');
    expect(changed).toContain('aria-label="Reset word wrapping to default"');
    // No other page draws them.
    for (const page of [undefined, "Chat", "/settings/threads#response-streaming"]) {
      const html = render({ initialPage: page });
      expect(html, String(page)).not.toContain('id="math-rendering"');
      expect(html, String(page)).not.toContain('id="word-wrap"');
    }
  });

  test("General's restore covers how a thread reads, and is offered once one of the four changed", () => {
    // The header's button, which is disabled while nothing differs from the defaults.
    const offered = (html: string) => {
      const at = html.indexOf("Restore device defaults");
      const tag = html.slice(html.lastIndexOf("<button", at), at);
      return !/\sdisabled(=""|\s|>)/.test(tag);
    };
    expect(offered(render({ project: undefined }))).toBe(false);
    for (const patch of [
      { responseStreamingMode: "turn" as const },
      { wordWrap: false },
      { math: true },
      { openAtLastPrompt: true },
    ]) {
      devicePreferences.set(patch);
      expect(offered(render({ project: undefined })), JSON.stringify(patch)).toBe(true);
      devicePreferences.reset();
    }
  });

  test("Background activity is the app's own section after Diagnostics, and General leaves its two keys to it", () => {
    for (const target of [
      "/settings/background",
      "Background activity",
      "/settings/background#keep-awake-while-agents-work",
    ]) {
      const html = render({ initialPage: target });
      expect(textOf(html, "settings-breadcrumb-current"), target).toBe("Background activity");
      expect(current(html), target).toEqual(["/settings/background"]);
      expect(html, target).not.toContain('role="tablist"');
    }
    for (const project of ["/home/me/repo", undefined]) {
      const html = render({ project });
      // What the section draws is not drawn again as a generated row; the other keys still are.
      expect(html).not.toContain('id="setting-keep_awake"');
      expect(html).not.toContain('id="setting-resume_on_start"');
      expect(html).not.toContain('aria-label="Keep awake"');
      expect(html).not.toContain('aria-label="Resume on start"');
      expect(html).toContain('id="setting-enter_sends"');
    }
  });

  test("Keybindings is T3 Code's page before Voice: the editor another file draws, on this computer alone", () => {
    for (const target of [
      "/settings/keybindings",
      "Shortcuts",
      "/settings/keybindings#keybinding-ade::ToggleSidebar",
    ]) {
      const html = render({ initialPage: target });
      expect(textOf(html, "settings-breadcrumb-current"), target).toBe("Keybindings");
      expect(current(html), target).toEqual(["/settings/keybindings"]);
      expect(html, target).not.toContain('role="tablist"');
      // The editor's own section, and a row for a command, marked with the command.
      expect(html, target).toContain('id="keybindings"');
      expect(html, target).toContain('data-keybinding-row="ade::ToggleSidebar"');
    }
    // No other page draws it.
    expect(render()).not.toContain("data-keybinding-row");
  });

  test("a page saved on this device alone has no scope to pick", () => {
    for (const page of [
      "Voice",
      "Appearance",
      "Chat",
      "Keybindings",
      "Background activity",
      "Providers",
      "Bots",
      "Threads",
      "Devices",
      "Projects",
      "Environments",
      "Sharing & access",
      "Labs",
      "About",
    ]) {
      const html = render({ initialPage: page });
      expect(html, page).not.toContain('role="tablist"');
      expect(html, page).not.toContain("Applying settings for");
    }
  });

  test("Labs waits behind its warning until this device accepts it", () => {
    const gated = render({ initialPage: "/settings/beta#broadcast-mode" });
    expect(current(gated)).toEqual(["/settings/labs"]);
    expect(gated).toMatch(/role="dialog"[^>]*aria-labelledby="labs-warning-title"/);
    expect(gated).toContain("Labs features are not stable");
    expect(gated).toMatch(/>(?:<[^>]+>)*Go back/);
    expect(gated).toMatch(/>(?:<[^>]+>)*I understand/);
    expect(gated).toMatch(/<div[^>]*\sinert=""[^>]*aria-hidden="true"/);

    devicePreferences.set({ labsWarningAccepted: true });
    const open = render({ initialPage: "Labs" });
    expect(open).not.toContain('role="dialog"');
    expect(open).not.toMatch(/\sinert=""/);
    const broadcast = tags(open, "button").find((tag) => attribute(tag, "aria-label") === "Broadcast mode");
    expect(attribute(broadcast ?? "", "role")).toBe("switch");
    expect(attribute(broadcast ?? "", "aria-checked")).toBe("false");
    expect(open).toContain("Sent and copied text stays unchanged.");
  });

  test("Labs shows the saved thread pop-out switch only on desktop", () => {
    const platform = vi.spyOn(keysContext, "platformContext");
    try {
      devicePreferences.set({ labsWarningAccepted: true, threadPopoutWindowsEnabled: true });
      platform.mockReturnValue({ isMac: false, isDesktop: false, isWeb: true });
      expect(render({ initialPage: "Labs" })).not.toContain("Thread pop-out windows");
      platform.mockReturnValue({ isMac: false, isDesktop: true, isWeb: false });
      const html = render({ initialPage: "/settings/labs#thread-popout-windows" });
      expect(html).toContain('id="thread-popout-windows"');
      const toggle = control(html, "Thread pop-out windows") ?? "";
      expect(attribute(toggle, "role")).toBe("switch");
      expect(attribute(toggle, "aria-checked")).toBe("true");
    } finally {
      platform.mockRestore();
    }
  });

  test("the search has the app icon only on desktop", () => {
    const platform = vi.spyOn(keysContext, "platformContext");
    try {
      for (const isDesktop of [false, true]) {
        platform.mockReturnValue({ isMac: false, isDesktop, isWeb: !isDesktop });
        // A link to no page goes where its row is, if the search has that row.
        const page = isDesktop ? "/settings/appearance" : "/settings/general";
        expect(current(render({ initialPage: "/settings/nowhere#app-icon" }))).toEqual([page]);
      }
    } finally {
      platform.mockRestore();
    }
  });

  test("old and unknown links land where T3 Code sends them", () => {
    expect(current(render({ initialPage: "/settings/storage" }))).toEqual(["/settings/diagnostics"]);
    expect(current(render({ initialPage: "/settings/nowhere" }))).toEqual(["/settings/general"]);
    expect(current(render({ initialPage: "/settings/integrations" }))).toEqual(["/settings/general"]);
    const licenses = render({ initialPage: "/settings/open-source-licenses" });
    expect(current(licenses)).toEqual(["/settings/about"]);
    expect(textOf(licenses, "settings-breadcrumb-current")).toBe("Open source licenses");
    expect(licenses).toContain("lucide-static");
    expect(licenses).toContain("T3 Code");
    expect(licenses).toContain("transcribe.cpp");
  });

  test("About links to the licenses page", () => {
    const html = render({ initialPage: "About" });
    expect(html).toContain('id="open-source-licenses"');
    expect(html).toMatch(/>(?:<[^>]+>)*View licenses/);
  });

  test("a section handed in by the app gets its entry, its page and its place in the breadcrumb", () => {
    const html = render({
      initialPage: "/settings/web-client",
      sections: [
        {
          id: "web-client",
          title: "Web client",
          group: "connections",
          icon: "app-window",
          scope: "device",
          after: "connections",
          render: ({ project, chatProject }) => (
            <p>
              Served to {project ?? "this device"} from {chatProject}
            </p>
          ),
        },
      ],
    });
    expect(navButtons(html)).toContain("/settings/web-client");
    expect(navButtons(html).indexOf("/settings/web-client")).toBe(
      navButtons(html).indexOf("/settings/connections") + 1,
    );
    expect(current(html)).toEqual(["/settings/web-client"]);
    expect(html).toMatch(/Served to (?:<!-- -->)?this device(?:<!-- -->)? from (?:<!-- -->)?\/home\/me\/repo/);
    expect(textOf(html, "settings-breadcrumb-current")).toBe("Web client");
    expect(html).not.toContain('role="tablist"');
  });

  test("Devices is a section of its own, where T3 Code lists it, saved on this device", () => {
    for (const target of ["/settings/devices", "Devices"]) {
      const html = render({ initialPage: target });
      expect(current(html), target).toEqual(["/settings/devices"]);
      expect(textOf(html, "settings-breadcrumb-current")).toBe("Devices");
      expect(html).toContain('id="settings-page-devices"');
    }
    // Set aside by default: no entry, and a link to it lands on General.
    setPhones(false);
    const hidden = render({ initialPage: "/settings/devices" });
    expect(textOf(hidden, "settings-breadcrumb-current")).toBe("General");
    expect(hidden).not.toContain("/settings/devices");
  });

  test("Sharing & access is the client access page, where T3 Code lists it, saved on this device", () => {
    for (const target of ["/settings/access", "Client access", "/settings/connections#authorized-clients"]) {
      const html = render({ initialPage: target });
      expect(current(html), target).toEqual(["/settings/access"]);
      expect(textOf(html, "settings-breadcrumb-current")).toBe("Sharing & access");
      expect(html).toContain('id="settings-page-access"');
      // Another file draws the page; until it is read the section says what it waits for.
      expect(html).toMatch(/<p role="status"[^>]*>Reading client access…<\/p>/);
    }
    const order = navButtons(render());
    expect(order.indexOf("/settings/access")).toBe(order.indexOf("/settings/connections") + 1);
  });

  test("About is T3 Code's two sections: App with the CLI command over the welcome page, and Legal", () => {
    const cli: CliCommandState = {
      supported: true,
      reason: null,
      installed_path: null,
      on_path: false,
      existing: null,
      shadowed_by: null,
      path_setup: null,
      launcher_path: null,
      bundled: true,
    };
    const html = render({ initialPage: "/settings/about#cli-command" }, (client) =>
      client.setQueryData(CLI_STATE_KEY, cli),
    );
    expect(current(html)).toEqual(["/settings/about"]);
    expect(html).toMatch(/<section id="about"[^>]*>(?:<[^>]+>)*<h2[^>]*>App<\/h2>/);
    expect(html).toMatch(/<section id="legal"[^>]*>(?:<[^>]+>)*<h2[^>]*>Legal<\/h2>/);
    // The desktop integration draws the row, under T3 Code's id, once the command's state is read.
    expect(html).toMatch(/<div id="cli-command"[^>]*data-slot="settings-row"/);
    expect(html).toMatch(/<h3[^>]*>CLI command<\/h3>/);
    const card = html.split('data-slot="settings-group"').find((part) => part.includes('id="cli-command"')) ?? "";
    expect(card.indexOf('id="cli-command"')).toBeLessThan(card.indexOf('id="welcome-page"'));
    expect(card).not.toContain('id="open-source-licenses"');
    expect(html.indexOf('<section id="about"')).toBeLessThan(html.indexOf('<section id="legal"'));
    expect(html.indexOf('<section id="legal"')).toBeLessThan(html.indexOf('id="open-source-licenses"'));

    // Before that the card holds the welcome page alone, and leaves no empty row.
    const unread = render({ initialPage: "About" });
    expect(unread).not.toContain('id="cli-command"');
    expect(unread).toContain('id="welcome-page"');
  });

  test("Projects holds the way back to the import, and the chat project's scripts when it has one", () => {
    const withProject = render({ initialPage: "Project scripts" });
    expect(current(withProject)).toEqual(["/settings/projects"]);
    expect(textOf(withProject, "settings-breadcrumb-current")).toBe("Projects");
    expect(withProject).toContain('id="import-projects"');
    expect(withProject).toMatch(/<h2[^>]*>(?:<[^>]+>)*Project scripts/);
    const without = render({ project: undefined, initialPage: "/settings/projects" });
    expect(current(without)).toEqual(["/settings/projects"]);
    expect(without).toContain('id="import-projects"');
    expect(without).not.toContain("Project scripts");
  });

  test("About offers the welcome page again", () => {
    expect(render({ initialPage: "About" })).toContain('id="welcome-page"');
  });

  test("without a project there is one scope", () => {
    const html = render({ project: undefined });
    const tabs = tags(html, "button").filter((tag) => attribute(tag, "role") === "tab");
    expect(tabs.map((tag) => attribute(tag, "aria-selected"))).toEqual(["true"]);
    expect(html).toContain("Saved in settings.json on this device.");
  });

  test("nothing of T3 Connect is drawn", () => {
    for (const page of [undefined, "Labs", "About", "Environments", "/settings/access"]) {
      const html = render({ initialPage: page });
      expect(html).not.toMatch(/T3 Connect|Sign in to|Guest links/);
    }
  });
});

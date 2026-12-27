import { describe, expect, test } from "vitest";
import {
  SECRET_COMMAND,
  argumentMenu,
  commandMenu,
  emptyMenuText,
  mentionMenu,
  mentionPaths,
  pullRequestMenu,
  scoreMatch,
  skillMenu,
  stripFrontmatter,
} from "./composer-menu-items";

const command = (name: string, description = "", hint = "") => ({ name, description, hint });
const commands = [
  command("model", "Switch the model"),
  command("clear", "Start a fresh session"),
  command("resume", "Open a saved session", "[id]"),
  command("rename-title", "Rename this session"),
  command("skill:review", "Review the changes"),
  command("skill:release", "Cut a release"),
];
const labels = (items: { label: string }[]) => items.map((item) => item.label);

describe("scoreMatch", () => {
  test("ranks exact, prefix, word boundary, inclusion and loose matches in that order", () => {
    const scores = ["model", "models", "rename-model", "remodeling", "m-o-d-e-l"].map((value) =>
      scoreMatch(value, "model"),
    );
    expect(scores.every((score) => score !== null)).toBe(true);
    expect([...scores].sort((a, b) => a! - b!)).toEqual(scores);
    expect(new Set(scores).size).toBe(scores.length);
    expect(scoreMatch("clear", "model")).toBeNull();
  });

  test("ignores case", () => {
    expect(scoreMatch("README.md", "readme")).toBe(scoreMatch("readme.md", "readme"));
  });
});

describe("commandMenu", () => {
  test("lists the session's commands and then its skills at the start of a prompt", () => {
    const items = commandMenu({ commands, query: "", atStart: true });
    expect(labels(items)).toEqual(["/model", "/clear", "/resume", "/rename-title", "/skill:review", "/skill:release"]);
    expect(items[2]).toMatchObject({
      kind: "command",
      insert: "/resume ",
      hint: "[id]",
      description: "Open a saved session",
    });
    expect(items[4]).toMatchObject({ kind: "skill", insert: "/skill:review " });
  });

  test("is not cut to eight rows", () => {
    const many = Array.from({ length: 40 }, (_, at) => command(`command-${at}`));
    expect(commandMenu({ commands: many, query: "", atStart: true })).toHaveLength(40);
  });

  test("ranks a name before a description and a command before a skill of the same rank", () => {
    const set = [command("skill:re", "x"), command("re", "x"), command("clear", "re"), command("rename-title", "x")];
    expect(labels(commandMenu({ commands: set, query: "re", atStart: true }))).toEqual([
      "/re",
      "/skill:re",
      "/rename-title",
      "/clear",
    ]);
  });

  test("finds a skill by its own name, without the skill: prefix", () => {
    // `/rename-title` holds the letters in order, so it follows as a loose match.
    expect(labels(commandMenu({ commands, query: "rel", atStart: true }))).toEqual(["/skill:release", "/rename-title"]);
    expect(labels(commandMenu({ commands, query: "review", atStart: true }))).toEqual(["/skill:review"]);
  });

  test("only skills follow prose, while /model can start any line", () => {
    expect(labels(commandMenu({ commands, query: "", atStart: false }))).toEqual(["/skill:review", "/skill:release"]);
    expect(labels(commandMenu({ commands, query: "", atStart: false, atLineStart: true }))).toEqual([
      "/model",
      "/skill:review",
      "/skill:release",
    ]);
    expect(labels(commandMenu({ commands, query: "cl", atStart: false }))).toEqual([]);
  });

  test("the window's own /secret is offered anywhere and leaves nothing in the text, an agent's /secret is not", () => {
    const own = commandMenu({ commands: [...commands, SECRET_COMMAND], query: "sec", atStart: false });
    expect(own).toMatchObject([{ label: "/secret", kind: "command", insert: "" }]);
    const agents = [command("secret", "Of the agent")];
    expect(commandMenu({ commands: agents, query: "sec", atStart: false })).toEqual([]);
    expect(commandMenu({ commands: agents, query: "sec", atStart: true })).toMatchObject([{ insert: "/secret " }]);
  });

  test("leaves skills out when the setting hides them from the slash menu", () => {
    expect(labels(commandMenu({ commands, query: "", atStart: true, showSkills: false }))).toEqual([
      "/model",
      "/clear",
      "/resume",
      "/rename-title",
    ]);
  });

  test("a hidden skill is in neither menu", () => {
    const hiddenSkills = ["review"];
    expect(labels(commandMenu({ commands, query: "", atStart: true, hiddenSkills }))).not.toContain("/skill:review");
    expect(labels(skillMenu({ commands, query: "", hiddenSkills }))).toEqual(["$release"]);
  });
});

describe("skillMenu", () => {
  test("lists skills by their own name and inserts the skill command", () => {
    const items = skillMenu({ commands, query: "" });
    expect(labels(items)).toEqual(["$review", "$release"]);
    expect(items[0]).toMatchObject({
      kind: "skill",
      value: "review",
      insert: "/skill:review ",
      description: "Review the changes",
    });
    expect(labels(skillMenu({ commands, query: "rel" }))).toEqual(["$release"]);
  });

  test("the expander lists the same skills and inserts nothing itself", () => {
    const items = skillMenu({ commands, query: "", expand: true });
    expect(labels(items)).toEqual([":review", ":release"]);
    expect(items[0]).toMatchObject({ kind: "expand", value: "review", insert: "" });
  });
});

describe("mentionMenu", () => {
  const files = ["src/main.rs", "src/ui/main_menu.rs", "README.md", "docs/remain.md"];
  const sessions = [
    { id: "s-1", title: "Fix the main menu" },
    { id: "s-2", title: "Release notes" },
  ];

  test("a file row is its name, with the folder as the description", () => {
    const items = mentionMenu({ query: "readme", files });
    expect(items).toEqual([
      {
        id: "file:README.md",
        kind: "file",
        group: "Files",
        label: "README.md",
        description: "",
        value: "README.md",
        insert: "@README.md ",
      },
    ]);
    expect(mentionMenu({ query: "main.rs", files })[0]).toMatchObject({
      label: "main.rs",
      description: "src",
      insert: "@src/main.rs ",
    });
  });

  test("a file in a folder is named by its whole path for a screen reader; the other rows read as they show", () => {
    expect(mentionMenu({ query: "main.rs", files })[0]).toMatchObject({ label: "main.rs", name: "src/main.rs" });
    expect(mentionMenu({ query: "remain", files })[0]).toMatchObject({ label: "remain.md", name: "docs/remain.md" });
    expect(mentionMenu({ query: "ui", files: ["src/ui/"] })[0]).toMatchObject({ label: "ui/", name: "src/ui/" });
    // At the root the name it shows is the path.
    expect(mentionMenu({ query: "readme", files })[0]).not.toHaveProperty("name");
    expect(mentionMenu({ query: "release", sessions })[0]).not.toHaveProperty("name");
  });

  test("a match in the name ranks before a match in the folder", () => {
    expect(labels(mentionMenu({ query: "main", files: ["main/other.rs", "src/main.rs", "src/remain.rs"] }))).toEqual([
      "main.rs",
      "remain.rs",
      "other.rs",
    ]);
  });

  test("sessions, projects, models and machines come before files, each in its group", () => {
    const items = mentionMenu({
      query: "",
      files,
      sessions,
      projects: [{ name: "agent", path: "/work/agent" }],
      models: [{ id: "opus", label: "Opus" }],
      environments: [{ id: "studio", label: "Studio", online: false }],
    });
    expect(items.map((item) => item.group)).toEqual([
      "Threads",
      "Threads",
      "Machines",
      "Models",
      "Projects",
      "Files",
      "Files",
      "Files",
      "Files",
    ]);
    expect(items[0]).toMatchObject({ kind: "thread", label: "Fix the main menu", insert: "@thread:s-1 " });
    expect(items[2]).toMatchObject({ kind: "environment", insert: "@studio ", description: "Offline", disabled: true });
    expect(items[3]).toMatchObject({ kind: "model", insert: "@opus " });
    expect(items[4]).toMatchObject({
      kind: "project",
      label: "agent",
      description: "/work/agent",
      insert: "/work/agent ",
    });
  });

  test("the session a composer belongs to is not offered to itself", () => {
    expect(labels(mentionMenu({ query: "", files: [], sessions, current: "s-1" }))).toEqual(["Release notes"]);
  });

  test("a query filters every group and long file lists are cut to the limit", () => {
    expect(labels(mentionMenu({ query: "release", files, sessions }))).toEqual(["Release notes"]);
    const many = Array.from({ length: 500 }, (_, at) => `src/file-${at}.ts`);
    expect(mentionMenu({ query: "file", files: many, limit: 50 })).toHaveLength(50);
  });

  test("the session's side chats come first, by their title, and insert their link", () => {
    const items = mentionMenu({
      query: "",
      files: ["notes.md"],
      sessions: [
        { id: "s-2", title: "Other work" },
        { id: "b-side", title: "Why does it fail" },
      ],
      sideChats: [
        { id: "b-side", label: "Why does it fail", insert: "ade://session/b-side " },
        { id: "b-two", label: "Side chat", insert: "ade://session/b-two " },
      ],
    });
    expect(items.map((item) => [item.group, item.label, item.insert])).toEqual([
      ["Side chats", "Why does it fail", "ade://session/b-side "],
      ["Side chats", "Side chat", "ade://session/b-two "],
      // A side chat is listed once: not again among the sessions.
      ["Threads", "Other work", "@thread:s-2 "],
      ["Files", "notes.md", "@notes.md "],
    ]);
    expect(new Set(items.map((item) => item.id)).size).toBe(items.length);
  });

  test("a query filters the side chats by their title", () => {
    const sideChats = [
      { id: "b-1", label: "Why does it fail", insert: "ade://session/b-1 " },
      { id: "b-2", label: "Rename the module", insert: "ade://session/b-2 " },
    ];
    expect(labels(mentionMenu({ query: "rename", sideChats }))).toEqual(["Rename the module"]);
    expect(mentionMenu({ query: "zzz", sideChats })).toEqual([]);
  });

  test("a path is inserted as the agent reads it, without quoting", () => {
    expect(mentionMenu({ query: "my", files: ["docs/my notes.md"] })[0]!.insert).toBe("@docs/my notes.md ");
  });
});

describe("pullRequestMenu", () => {
  const rows = [
    { number: 12, title: "Fix the menu" },
    { number: 7, title: "Queue pause" },
    { number: 120, title: "Docs" },
  ];

  test("lists the linked pull request first and inserts its number", () => {
    const items = pullRequestMenu({ rows, query: "", links: [{ kind: "pr", number: 7, title: "Old title" }] });
    expect(labels(items)).toEqual(["#7", "#12", "#120"]);
    expect(items[0]).toMatchObject({
      kind: "pull-request",
      description: "Queue pause",
      insert: "#7 ",
      value: "7",
      hint: "Linked",
    });
  });

  test("keeps all linked PRs ahead of other matches, including older links, without duplicating them", () => {
    const links = [
      { kind: "pr", number: 3, title: "A new menu" },
      { kind: "pr", number: 12, title: "Old title" },
      { kind: "pr", number: 77, title: "Menu", error: "Removed" },
      { kind: "issue", number: 5, title: "Menu" },
    ];
    const items = pullRequestMenu({ rows: [{ number: 8, title: "Menu" }, ...rows], query: "menu", links });
    expect(labels(items)).toEqual(["#3", "#12", "#8"]);
    expect(items.map((item) => item.hint)).toEqual(["Linked", "Linked", undefined]);
    expect(items[1]?.description).toBe("Fix the menu");
  });

  test("searches by number and by title", () => {
    expect(labels(pullRequestMenu({ rows, query: "12" }))).toEqual(["#12", "#120"]);
    expect(labels(pullRequestMenu({ rows, query: "queue" }))).toEqual(["#7"]);
  });

  test("shows at most twelve", () => {
    const many = Array.from({ length: 30 }, (_, at) => ({ number: at + 1, title: `PR ${at + 1}` }));
    expect(pullRequestMenu({ rows: many, query: "" })).toHaveLength(12);
  });
});

describe("emptyMenuText", () => {
  test("says why a menu has no rows", () => {
    expect(emptyMenuText("command", "zz")).toBe("No matching command.");
    expect(emptyMenuText("skill", "zz")).toBe("No skills found. Try / to browse provider commands.");
    expect(emptyMenuText("mention", "zz")).toBe("No matching files or folders.");
    expect(emptyMenuText("pull-request", "zz")).toBe("No pull request matches zz.");
    expect(emptyMenuText("pull-request", "")).toBe("No pull requests found in this repository.");
    expect(emptyMenuText("pull-request", "", "unavailable")).toBe("Pull requests are not available for this project.");
    expect(emptyMenuText("pull-request", "", "error")).toBe("Pull requests could not be read for this project.");
  });
});

describe("stripFrontmatter", () => {
  test("drops a YAML header and the blank lines after it", () => {
    expect(stripFrontmatter("---\nname: review\ndescription: x\n---\n\n# Review\n\nDo it.\n")).toBe(
      "# Review\n\nDo it.",
    );
  });

  test("leaves a file without a header alone, but for the space around it", () => {
    expect(stripFrontmatter("\n# Review\n")).toBe("# Review");
  });

  test("a header that never closes is not content", () => {
    expect(stripFrontmatter("---\nname: review\n# Review")).toBe("");
  });
});

test("arguments come from offered commands and the current effort levels", () => {
  const offered = ["ponytail", "mcp", "effort", "workspace"].map((name) => command(name));
  const options = (text: string) => argumentMenu(text, offered, ["low", "high"]);
  expect(labels(options("/ponytail "))).toEqual([
    "/ponytail off",
    "/ponytail lite",
    "/ponytail full",
    "/ponytail ultra",
  ]);
  expect(labels(options("/effort "))).toEqual(["/effort low", "/effort high"]);
  expect(options("/mcp import p")[0]?.insert).toBe("/mcp import project ");
  expect(options("/workspace add ")).toEqual([]);
  expect(options("/goal ")).toEqual([]);
  expect(options("text /effort ")).toEqual([]);
  expect(options("/effort high\n")).toEqual([]);
});

test("choosing a directory keeps the mention open and lists only its children", () => {
  const files = [
    "garden/Pears.md",
    "garden/trees/oak.md",
    "garden/trees/pine.md",
    "garden/.notes",
    ".git/",
    "tools/Pears.md",
  ];
  const rows = (query: string) => mentionMenu({ query, files: mentionPaths(files, query) });
  expect(rows("GARDEN")[0]?.insert).toBe("@garden/");
  expect(
    rows("garden/")
      .map((row) => row.value)
      .sort(),
  ).toEqual(["garden/.notes", "garden/Pears.md", "garden/trees/"]);
  expect(
    rows("pea")
      .map((row) => row.value)
      .sort(),
  ).toEqual(["garden/Pears.md", "tools/Pears.md"]);
  expect(rows("git")).toEqual([]);
  expect(rows(".git")[0]?.insert).toBe("@.git/");
  expect(rows("NOTES")[0]?.insert).toBe("@garden/.notes ");
});

describe("the bots of the mention menu", () => {
  const bots = [
    { id: "a", name: "Ana", role: "Reviews changes" },
    { id: "b", name: "Ben", role: "" },
  ];

  test("they come before the files, by name and by role, and a pick names the bot", () => {
    const items = mentionMenu({ query: "", bots, files: ["ana.md"] });
    expect(items.map((item) => item.id)).toEqual(["bot:a", "bot:b", "file:ana.md"]);
    expect(items[0]).toMatchObject({ kind: "bot", insert: "@Ana ", description: "Reviews changes" });
    expect(mentionMenu({ query: "review", bots }).map((item) => item.id)).toEqual(["bot:a"]);
  });
});

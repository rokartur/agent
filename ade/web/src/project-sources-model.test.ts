// The Add project palette's decisions, as T3 Code 0.1.18-nightly.20261220.6517 makes them.
import { describe, expect, test } from "vitest";
import {
  wslPickerRoot,
  canNavigateUp,
  cloneDisplayName,
  cloneProgressSummary,
  cloneSendBlockReason,
  fileManagerName,
  filterFilesystemBrowseEntries,
  filterPinnedBrowseEntries,
  filterSourceItems,
  getAddProjectInitialQuery,
  getBrowseParentPath,
  getCloneDestinationBrowsePath,
  getCloneDestinationForPickedFolder,
  getCloneDestinationPath,
  getCloneDirectoryName,
  getCloneDirectoryPath,
  getFilesystemBrowsePath,
  getFilesystemBrowseTabCompletion,
  getNewProjectPathPreview,
  githubIncompleteOwnerRepositoryMessage,
  inferProjectTitleFromPath,
  isFilesystemBrowseQuery,
  isUnrepresentablePickedProjectPath,
  isUnsupportedWindowsProjectPath,
  moveHighlight,
  newProjectFolderName,
  normalizePastedCloneUrl,
  resolvePastedPath,
  resolveProjectPathForDispatch,
  sortBrowseEntries,
  sourceItems,
  tildePath,
  type BrowseEntry,
} from "./project-sources-model";

const entries = (...names: string[]): BrowseEntry[] => names.map((name) => ({ name, full_path: `/h/${name}` }));
const names = (list: readonly BrowseEntry[]) => list.map((entry) => entry.name);

describe("paths", () => {
  test("a query browses only when it starts like a path", () => {
    expect(isFilesystemBrowseQuery("~/", "MacIntel")).toBe(true);
    expect(isFilesystemBrowseQuery("/tmp", "MacIntel")).toBe(true);
    expect(isFilesystemBrowseQuery("./src", "MacIntel")).toBe(true);
    expect(isFilesystemBrowseQuery("projects", "MacIntel")).toBe(false);
    expect(isFilesystemBrowseQuery("C:\\Users", "MacIntel")).toBe(false);
    expect(isFilesystemBrowseQuery("C:\\Users", "Win32")).toBe(true);
  });

  test("relative paths resolve against the active project and fold . and ..", () => {
    expect(resolveProjectPathForDispatch("./app", "/Users/a/proj", "MacIntel")).toBe("/Users/a/proj/app");
    expect(resolveProjectPathForDispatch("../x/", "/Users/a/proj", "MacIntel")).toBe("/Users/a/x");
    expect(resolveProjectPathForDispatch("~/a/../b/", null, "MacIntel")).toBe("~/b");
    // `~/..` is the home folder's parent, which the app resolves.
    expect(resolveProjectPathForDispatch("~/../x", null, "MacIntel")).toBe("~/../x");
    expect(resolveProjectPathForDispatch("//tmp/a", null, "MacIntel")).toBe("/tmp/a");
  });

  test("Windows paths are refused off Windows", () => {
    expect(isUnsupportedWindowsProjectPath("C:\\code", "MacIntel")).toBe(true);
    expect(isUnsupportedWindowsProjectPath("C:\\code", "Win32")).toBe(false);
    expect(isUnsupportedWindowsProjectPath("/code", "MacIntel")).toBe(false);
  });

  test("browsing splits the query into its folder and the name being typed", () => {
    expect(getFilesystemBrowsePath("~/pro", "MacIntel")).toEqual({
      isBrowsing: true,
      directoryPath: "~/",
      filterQuery: "pro",
      parentPath: null,
      canBrowseUp: false,
    });
    expect(getFilesystemBrowsePath("~/projects/", "MacIntel")).toEqual({
      isBrowsing: true,
      directoryPath: "~/projects/",
      filterQuery: "",
      parentPath: "~/",
      canBrowseUp: true,
    });
    expect(getFilesystemBrowsePath("projects", "MacIntel").isBrowsing).toBe(false);
  });

  test("the root has no parent; one level down goes back to it", () => {
    expect(getBrowseParentPath("/")).toBeNull();
    expect(canNavigateUp("/")).toBe(false);
    expect(getBrowseParentPath("/Users/")).toBe("/");
    expect(getBrowseParentPath("/Users/a/b/")).toBe("/Users/a/");
    expect(canNavigateUp("/Users/a")).toBe(false);
  });

  test("Add project starts at home, and a bare setting means a folder under it", () => {
    expect(getAddProjectInitialQuery(null)).toBe("~/");
    expect(getAddProjectInitialQuery("Desktop/dev")).toBe("~/Desktop/dev/");
    expect(getAddProjectInitialQuery("/tmp")).toBe("/tmp/");
  });

  test("a pasted shell-quoted or escaped path replaces the box", () => {
    expect(resolvePastedPath("~/", "~/'/Users/a/My Folder'")).toBe("/Users/a/My Folder");
    expect(resolvePastedPath("~/", "~//Users/a\\ b")).toBe("/Users/a b");
    expect(resolvePastedPath("~/", "~/pr")).toBe("~/pr");
    expect(resolvePastedPath("~/p", "~/pr")).toBe("~/pr");
  });

  test("a picked folder whose name ends in whitespace cannot be kept", () => {
    expect(isUnrepresentablePickedProjectPath("/srv/demo /", "MacIntel")).toBe(true);
    expect(isUnrepresentablePickedProjectPath("/srv/demo", "MacIntel")).toBe(false);
    expect(isUnrepresentablePickedProjectPath("C:\\demo ", "Win32")).toBe(false);
  });

  test("titles and shown paths", () => {
    expect(inferProjectTitleFromPath("/Users/a/demo/")).toBe("demo");
    expect(tildePath("/Users/a/projects/x", "/Users/a")).toBe("~/projects/x");
    expect(tildePath("/Users/ab", "/Users/a")).toBe("/Users/ab");
    expect(tildePath("/Users/a", "/Users/a")).toBe("~");
  });
});

describe("folders", () => {
  test("matches rank exact, prefix, word boundary, substring, then fuzzy; dot folders stay hidden", () => {
    const listed = entries(".git", "app", "my-app", "apple", "Application", "zapp");
    const { visibleEntries, exactEntry } = filterFilesystemBrowseEntries(listed, "app");
    expect(names(visibleEntries)).toEqual(["app", "apple", "Application", "my-app", "zapp"]);
    expect(exactEntry?.name).toBe("app");
    expect(names(filterFilesystemBrowseEntries(listed, "").visibleEntries)).toEqual([
      "app",
      "my-app",
      "apple",
      "Application",
      "zapp",
    ]);
    expect(names(filterFilesystemBrowseEntries(listed, ".g").visibleEntries)).toEqual([".git"]);
  });

  test("a name Finder stored decomposed matches the composed text typed", () => {
    const decomposed = entries("cafe\u0301");
    const { visibleEntries, exactEntry } = filterFilesystemBrowseEntries(decomposed, "caf\u00e9");
    expect(names(visibleEntries)).toEqual(["cafe\u0301"]);
    expect(exactEntry?.name).toBe("cafe\u0301");
  });

  test("Tab enters a single match and extends several to their shared prefix", () => {
    expect(getFilesystemBrowseTabCompletion(entries("projects"), "pro")).toEqual({
      name: "projects",
      isComplete: true,
    });
    expect(getFilesystemBrowseTabCompletion(entries("project-a", "project-b", "other"), "pro")).toEqual({
      name: "project-",
      isComplete: false,
    });
    expect(getFilesystemBrowseTabCompletion(entries("abc", "abd"), "ab")).toBeNull();
    expect(getFilesystemBrowseTabCompletion(entries("other"), "x")).toBeNull();
  });

  test("Tab never cuts a joined emoji in half", () => {
    const family = ["\u{1F468}\u200D\u{1F469}\u200D\u{1F467}x", "\u{1F468}\u200D\u{1F469}\u200D\u{1F466}y"];
    expect(getFilesystemBrowseTabCompletion(entries(...family), "")).toBeNull();
  });

  test("folders sort in reading order with numbers by value", () => {
    expect(names(sortBrowseEntries(entries("v10", "v2", "a")))).toEqual(["a", "v2", "v10"]);
  });

  test("the clone folder stays listed while its own name is typed", () => {
    const listed = entries("demo", "docs");
    const pinned = filterPinnedBrowseEntries({
      browseEntries: listed,
      filterQuery: "demo",
      pinnedDirectoryName: "demo",
      caseSensitive: true,
    });
    expect(names(pinned.visibleEntries)).toEqual(["demo", "docs"]);
    expect(pinned.exactEntry?.name).toBe("demo");
  });
});

describe("clone URLs", () => {
  test("owner/repo is GitHub's, a GitHub page is its repository, anything else is kept", () => {
    expect(normalizePastedCloneUrl("octo/demo")).toBe("https://github.com/octo/demo.git");
    expect(normalizePastedCloneUrl(" octo/demo.git ")).toBe("https://github.com/octo/demo.git");
    expect(normalizePastedCloneUrl("https://github.com/octo/demo/tree/main/src")).toBe("https://github.com/octo/demo");
    expect(normalizePastedCloneUrl("git@github.com:octo/demo.git")).toBe("git@github.com:octo/demo.git");
    expect(normalizePastedCloneUrl("file:///tmp/fixtures/demo.git")).toBe("file:///tmp/fixtures/demo.git");
  });

  test("the clone folder is the repository's name", () => {
    expect(getCloneDirectoryName("https://github.com/octo/demo.git")).toBe("demo");
    expect(getCloneDirectoryName("git@github.com:octo/demo.git")).toBe("demo");
    expect(getCloneDirectoryName("file:///tmp/fixtures/demo.git")).toBe("demo");
    expect(getCloneDirectoryName("/tmp/fixtures/demo.git")).toBe("demo");
    expect(getCloneDirectoryName("https://github.com")).toBe("");
    expect(getCloneDirectoryName("https://example.com:8443")).toBe("");
  });

  test("entering a folder keeps the clone folder at the end, without repo/repo", () => {
    expect(getCloneDestinationPath("~/", "demo")).toBe("~/demo");
    const browse = { browseDirectoryPath: "~/", cloneDirectoryName: "demo", caseSensitive: true };
    expect(getCloneDestinationBrowsePath({ ...browse, selectedDirectoryName: "code" })).toBe("~/code/demo");
    expect(getCloneDestinationBrowsePath({ ...browse, selectedDirectoryName: "demo" })).toBe("~/demo/");
    const picked = { cloneDirectoryName: "demo", caseSensitive: true };
    expect(getCloneDestinationForPickedFolder({ ...picked, pickedPath: "/Users/a/demo" })).toBe("/Users/a/demo/");
    expect(getCloneDestinationForPickedFolder({ ...picked, pickedPath: "/Users/a/code" })).toBe("/Users/a/code/demo");
  });

  test("owner/ alone asks for the repository name", () => {
    expect(githubIncompleteOwnerRepositoryMessage("github", "octo/")).toBe("Enter the full owner/repository name.");
    expect(githubIncompleteOwnerRepositoryMessage("github", "octo/demo")).toBeNull();
    expect(githubIncompleteOwnerRepositoryMessage("url", "octo/")).toBeNull();
  });
});

describe("new projects", () => {
  test("folder names fold accents, keep letters and digits, and avoid reserved names", () => {
    expect(newProjectFolderName("My App!")).toBe("my-app");
    expect(newProjectFolderName("Zażółć gęślą jaźń")).toBe("zazolc-gesla-jazn");
    expect(newProjectFolderName("!!!")).toBe("project");
    expect(newProjectFolderName("日本語")).toBe("project");
    expect(newProjectFolderName("CON")).toBe("con-project");
    expect(newProjectFolderName("a".repeat(70))).toBe("a".repeat(64));
  });

  test("the preview names the folder the app will try first", () => {
    expect(getNewProjectPathPreview("/Users/a/.agents/app/projects", "My App")).toBe(
      "/Users/a/.agents/app/projects/my-app",
    );
  });
});

describe("clone progress", () => {
  test("stage, percent and git's detail, unless git went quiet", () => {
    const running = { stage: "receiving", percent: 42, detail: "1.2 MiB | 600 KiB/s", stalled: false } as const;
    expect(cloneProgressSummary(running)).toBe("Receiving objects · 42% · 1.2 MiB | 600 KiB/s");
    expect(cloneProgressSummary({ ...running, stalled: true })).toBe("Receiving objects · 42% · Stalled");
    expect(cloneProgressSummary({ stage: "connecting", percent: null, detail: null, stalled: false })).toBe(
      "Connecting",
    );
  });

  test("a clone is named after its repository, else its folder", () => {
    expect(cloneDisplayName({ repository: null, path: "/tmp/x/demo" })).toBe("demo");
    expect(cloneDisplayName({ repository: "octo/demo", path: "/tmp/x/demo" })).toBe("octo/demo");
  });

  test("a session waits for its clone", () => {
    expect(cloneSendBlockReason({ phase: "running" })).toBe("Cloning repository");
    expect(cloneSendBlockReason({ phase: "failed" })).toBe("Repository not cloned");
    expect(cloneSendBlockReason({ phase: "cancelled" })).toBe("Repository not cloned");
    expect(cloneSendBlockReason({ phase: "done" })).toBeNull();
    expect(cloneSendBlockReason(null)).toBeNull();
  });
});

describe("sources", () => {
  test("GitHub is off until gh is ready, with the reason as its hint", () => {
    const unknown = sourceItems(null);
    expect(unknown.map((item) => item.title)).toEqual(["New project", "Local folder", "Git URL", "GitHub repository"]);
    expect(unknown[3]).toMatchObject({
      disabled: true,
      hint: "Provider status unavailable. Open Source Control settings and rescan.",
    });
    expect(sourceItems({ ready: true, hint: null })[3]).toMatchObject({ disabled: false, hint: null });
    expect(sourceItems({ ready: false, hint: "Run `gh auth login` to authenticate GitHub CLI." })[3]?.hint).toBe(
      "Run `gh auth login` to authenticate GitHub CLI.",
    );
  });

  test("typing filters rows by title and keywords, every word must match", () => {
    const items = sourceItems({ ready: true, hint: null });
    const titles = (query: string) => filterSourceItems(items, query).map((item) => item.id);
    expect(titles("")).toEqual(["new", "folder", "url", "github"]);
    expect(titles("clone")).toEqual(["url", "github"]);
    expect(titles("local")).toEqual(["folder"]);
    expect(titles("git init")).toEqual(["new"]);
    expect(titles("zzz")).toEqual([]);
  });

  test("arrows skip disabled rows and wrap", () => {
    const rows = [{}, {}, {}, { disabled: true }];
    expect(moveHighlight(rows, null, 1)).toBe(0);
    expect(moveHighlight(rows, 0, 1)).toBe(1);
    expect(moveHighlight(rows, 2, 1)).toBe(0);
    expect(moveHighlight(rows, 0, -1)).toBe(2);
    expect(moveHighlight(rows, null, -1)).toBe(2);
    expect(moveHighlight([{ disabled: true }], null, 1)).toBeNull();
  });

  test("the footer names the platform's file manager", () => {
    expect(fileManagerName("MacIntel")).toBe("Finder");
    expect(fileManagerName("Win32")).toBe("Explorer");
    expect(fileManagerName("Linux x86_64")).toBe("Files");
  });
});

test("ghq keeps the host and all groups, omits credentials and falls back for local and unsafe names", () => {
  for (const remote of [
    "git@host.test:team/sub/repo.git",
    "ssh://git@host.test:222/team/sub/repo.git",
    "https://host.test/team/sub/repo.git?q=1",
  ]) {
    expect(getCloneDirectoryPath(remote, true)).toBe("host.test/team/sub/repo");
    expect(getCloneDirectoryPath(remote, false)).toBe("repo");
  }
  for (const remote of [
    "file:///tmp/repo.git",
    "https://host.test/%2e%2e/repo",
    "https://host.test/CON/repo",
    "https://host.test/team%5Cdir/repo",
  ])
    expect(getCloneDirectoryPath(remote, true)).toBe("repo");
});

test("PRJ-01: WSL picker starts in the default installed distro and preserves the UNC root", () => {
  const distros = [
    { name: "Debian", default: false },
    { name: "Ubuntu-24.04", default: true },
  ];
  expect(wslPickerRoot("linux", distros)).toBeNull();
  expect(wslPickerRoot("windows", [])).toBeNull();
  expect(wslPickerRoot("windows", [{ name: "../outside", default: true }])).toBeNull();
  const root = wslPickerRoot("windows", distros);
  expect(root).toBe("\\\\wsl.localhost\\Ubuntu-24.04\\");
  expect(resolveProjectPathForDispatch(root + "home\\dev\\repo", null, "windows")).toBe(root + "home\\dev\\repo");
});

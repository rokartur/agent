// Add project's palette, rendered to a string, and the rules behind its submit button and footer: what each flow labels
// and turns off, what a source that needs setup shows, and the summaries above a new project and a clone.
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, test } from "vitest";
import {
  footerActionLabel,
  inputEndPadding,
  NewProjectSummary,
  PaletteFooter,
  PaletteRow,
  RemoteRepositorySummary,
  SubmitButton,
  submitButtonFor,
  type Flow,
  type Row,
} from "./add-project.tsx";
import { sourceItems, type SourceId } from "./project-sources-model";

const noop = () => {};
const html = (node: Parameters<typeof renderToStaticMarkup>[0]) => renderToStaticMarkup(node);
const decode = (markup: string) =>
  markup
    .replace(/&lt;/g, "<")
    .replace(/&gt;/g, ">")
    .replace(/&quot;/g, '"')
    .replace(/&#x27;/g, "'")
    .replace(/&amp;/g, "&");
/** What the user reads: the markup without tags, its whitespace folded. */
const text = (markup: string) =>
  decode(markup.replace(/<[^>]+>/g, " "))
    .replace(/\s+/g, " ")
    .trim();

const ROOT = "/tmp/ade-t3-6517-add-project-unit";
const SOURCES: Flow = { kind: "sources" };
const FOLDER: Flow = { kind: "folder" };
const NEW: Flow = { kind: "new" };
const GITHUB: Flow = { kind: "repository", source: "github" };
const GIT_URL: Flow = { kind: "repository", source: "url" };
const CONFIRM: Flow = {
  kind: "confirm",
  source: "github",
  remoteUrl: "https://github.com/octo/demo.git",
  repository: "octo/demo",
  title: "octo/demo",
  address: "https://github.com/octo/demo.git",
  directoryName: "demo",
};

describe("the submit button", () => {
  const base = {
    creating: false,
    working: false,
    cloning: false,
    isBrowsing: true,
    willCreatePath: false,
    canSubmit: true,
    relativeNeedsProject: false,
    shortcut: "Enter",
  };
  const button = (flow: Flow, patch: Partial<typeof base> = {}) => submitButtonFor({ ...base, ...patch, flow });

  test("the sources list has none, and neither has a typed text that is not a path", () => {
    expect(button(SOURCES)).toBeNull();
    expect(button(FOLDER, { isBrowsing: false })).toBeNull();
    expect(button(CONFIRM, { isBrowsing: false })).toBeNull();
  });

  test("a folder is added as it is, or created first when nothing by that name is there", () => {
    expect(button(FOLDER)).toEqual({ label: "Add", tooltip: "Add (Enter)", shortcut: "Enter", disabled: false });
    expect(button(FOLDER, { willCreatePath: true })).toMatchObject({
      label: "Create & Add",
      tooltip: "Create & Add (Enter)",
    });
    // A highlighted folder takes Enter, so the typed path needs the modifier.
    expect(button(FOLDER, { shortcut: "⌘ Enter" })).toMatchObject({ tooltip: "Add (⌘ Enter)", shortcut: "⌘ Enter" });
  });

  test("a relative path without an active project cannot be added", () => {
    expect(button(FOLDER, { relativeNeedsProject: true })?.disabled).toBe(true);
    expect(button(CONFIRM, { relativeNeedsProject: true })?.disabled).toBe(true);
  });

  test("a clone destination clones, creates its folder first, and says Cloning while the clone starts", () => {
    expect(button(CONFIRM)).toMatchObject({ label: "Clone", tooltip: "Clone (Enter)", disabled: false });
    expect(button(CONFIRM, { willCreatePath: true })).toMatchObject({
      label: "Create & Clone",
      tooltip: "Create & Clone (Enter)",
    });
    expect(button(CONFIRM, { cloning: true })).toMatchObject({ label: "Cloning", disabled: true });
    // Adding a folder is not held up by a clone that starts elsewhere.
    expect(button(FOLDER, { cloning: true })).toMatchObject({ label: "Add", disabled: false });
  });

  test("a new project needs a name, and says Creating while it is made", () => {
    expect(button(NEW)).toEqual({ label: "Create", tooltip: "Create (Enter)", shortcut: "Enter", disabled: false });
    expect(button(NEW, { canSubmit: false })?.disabled).toBe(true);
    expect(button(NEW, { creating: true, canSubmit: false })).toMatchObject({ label: "Creating", disabled: true });
    expect(button(NEW, { shortcut: "Ctrl Enter" })?.tooltip).toBe("Create (Ctrl Enter)");
  });

  test("a GitHub repository is looked up, a Git URL continued, and both say Working meanwhile", () => {
    expect(button(GITHUB)).toEqual({ label: "Lookup", tooltip: "Lookup (Enter)", shortcut: "Enter", disabled: false });
    expect(button(GIT_URL)).toMatchObject({ label: "Continue", tooltip: "Continue (Enter)" });
    expect(button(GITHUB, { working: true, canSubmit: false })).toMatchObject({ label: "Working", disabled: true });
    expect(button(GIT_URL, { canSubmit: false })?.disabled).toBe(true);
    // No row can take Enter here, so the button keeps it.
    expect(button(GITHUB, { shortcut: "⌘ Enter" })?.shortcut).toBe("Enter");
  });
});

describe("room at the input's end", () => {
  const padding = (flow: Flow, patch: Partial<Omit<Parameters<typeof inputEndPadding>[0], "flow">> = {}) =>
    inputEndPadding({
      flow,
      hasHighlightedNewProjectItem: false,
      isBrowsing: true,
      willCreatePath: false,
      hasHighlightedBrowseItem: false,
      ...patch,
    });

  test("is as wide as the longest label the button can show", () => {
    expect(padding(SOURCES)).toBeUndefined();
    expect(padding(FOLDER, { isBrowsing: false })).toBeUndefined();
    expect(padding(NEW)).toBe("ap-pad-32");
    expect(padding(NEW, { hasHighlightedNewProjectItem: true })).toBe("ap-pad-38");
    expect(padding(GITHUB)).toBe("ap-pad-32");
    expect(padding(GIT_URL)).toBe("ap-pad-32");
    expect(padding(FOLDER)).toBe("ap-pad-24");
    expect(padding(FOLDER, { hasHighlightedBrowseItem: true })).toBe("ap-pad-30");
    expect(padding(FOLDER, { willCreatePath: true })).toBe("ap-pad-38");
    expect(padding(CONFIRM, { willCreatePath: true })).toBe("ap-pad-38");
  });
});

describe("the footer", () => {
  const label = (flow: Flow, patch: Partial<Omit<Parameters<typeof footerActionLabel>[0], "flow">> = {}) =>
    footerActionLabel({
      flow,
      highlighted: false,
      canSubmitBrowsePath: false,
      hasHighlightedBrowseItem: false,
      ...patch,
    });

  test("names what Enter does in each flow, and leaves it to the submit button when that adds the typed path", () => {
    expect(label(SOURCES)).toBe("Select");
    expect(label(NEW)).toBe("Create");
    expect(label(NEW, { highlighted: true })).toBe("Select");
    expect(label(GITHUB)).toBe("Lookup");
    expect(label(GIT_URL)).toBe("Continue");
    expect(label(FOLDER, { canSubmitBrowsePath: true })).toBeUndefined();
    const onFolder = { canSubmitBrowsePath: true, highlighted: true, hasHighlightedBrowseItem: true };
    expect(label(FOLDER, onFolder)).toBe("Select");
    expect(label(FOLDER)).toBe("Select");
    expect(label(CONFIRM, { canSubmitBrowsePath: true })).toBeUndefined();
  });

  test("reads Navigate, the action, Backspace Back and Esc Back, in that order", () => {
    const markup = html(<PaletteFooter actionLabel="Select" />);
    expect(text(markup)).toBe("Navigate Enter Select Backspace Back Esc Back");
    expect(markup).toContain('aria-label="Arrow Up"');
    expect(markup).toContain('aria-label="Arrow Down"');
    expect(text(html(<PaletteFooter actionLabel={undefined} />))).toBe("Navigate Backspace Back Esc Back");
  });

  test("ends with the file manager's action", () => {
    const finder = <button type="button">Open in Finder</button>;
    const markup = html(<PaletteFooter actionLabel="Lookup" trailing={finder} />);
    expect(text(markup)).toBe("Navigate Enter Lookup Backspace Back Esc Back Open in Finder");
  });
});

describe("rows", () => {
  const items = sourceItems({ ready: false, hint: "Sign in to GitHub with gh auth login, then rescan." });
  const source = (id: SourceId, list = items): Row => {
    const item = list.find((candidate) => candidate.id === id)!;
    return { key: `source:${id}`, kind: "source", item, disabled: item.disabled };
  };
  const row = (value: Row, props: Partial<Parameters<typeof PaletteRow>[0]> = {}) =>
    html(<PaletteRow id="row" row={value} highlighted={false} onHover={noop} onActivate={noop} {...props} />);

  test("a source reads its title, then its description on the same line", () => {
    const markup = row(source("folder"));
    expect(text(markup)).toBe("Local folder Browse a folder on disk");
    expect(markup).toContain('role="option"');
    expect(markup).toContain('aria-selected="false"');
    expect(markup).not.toContain("ap-row-tall");
    expect(markup).not.toContain("data-disabled");
    expect(text(row(source("new")))).toBe("New project Start a new Git repository from a name");
    expect(text(row(source("url")))).toBe("Git URL Clone from a remote URL");
  });

  test("GitHub without a signed-in gh is off, taller, and offers Setup Required with the reason", () => {
    const markup = row(source("github"));
    expect(markup).toContain('aria-disabled="true"');
    expect(markup).toContain("data-disabled");
    expect(markup).toContain("ap-row-tall");
    expect(text(markup).startsWith("GitHub repository Clone GitHub owner/repo Setup Required")).toBe(true);
    expect(decode(markup)).toContain('aria-label="Setup Required: Sign in to GitHub with gh auth login, then rescan."');
  });

  test("GitHub shows no Setup Required while its status loads", () => {
    const markup = row(source("github"), { loadingGithub: true });
    expect(text(markup)).toBe("GitHub repository Clone GitHub owner/repo");
    expect(markup).not.toContain("ap-setup");
  });

  test("a signed-in GitHub is an ordinary source", () => {
    const markup = row(source("github", sourceItems({ ready: true, hint: null })));
    expect(text(markup)).toBe("GitHub repository Clone GitHub owner/repo");
    expect(markup).not.toContain("aria-disabled");
    expect(markup).not.toContain("ap-row-tall");
  });

  test("a status that could not be read says so in the Setup Required tooltip", () => {
    const markup = row(source("github", sourceItems(null)));
    expect(decode(markup)).toContain("Provider status unavailable. Open Source Control settings and rescan.");
  });

  test("the highlighted row is the selected option", () => {
    const markup = row(source("new"), { highlighted: true });
    expect(markup).toContain('aria-selected="true"');
    expect(markup).toContain("data-highlighted");
  });

  test("New project's own row leads back to adding an existing project", () => {
    const markup = row({ key: "new-project:existing", kind: "existing", disabled: false });
    expect(text(markup)).toBe("Add existing project Open a folder or clone a repository");
    expect(markup).toContain("ap-row-chevron");
  });

  test("folders and the parent row, with a spinner on a folder that loads", () => {
    expect(text(row({ key: "browse:up", kind: "up", disabled: false }))).toBe("..");
    const entry = { name: "demo", full_path: `${ROOT}/demo` };
    const folder: Row = { key: `browse:${entry.full_path}`, kind: "folder", entry, disabled: false };
    expect(text(row(folder))).toBe("demo");
    expect(row(folder)).not.toContain("ap-spin");
    const loading = row(folder, { pending: true });
    expect(loading).toContain("ap-spin");
    expect(loading).toContain('aria-busy="true"');
  });
});

describe("summaries", () => {
  test("New project says where projects go until a name is typed, then the folder it creates", () => {
    const root = `${ROOT}/projects`;
    const empty = html(<NewProjectSummary name="" pathPreview={root} projectsRoot={root} />);
    expect(text(empty)).toBe(`New project Goes in ${root}`);
    const named = html(<NewProjectSummary name="Demo" pathPreview={`${root}/Demo`} projectsRoot={root} />);
    expect(text(named)).toBe(`Demo Creates ${root}/Demo`);
  });

  test("a clone names the repository it brings in and where it comes from", () => {
    const markup = html(
      <RemoteRepositorySummary source="github" title="octo/demo" description="https://github.com/octo/demo.git" />,
    );
    expect(text(markup)).toBe("Repository octo/demo https://github.com/octo/demo.git");
  });
});

describe("SubmitButton", () => {
  test("names its action and shortcut, and turns off", () => {
    const props = { id: "submit", label: "Create & Add", tooltip: "Create & Add (Enter)", shortcut: "Enter" };
    const on = html(<SubmitButton {...props} disabled={false} onSubmit={noop} />);
    expect(decode(on)).toContain('aria-label="Create & Add (Enter)"');
    expect(text(on).startsWith("Create & Add Enter")).toBe(true);
    expect(on).not.toMatch(/<button[^>]*\sdisabled=""/);
    expect(html(<SubmitButton {...props} disabled onSubmit={noop} />)).toMatch(/<button[^>]*\sdisabled=""/);
  });
});

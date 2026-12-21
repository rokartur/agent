// The project script editor's views, rendered to a string: what each state tells the user and which controls it
// offers or withholds. The containers that call the backend are exercised by e2e/project-settings.e2e.ts.
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, test } from "vitest";
import contract from "../../tauri/src/project_settings/contract.json";
import { emptyForm, type Preview, type ScriptView, type Snapshot } from "./project-settings-model";
import { LayoutView, ReviewView, ScriptForm, ScriptList, SourcesView } from "./project-settings-views";

const noop = () => {};
/** Controls the user cannot press; a `data-disabled` mark beside the attribute is the same control. */
const disabledCount = (markup: string) => (markup.match(/\sdisabled=""/g) ?? []).length;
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

const script = (over: Partial<ScriptView> = {}): ScriptView => ({
  ...(contract.snapshot.scripts[0] as ScriptView),
  ...over,
});
const snapshot = (over: Partial<Snapshot> = {}): Snapshot => ({ ...(contract.snapshot as Snapshot), ...over });
const preview = (over: Partial<Preview> = {}): Preview => ({ ...(contract.preview as Preview), ...over });

describe("the list of actions", () => {
  const list = (over: Partial<Parameters<typeof ScriptList>[0]> = {}) =>
    html(
      <ScriptList
        scripts={[script()]}
        blocked={null}
        full={false}
        busy={false}
        onAdd={noop}
        onEdit={noop}
        onDelete={noop}
        {...over}
      />,
    );

  test("each action shows its name, its command, where it lives and what it runs on", () => {
    const shown = text(list({ scripts: [script({ run_on_settle: true, run_on_worktree_create: true })] }));
    expect(shown).toContain("Clean");
    expect(shown).toContain("rm -rf dist");
    expect(shown).toContain("t3.json");
    expect(shown).toContain("on settle");
    expect(shown).toContain("on worktree creation");
  });

  test("a script that runs by itself and was never approved says it will not run", () => {
    expect(
      text(list({ scripts: [script({ run_on_settle: true, approval: { approved: false, of: "command" } })] })),
    ).toContain("not approved yet");
    expect(
      text(list({ scripts: [script({ run_on_settle: true, approval: { approved: true, of: "command" } })] })),
    ).not.toContain("not approved");
    expect(text(list({ scripts: [script({ approval: null })] }))).not.toContain("approved");
  });

  test("an empty project explains what an action is and still offers to add one", () => {
    const shown = list({ scripts: [] });
    expect(text(shown)).toContain("no actions yet");
    expect(shown).toContain("Add action");
    expect(shown).not.toContain("Edit ");
  });

  test("a file that cannot be written, or fifty actions, turn every change off and say why", () => {
    const blocked = list({
      blocked: "t3.json is not valid JSON (x). Agent left it unchanged; fix it by hand, then reload.",
    });
    expect(text(blocked)).toContain("not valid JSON");
    expect(disabledCount(blocked)).toBe(3);
    const full = list({ full: true });
    expect(text(full)).toContain("at most 50");
    expect(disabledCount(full)).toBe(1);
  });

  test("a busy list offers nothing to press", () => {
    expect(disabledCount(list({ busy: true }))).toBe(3);
  });
});

describe("the form", () => {
  const form = (over: Partial<Parameters<typeof ScriptForm>[0]> = {}) =>
    html(
      <ScriptForm
        form={{ ...emptyForm(), name: "Dev", command: "bun dev" }}
        editing={null}
        mode={{ kind: "add" }}
        problem={null}
        busy={false}
        onChange={noop}
        onReview={noop}
        onCancel={noop}
        {...over}
      />,
    );

  test("a new action offers every option and a button that reviews, not one that saves", () => {
    const shown = text(form());
    for (const label of [
      "Name",
      "Command",
      "Preview URL (optional)",
      "Run automatically on worktree creation",
      "Wait for it to finish before the agent starts",
      "Stop this action when the session settles",
    ]) {
      expect(shown).toContain(label);
    }
    expect(shown).toContain("Review new action");
    expect(shown).not.toContain("Save");
  });

  test("waiting needs a create script, and opening the preview needs an address", () => {
    const markup = form();
    const disabled = (label: string) =>
      new RegExp(`<[^>]*disabled=""[^>]*aria-label="${label}"|<[^>]*aria-label="${label}"[^>]*disabled=""`).test(
        markup,
      );
    expect(disabled("Wait for it to finish before the agent starts")).toBe(true);
    expect(disabled("Open preview automatically when this action runs")).toBe(true);
    const ready = form({
      form: { ...emptyForm(), name: "Dev", command: "x", runOnWorktreeCreate: true, previewUrl: "http://a.test" },
    });
    expect(new RegExp(`aria-label="Wait for it to finish before the agent starts"[^>]*disabled=""`).test(ready)).toBe(
      false,
    );
    expect(
      new RegExp(`aria-label="Open preview automatically when this action runs"[^>]*disabled=""`).test(ready),
    ).toBe(false);
  });

  test("an action of agent.json offers a name and a command and says where the rest lives", () => {
    const basic = script({ source: "agent.json", fields: "basic", id: "dev", name: "Dev" });
    const markup = form({ editing: basic, mode: { kind: "update", id: "dev" } });
    expect(text(markup)).toContain("holds a name and a command only");
    expect(text(markup)).toContain("Review changes");
    expect(markup).toContain('disabled=""');
    expect(text(markup)).toContain("script.dev.run");
  });

  test("a problem is shown beside the field it is about", () => {
    const named = form({ problem: { field: "name", message: "A name is required." } });
    expect(text(named)).toContain("A name is required.");
    const general = form({
      problem: { field: "form", message: "A project holds at most 50 actions; delete one first." },
    });
    expect(general).toContain('role="alert"');
  });

  test("a script that runs by itself is told, before it is saved, that saving does not run or approve it", () => {
    expect(text(form({ form: { ...emptyForm(), name: "a", command: "b", runOnSettle: true } }))).toContain(
      "does not run this action and does not approve it",
    );
    expect(text(form())).not.toContain("does not approve it");
  });

  test("a form that is checking cannot be submitted twice", () => {
    const busy = form({ busy: true });
    expect(text(busy)).toContain("Checking…");
    expect(busy).toContain('disabled=""');
  });
});

describe("the review", () => {
  const review = (over: Partial<Preview> = {}, props: Partial<Parameters<typeof ReviewView>[0]> = {}) =>
    html(
      <ReviewView
        preview={preview(over)}
        mode={{ kind: "update", id: "clean" }}
        name="Clean"
        busy={false}
        onBack={noop}
        onConfirm={noop}
        {...props}
      />,
    );

  test("it shows the file, the changed lines with a word a screen reader hears, and says nothing is written yet", () => {
    const markup = review({
      needs_acknowledgement: false,
      diff: [
        { kind: "same", text: "{" },
        { kind: "remove", text: '  "a": 1' },
        { kind: "add", text: '  "a": 2' },
      ],
    });
    const shown = text(markup);
    expect(shown).toContain("This changes t3.json");
    expect(shown).toContain("Nothing is written until you confirm");
    expect(shown).toContain("removed:");
    expect(shown).toContain("added:");
    expect(markup).toContain('aria-label="Changes to t3.json"');
    expect(shown).toContain("Save changes");
  });

  test("a deletion names the action and offers a destructive confirm", () => {
    const markup = review({}, { mode: { kind: "delete", id: "clean" } });
    expect(text(markup)).toContain("Delete “Clean”?");
    expect(text(markup)).toContain("Delete action");
    expect(text(markup)).toContain("Cancel");
  });

  test("effects are listed worst first with a level a reader can name", () => {
    const shown = text(
      review({
        needs_acknowledgement: false,
        effects: [
          { level: "info", text: "Runs when a new worktree is created." },
          { level: "danger", text: "Removes Clean from t3.json." },
          { level: "warning", text: "The id changes from a to b." },
        ],
      }),
    );
    expect(shown.indexOf("Danger")).toBeLessThan(shown.indexOf("Warning"));
    expect(shown.indexOf("Warning")).toBeLessThan(shown.indexOf("Note"));
  });

  test("a new file says it creates it, and an unchanged review has nothing to confirm", () => {
    expect(text(review({ creates_file: true, needs_acknowledgement: false }, { mode: { kind: "add" } }))).toContain(
      "This creates t3.json",
    );
    expect(text(review({ creates_file: true, needs_acknowledgement: false }, { mode: { kind: "add" } }))).toContain(
      "Create t3.json and save",
    );
    const same = review({ unchanged: true, needs_acknowledgement: false, diff: [] });
    expect(text(same)).toContain("Nothing differs");
    expect(same).toContain('disabled=""');
  });

  test("while it saves, the confirm cannot be pressed again", () => {
    const busy = review({ needs_acknowledgement: false }, { busy: true });
    expect(text(busy)).toContain("Saving…");
    expect(disabledCount(busy)).toBe(2);
  });
});

describe("the files and the layout", () => {
  test("a file Agent cannot read says why and is marked, the others say how many actions they hold", () => {
    const markup = text(
      html(
        <SourcesView
          snapshot={snapshot({
            sources: [
              {
                file: "t3.json",
                path: "/p/t3.json",
                state: "broken",
                detail: "t3.json is not valid JSON (x). Agent left it unchanged; fix it by hand, then reload.",
                scripts: 0,
                reformats: false,
              },
              { file: "agent.json", path: "/p/agent.json", state: "ok", detail: null, scripts: 2, reformats: false },
            ],
            warnings: ['The action "x" has no command and is left out.'],
          })}
        />,
      ),
    );
    expect(markup).toContain("broken");
    expect(markup).toContain("not valid JSON");
    expect(markup).toContain("2 actions");
    expect(markup).toContain("has no command and is left out");
    expect(markup).toContain("The actions come from the main checkout");
  });

  test("a session without a project says its actions live in its own folder", () => {
    expect(text(html(<SourcesView snapshot={snapshot({ kind: "scratch", folder: "/h/scratch/s1" })} />))).toContain(
      "no project",
    );
  });

  test("the layout shows the setup text with where it comes from and whether it is approved, and the worktree defaults", () => {
    const shown = text(html(<LayoutView snapshot={snapshot()} />));
    expect(shown).toContain("Setup script from agent.json");
    expect(shown).toContain("not approved");
    expect(shown).toContain("make");
    expect(shown).toContain("Cleanup script: none.");
    expect(shown).toContain("ade/");
    expect(shown).toContain("the current branch");
  });

  test("a layout that could not be read says why", () => {
    const markup = html(
      <LayoutView snapshot={snapshot({ layout_error: "t3.json: expected value", setup: null, worktree: null })} />,
    );
    expect(markup).toContain('role="alert"');
    expect(text(markup)).toContain("t3.json: expected value");
  });
});

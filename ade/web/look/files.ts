// The Files tab over one folder with a file of every kind it shows.
import { execFileSync } from "node:child_process";
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { epub, letter, makeDocument, slides, workbook } from "../e2e/document-fixture";
import { sample } from "../e2e/pdf-fixture";
import { seedIndex } from "../e2e/app";
import { RICH, type Scene, session } from "./scenes";

const MARK = `<svg xmlns="http://www.w3.org/2000/svg" width="180" height="120"><rect width="180" height="120" rx="12" fill="#2060a0"/><circle cx="90" cy="60" r="36" fill="#f5c542"/></svg>`;
const NOTEBOOK = {
  nbformat: 4,
  nbformat_minor: 5,
  metadata: { language_info: { name: "python" } },
  cells: [
    { cell_type: "markdown", metadata: {}, source: ["## Counting\n", "How many there are."] },
    {
      cell_type: "code",
      metadata: {},
      execution_count: 3,
      source: ["total = sum(range(4))\n", "print(total)"],
      outputs: [{ output_type: "stream", name: "stdout", text: ["6\n"] }],
    },
  ],
};

async function folder(home: string) {
  const cwd = join(home, "work", "kinds");
  mkdirSync(join(cwd, "src"), { recursive: true });
  const write = (name: string, value: string | Uint8Array) => writeFileSync(join(cwd, name), value);
  write("README.md", RICH);
  write(
    "src/main.ts",
    "export const answer = 41;\n\n// A line that is long enough to go on under the edge of a narrow panel, or to wrap there.\nexport function main() {\n  return answer;\n}\n",
  );
  write(
    "bytes.bin",
    Uint8Array.from({ length: 700 }, (_, at) => (at * 7) % 256),
  );
  write("chart.mmd", "flowchart LR\n  A[Read] --> B{Known?}\n  B -->|yes| C[Show]\n  B -->|no| D[Ask]\n");
  write("mark.svg", MARK);
  write("notes.ipynb", JSON.stringify(NOTEBOOK));
  write("paper.pdf", sample(3));
  write(
    "table.csv",
    [
      "id,name,note",
      ...Array.from({ length: 200 }, (_, at) => `${at + 1},Name ${at + 1},"said ""hi"" ${at + 1}"`),
    ].join("\n"),
  );
  write(
    "big.log",
    Array.from(
      { length: 120_000 },
      (_, at) => `${String(at).padStart(7, "0")} INFO ${at % 1000 === 0 ? "needle " : ""}${"x".repeat(30)}`,
    ).join("\n") + "\n",
  );
  write("letter.docx", await makeDocument(letter));
  write("sheet.xlsx", await makeDocument(workbook(60)));
  write("talk.pptx", await makeDocument(slides));
  write("book.epub", await makeDocument(epub));
  write("some.zip", await makeDocument({ "inside/note.txt": "hello", "inside/mark.svg": MARK, "read.md": "# Read" }));
  write("locked.zip", await makeDocument({ "note.txt": "hello" }, "secret"));
  execFileSync("sqlite3", [
    join(cwd, "shop.db"),
    "CREATE TABLE orders (id INTEGER PRIMARY KEY, note TEXT, photo BLOB); WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 53) INSERT INTO orders SELECT i, 'Example ' || i, zeroblob(i) FROM n; CREATE TABLE stock (item INTEGER, amount INTEGER);",
  ]);
  const git = (...args: string[]) =>
    execFileSync("git", ["-C", cwd, "-c", "user.name=T", "-c", "user.email=t@t.t", ...args], { stdio: "ignore" });
  git("init", "-b", "main");
  git("add", ".");
  git("commit", "-m", "Start");
  write(
    "src/main.ts",
    "export const answer = 42;\n\n// A line that is long enough to go on under the edge of a narrow panel, or to wrap there.\nexport function main() {\n  return answer;\n}\n",
  );
  write("src/new.ts", "export {};\n");
  seedIndex(home, [session(cwd, "t1", "Every kind of file", 1)]);
}

/**
 * The tab after these presses: a row of the tree by its name, any other control as `role:name`. `at:x,y` is a click there,
 * `word:x,y` two, `keys:` a stroke and `type:` a text.
 */
const files = (...presses: string[]): Scene => ({
  seed: folder,
  size: [1400, 900],
  // The panel: the areas beside it are pictures of their own.
  area: [861, 0, 539, 900],
  web: async (page) => {
    await page.locator('[data-tab="files"]').click();
    await page.waitForTimeout(800);
    for (const press of presses) {
      const [role, name] = press.includes(":") ? press.split(":") : ["treeitem", press];
      if (role === "at") await page.mouse.click(...(name.split(",").map(Number) as [number, number]));
      else if (role === "word") await page.mouse.dblclick(...(name.split(",").map(Number) as [number, number]));
      else if (role === "keys") await page.keyboard.press(name);
      else if (role === "type") await page.keyboard.type(name);
      else
        await page
          .getByRole(role as "button", { name })
          .first()
          .click();
      await page.waitForTimeout(900);
    }
  },
});

/** The caret at the start of the open file. */
const CARET = ["at:900,150", "keys:ControlOrMeta+ArrowUp"];

export const FILES: Record<string, Scene> = {
  files_tree: files("src"),
  files_editor: files("src", "main.ts"),
  files_search: files("src", "main.ts", ...CARET, "keys:ControlOrMeta+f", "type:answer", "keys:Enter", "keys:Enter"),
  files_line: files("src", "main.ts", ...CARET, "keys:ControlOrMeta+Alt+g"),
  files_same: files("src", "main.ts", "word:1030,111"),
  files_selected: files("src", "main.ts", "at:1000,111", ...Array(3).fill("keys:Shift+ArrowDown"), "keys:Shift+ArrowRight"),
  files_searches: files(
    "src",
    "main.ts",
    "button:Hide file explorer",
    ...CARET,
    "keys:ControlOrMeta+f",
    "type:RETURN",
    "checkbox:match case",
    "checkbox:by word",
  ),
  files_markdown: files("README.md", "button:Show rendered Markdown"),
  files_table: files("table.csv"),
  files_log: files("big.log"),
  files_hex: files("bytes.bin"),
  files_image: files("mark.svg"),
  files_mermaid: files("chart.mmd"),
  files_notebook: files("notes.ipynb"),
  files_pdf: files("paper.pdf"),
  files_word: files("letter.docx"),
  files_sheet: files("sheet.xlsx"),
  files_slides: files("talk.pptx"),
  files_book: files("book.epub"),
  files_archive: files("some.zip"),
  files_locked: files("locked.zip", "button:Open note.txt"),
  files_database: files("shop.db"),
};

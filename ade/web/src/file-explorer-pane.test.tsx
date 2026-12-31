import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { renderToStaticMarkup } from "react-dom/server";
import { expect, test } from "vitest";
import { fileTree, treeRows } from "./file-explorer";
import { FileExplorer } from "./file-explorer-pane";

test("a row says where it stands among its siblings, and a folder without files has nothing to open", () => {
  const rows = treeRows(fileTree(["src/a/one.ts", "src/two.ts", "empty/", "read.md"]), ["src/", "empty/"]);
  expect(rows.map(({ node, ...row }) => [node.id, row])).toEqual([
    ["empty/", { depth: 1, parent: undefined, position: 1, setSize: 3, expanded: false }],
    ["src/", { depth: 1, parent: undefined, position: 2, setSize: 3, expanded: true }],
    ["src/a/", { depth: 2, parent: 1, position: 1, setSize: 2, expanded: false }],
    ["src/two.ts", { depth: 2, parent: 1, position: 2, setSize: 2, expanded: false }],
    ["read.md", { depth: 1, parent: undefined, position: 3, setSize: 3, expanded: false }],
  ]);
});

test("an open folder of 20,000 files draws only the rows in view, each with its place among all of them", () => {
  const paths = Array.from({ length: 20_000 }, (_, i) => `src/file-${i}.ts`);
  const nothing = () => undefined;
  const markup = renderToStaticMarkup(
    <QueryClientProvider client={new QueryClient()}>
      <FileExplorer
        session="s1"
        cwd="/repo"
        project="repo"
        paths={paths}
        changes={{}}
        selected="src/file-3.ts"
        expanded={["src/"]}
        refreshing={false}
        onExpandedChange={nothing}
        onRefresh={nothing}
        onPreview={nothing}
        onOpen={nothing}
      />
    </QueryClientProvider>,
  );
  const rows = markup.match(/<button[^>]*role="treeitem"[^>]*>/g)!;
  expect(rows.length).toBeGreaterThan(20);
  expect(rows.length).toBeLessThan(100);
  expect(rows[4]).toContain('aria-level="2" aria-posinset="4" aria-setsize="20000" aria-selected="true"');
  expect(rows.filter((row) => row.includes('tabindex="0"'))).toEqual([rows[0]]);
});

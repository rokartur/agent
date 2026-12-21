import { expect, test } from "vitest";
import { parseNotebook } from "./file-preview-notebook";

test("a notebook gives its cells with sources joined and outputs kept safe", () => {
  const notebook = parseNotebook(
    JSON.stringify({
      metadata: { language_info: { name: "python" } },
      cells: [
        { cell_type: "markdown", source: ["# Title\n", "text"] },
        {
          cell_type: "code",
          execution_count: 3,
          source: "print(1)",
          outputs: [
            { output_type: "stream", name: "stdout", text: ["1\n"] },
            { output_type: "execute_result", data: { "text/plain": "2", "text/html": "<script>alert(1)</script>" } },
            { output_type: "display_data", data: { "image/png": "iVBORw0KGgo=" } },
            {
              output_type: "error",
              ename: "ValueError",
              evalue: "bad",
              traceback: ["\u001b[31mValueError\u001b[0m: bad"],
            },
          ],
        },
      ],
    }),
  );
  expect(notebook.language).toBe("python");
  expect(notebook.cells[0]).toEqual({ kind: "markdown", source: "# Title\ntext", outputs: [], count: null });
  const code = notebook.cells[1]!;
  expect(code.count).toBe(3);
  expect(code.outputs).toEqual([
    { kind: "text", text: "1\n" },
    // HTML output never runs: its plain text stands in.
    { kind: "text", text: "2" },
    { kind: "image", src: "data:image/png;base64,iVBORw0KGgo=" },
    { kind: "error", text: "ValueError: bad" },
  ]);
});

test("a file that is not a notebook says so", () => {
  expect(() => parseNotebook("{}")).toThrow(/not a Jupyter notebook/);
  expect(() => parseNotebook("nope")).toThrow(/not a Jupyter notebook/);
});

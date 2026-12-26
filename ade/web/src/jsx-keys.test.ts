import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { parseAst } from "vite";
import { expect, test } from "vitest";

type Node = { type: string; start: number; end: number; [field: string]: unknown };

/** The elements that can stand in a child's place, of which one shows at a time. */
function elements(child: Node): Node[] {
  if (child.type === "JSXElement") return [child];
  if (child.type === "JSXExpressionContainer") return elements(child.expression as Node);
  if (child.type === "LogicalExpression") return elements(child.right as Node);
  if (child.type === "ConditionalExpression")
    return [...elements(child.consequent as Node), ...elements(child.alternate as Node)];
  return [];
}

function keyOf(element: Node, text: string) {
  const { attributes } = element.openingElement as { attributes: Node[] };
  const key = attributes.find((attribute) => (attribute.name as Node | undefined)?.name === "key");
  const value = key?.value as Node | undefined;
  return value && text.slice(value.start, value.end);
}

function sharedKeys(value: unknown, text: string): string[] {
  if (Array.isArray(value)) return value.flatMap((item) => sharedKeys(item, text));
  if (value === null || typeof value !== "object") return [];
  const node = value as Node;
  const shared: string[] = [];
  if (node.type === "JSXElement" || node.type === "JSXFragment") {
    const keys = (node.children as Node[]).flatMap((child) => [
      ...new Set(elements(child).flatMap((element) => keyOf(element, text) ?? [])),
    ]);
    shared.push(...keys.filter((key, at) => keys.indexOf(key) !== at));
  }
  return shared.concat(Object.values(node).flatMap((field) => sharedKeys(field, text)));
}

// On each redraw React mounts one of two siblings with the same key again and leaves the old one on the page, its
// listeners included. Only a development build warns.
test("no two children of an element have the same key", () => {
  const files = readdirSync(import.meta.dirname, { recursive: true, encoding: "utf8" }).filter((file) =>
    file.endsWith(".tsx"),
  );
  const shared = files.flatMap((file) => {
    const text = readFileSync(join(import.meta.dirname, file), "utf8");
    return sharedKeys(parseAst(text, { lang: "tsx", preserveParens: false }), text).map((key) => `${file} ${key}`);
  });
  expect(shared).toEqual([]);
});

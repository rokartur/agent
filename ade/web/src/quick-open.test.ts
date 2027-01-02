import { expect, test } from "vitest";
import { quickOpenFiles } from "./quick-open";

const files = [
  ".gitignore",
  "docs/deploy.md",
  "package.json",
  "src/db.ts",
  "src/lib/cache.ts",
  "src/lib/rate-limit.ts",
  "src/routes/projects.ts",
  "src/routes/users.ts",
  "src/server.ts",
];
const found = (query: string) => quickOpenFiles(files, query).map(({ id }) => id);

test("a file whose letters are all there in order leads", () => {
  expect(found("serv")[0]).toBe("src/server.ts");
  expect(found("ratelimit")[0]).toBe("src/lib/rate-limit.ts");
  expect(found("")).toEqual(files);
});

test("a file that misses up to two letters follows, the fewest missed first", () => {
  expect(found("serv").slice(1, 3)).toEqual(["src/routes/users.ts", "src/routes/projects.ts"]);
  expect(found("sevrer")).toContain("src/server.ts");
  expect(found("rate-limti")).toContain("src/lib/rate-limit.ts");
  expect(found("zzzz")).toEqual([]);
});

test("each word is found on its own", () => {
  expect(found("rate lib")[0]).toBe("src/lib/rate-limit.ts");
  expect(found("rate zzzz")).toEqual([]);
});

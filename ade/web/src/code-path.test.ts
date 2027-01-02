import { expect, test } from "vitest";
import { codePath } from "./code-path";

// Most cases are T3 Code's own, packages/shared/src/markdownLinks.test.ts.
test("inline code shaped like a file is a link to it", () => {
  for (const path of [
    "src/server.ts",
    "allocator.cc:217",
    "src/a.ts:12:3",
    "src/a.ts#L12-L20",
    "docker/Dockerfile",
    "config/.café",
    "routes/$threadId.tsx",
    "~/notes",
    "../a.md",
    "/tmp/a/b.log",
    "C:\\work\\a.txt",
  ])
    expect(codePath(path), path).toBe(path);
  expect(codePath("src\\main.ts")).toBe("src/main.ts");
  expect(codePath("src/http.ts:42-64")).toBe("src/http.ts#L42-L64");
});

test("other code stays code", () => {
  for (const code of [
    "",
    "config.json",
    "origin/main",
    "application/json",
    "z-ai/glm-5.3",
    "anthropic/claude-3.5-sonnet",
    "example.com:8080",
    "127.0.0.1:4176",
    "github.com/orbit/api.git",
    "https://example.com/a.ts",
    "javascript:alert(1)/a.ts",
    "/review",
    "/api/users.json",
    "!dist/index.js",
    "src/a.ts,src/b.ts",
    "make&&./run.sh",
    "cd src/a.ts",
    "./src/**/*.ts",
    "$HOME/.zshrc",
    "/tmp/claude-1000/...",
    "~/src/C#/Program.cs",
    "docs/",
  ])
    expect(codePath(code), code).toBeNull();
});

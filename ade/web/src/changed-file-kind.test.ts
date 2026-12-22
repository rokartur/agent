import { describe, expect, it } from "vitest";
import { classifyChangedFile, summarizeChanges } from "./changed-file-kind";

// The cases are T3 Code's own (changedFileKind.test.ts at 146d4b69).
describe("classifyChangedFile", () => {
  it.each([
    ["App.xcworkspace/xcshareddata/swiftpm/Package.resolved", "generated"],
    ["go.work.sum", "generated"],
    ["MODULE.bazel.lock", "generated"],
    ["pixi.lock", "generated"],
    ["gen/user_pb.d.ts", "generated"],
    ["proto/user_pb2_grpc.pyi", "generated"],
    ["lib/models/user.freezed.dart", "generated"],
    ["Sources/Proto/user.pb.swift", "generated"],
    ["Sources/Proto/user.grpc.swift", "generated"],
    ["lib/src/user.pbgrpc.dart", "generated"],
    ["api/user.pb.gw.go", "generated"],
    ["api/v1/zz_generated.deepcopy.go", "generated"],
    ["Forms/MainForm.Designer.cs", "generated"],
    ["Models/User.g.cs", "generated"],
    ["obj/MainWindow.g.i.cs", "generated"],
    ["Program.cs", "code"],
    ["Sources/App/GrpcClient.swift", "code"],
    ["src/types.pyi", "code"],
    ["src/contest.py", "code"],
    ["polls/Tests.py", "tests"],
    ["polls/contests.py", "code"],
    ["codex-rs/core/src/session/tests.rs", "tests"],
    ["test/fixtures/pr.json", "mocks"],
    ["src/MockTransport.ts", "mocks"],
    ["pnpm-lock.yaml", "generated"],
    ["convex/_generated/api.d.ts", "generated"],
    ["src/agent.eval.ts", "tests"],
    ["packages/parser/test.js", "tests"],
    ["src/Spec.TSX", "tests"],
    ["scripts/test.json", "code"],
    ["src/latest.ts", "code"],
    ["__mocks__/Button.stories.tsx", "mocks"],
    ["README.md", "docs"],
    ["README", "docs"],
    ["packages/example/CHANGELOG", "docs"],
    ["LICENCE", "docs"],
    ["__fixtures__/README", "mocks"],
    ["src/License.ts", "code"],
    ["bin/readme-tool", "code"],
  ] as const)("%s is %s", (path, kind) => {
    expect(classifyChangedFile(path)).toBe(kind);
  });
});

it("sums the lines of each kind and leaves out a kind with none", () => {
  const file = (path: string, additions: number, deletions: number) => ({ path, additions, deletions });
  expect(
    summarizeChanges([
      file("src/a.ts", 5, 1),
      file("src/b.ts", 2, 0),
      file("src/a.test.ts", 3, 3),
      file("logo.png", 0, 0),
      file("bun.lock", 0, 9),
    ]),
  ).toEqual({
    total: { additions: 10, deletions: 13 },
    kinds: [
      ["code", { additions: 7, deletions: 1 }],
      ["tests", { additions: 3, deletions: 3 }],
      ["generated", { additions: 0, deletions: 9 }],
    ],
  });
  expect(summarizeChanges([])).toEqual({ total: { additions: 0, deletions: 0 }, kinds: [] });
});

//! Which kind a changed file is, by its path, and the changed lines of each kind. Ported from T3 Code
//! (changedFileKind.ts at 146d4b69). Copyright (c) 2026 T3 Tools Inc. MIT license in web/public/licenses/t3-code-MIT.txt.

use std::sync::LazyLock;

use ade_core::review::git::LineCount;
use onig::Regex;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    Code,
    Tests,
    Mocks,
    Generated,
    Docs,
}

pub const KINDS: [Kind; 5] = [Kind::Code, Kind::Tests, Kind::Mocks, Kind::Generated, Kind::Docs];

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::Code => "code",
            Kind::Tests => "tests",
            Kind::Mocks => "mocks",
            Kind::Generated => "generated",
            Kind::Docs => "docs",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Lines {
    pub additions: u32,
    pub deletions: u32,
}

/// The changed lines of all files together, and of each kind that has some.
pub fn summarize(files: &[LineCount]) -> (Lines, Vec<(Kind, Lines)>) {
    let mut total = Lines::default();
    let mut kinds = KINDS.map(|kind| (kind, Lines::default()));
    for file in files {
        let kind = classify(&file.path);
        let of = kinds.iter_mut().find(|(each, _)| *each == kind).map(|(_, lines)| lines);
        for sum in std::iter::once(&mut total).chain(of) {
            sum.additions += file.additions;
            sum.deletions += file.deletions;
        }
    }
    (total, kinds.into_iter().filter(|(_, lines)| *lines != Lines::default()).collect())
}

const GENERATED_FILES: [&str; 26] = [
    ".terraform.lock.hcl",
    "bun.lock",
    "bun.lockb",
    "cargo.lock",
    "composer.lock",
    "deno.lock",
    "flake.lock",
    "gemfile.lock",
    "go.sum",
    "go.work.sum",
    "gradle.lockfile",
    "mix.lock",
    "module.bazel.lock",
    "npm-shrinkwrap.json",
    "package-lock.json",
    "package.resolved",
    "packages.lock.json",
    "pdm.lock",
    "pipfile.lock",
    "pixi.lock",
    "pnpm-lock.yaml",
    "podfile.lock",
    "poetry.lock",
    "pubspec.lock",
    "uv.lock",
    "yarn.lock",
];
const GENERATED_DIRS: [&str; 3] = ["__generated__", "_generated", "generated"];
const MOCK_DIRS: [&str; 10] = ["__fixtures__", "__mocks__", "__snapshots__", "fakes", "fixture", "fixtures", "mock", "mocks", "stubs", "testdata"];
const TEST_DIRS: [&str; 9] = ["__tests__", "__test__", "cypress", "e2e", "evals", "spec", "specs", "test", "tests"];

struct Names {
    generated: Regex,
    mock: Regex,
    /// Case-sensitive after the prefix: `MockClock.ts` is a mock, `Mockup.ts` is not.
    mock_prefix: Regex,
    test: Regex,
    /// Case-sensitive: `FooTest.java` is a test class, `Latest.java` is not.
    test_class: Regex,
    test_script: Regex,
    docs: Regex,
    /// Plain-text files that tools read as config or input, not prose.
    not_docs: Regex,
    requirements: Regex,
}

static NAMES: LazyLock<Names> = LazyLock::new(|| {
    let of = |pattern: &str| Regex::new(pattern).expect("the names' patterns are right");
    Names {
        generated: of(
            r"(?i)(^zz_generated\.|\.generated\.|\.gen\.|\.(g|freezed)\.dart$|\.designer\.cs$|\.g(\.i)?\.cs$|\.pb\.(gw\.)?go$|\.(pb|grpc)\.swift$|\.pb(grpc|enum|json|server)?\.dart$|_pb2(_grpc)?\.pyi?$|_pb\.(js|ts|d\.ts)$|\.pb\.(cc|h)$|\.min\.(js|css)$|\.([cm]?js|jsx|d\.[cm]?ts|css)\.map$)",
        ),
        mock: of(r"(?i)(\.snap$|\.(mocks?|fixtures?|stubs?|fakes?)\.[^.]+$)"),
        mock_prefix: of(r"^([Mm]ocks?|[Ff]ixtures?|[Ss]tubs?|[Ff]akes?)([-_.A-Z]|$)"),
        test: of(
            r"(?i)(\.(test|spec|e2e|eval|stories)\.[^.]+$|\.(test|spec)-d\.[cm]?[jt]sx?$|\.cy\.[cm]?[jt]sx?$|_(tests?|spec)\.[^.]+$|^test_.+\.py$|^tests\.(py|rs)$|^conftest\.py$|^(vitest|jest)\.setup\.[^.]+$)",
        ),
        test_class: of(r"(Tests?|Spec)\.(java|kt|kts|scala|groovy|cs|php|swift|m)$"),
        test_script: of(r"(?i)^(test|spec)\.([cm]?[jt]s|[jt]sx)$"),
        docs: of(r"(?i)(^(?:readme|changelog|contributing|authors|contributors|license|licence|copying|notice)$|\.(md|mdx|markdown|rst|adoc|txt)$)"),
        not_docs: of(r"(?i)^(requirements.*|(dev|test)-requirements|constraints.*|CMakeLists|robots|llms)\.txt$"),
        requirements: of(r"(?i)(^|/)requirements/[^/]+\.txt$"),
    }
});

/// Sorts a changed file by its path alone, using common naming conventions. Lockfiles and build output count as
/// generated, and test support (mocks, fixtures, snapshots) is kept apart from the tests themselves. The paths are
/// Git's, where `/` is the only separator and `\` may be in a name.
pub fn classify(path: &str) -> Kind {
    let (folder, name) = path.rsplit_once('/').unwrap_or(("", path));
    let folders: Vec<String> = folder.split('/').map(str::to_lowercase).collect();
    let within = |set: &[&str]| folders.iter().any(|folder| set.contains(&folder.as_str()));
    let is = |pattern: &Regex, text: &str| pattern.find(text).is_some();
    let names = &*NAMES;
    if GENERATED_FILES.contains(&name.to_lowercase().as_str()) || is(&names.generated, name) || within(&GENERATED_DIRS) {
        Kind::Generated
    } else if is(&names.mock, name) || is(&names.mock_prefix, name) || within(&MOCK_DIRS) {
        Kind::Mocks
    } else if is(&names.test, name) || is(&names.test_class, name) || is(&names.test_script, name) || within(&TEST_DIRS) {
        Kind::Tests
    } else if is(&names.docs, name) && !is(&names.not_docs, name) && !is(&names.requirements, path) {
        Kind::Docs
    } else {
        Kind::Code
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The cases are T3 Code's own (changedFileKind.test.ts at 146d4b69).
    #[test]
    fn a_file_is_sorted_by_its_path() {
        let cases = [
            ("App.xcworkspace/xcshareddata/swiftpm/Package.resolved", Kind::Generated),
            ("go.work.sum", Kind::Generated),
            ("MODULE.bazel.lock", Kind::Generated),
            ("pixi.lock", Kind::Generated),
            ("gen/user_pb.d.ts", Kind::Generated),
            ("proto/user_pb2_grpc.pyi", Kind::Generated),
            ("lib/models/user.freezed.dart", Kind::Generated),
            ("Sources/Proto/user.pb.swift", Kind::Generated),
            ("Sources/Proto/user.grpc.swift", Kind::Generated),
            ("lib/src/user.pbgrpc.dart", Kind::Generated),
            ("api/user.pb.gw.go", Kind::Generated),
            ("api/v1/zz_generated.deepcopy.go", Kind::Generated),
            ("Forms/MainForm.Designer.cs", Kind::Generated),
            ("Models/User.g.cs", Kind::Generated),
            ("obj/MainWindow.g.i.cs", Kind::Generated),
            ("Program.cs", Kind::Code),
            ("Sources/App/GrpcClient.swift", Kind::Code),
            ("src/types.pyi", Kind::Code),
            ("src/contest.py", Kind::Code),
            ("polls/Tests.py", Kind::Tests),
            ("polls/contests.py", Kind::Code),
            ("codex-rs/core/src/session/tests.rs", Kind::Tests),
            ("test/fixtures/pr.json", Kind::Mocks),
            ("src/MockTransport.ts", Kind::Mocks),
            ("pnpm-lock.yaml", Kind::Generated),
            ("convex/_generated/api.d.ts", Kind::Generated),
            ("src/agent.eval.ts", Kind::Tests),
            ("packages/parser/test.js", Kind::Tests),
            ("src/Spec.TSX", Kind::Tests),
            ("scripts/test.json", Kind::Code),
            ("src/latest.ts", Kind::Code),
            ("__mocks__/Button.stories.tsx", Kind::Mocks),
            ("README.md", Kind::Docs),
            ("README", Kind::Docs),
            ("packages/example/CHANGELOG", Kind::Docs),
            ("LICENCE", Kind::Docs),
            ("__fixtures__/README", Kind::Mocks),
            ("src/License.ts", Kind::Code),
            ("bin/readme-tool", Kind::Code),
            ("src/Mockup.ts", Kind::Code),
            ("requirements/dev.txt", Kind::Code),
        ];
        for (path, kind) in cases {
            assert_eq!(classify(path), kind, "{path}");
        }
    }

    #[test]
    fn sums_the_lines_of_each_kind_and_leaves_out_a_kind_with_none() {
        let file = |path: &str, additions, deletions| LineCount { path: path.into(), additions, deletions };
        let lines = |additions, deletions| Lines { additions, deletions };
        let files = [file("src/a.ts", 5, 1), file("src/b.ts", 2, 0), file("src/a.test.ts", 3, 3), file("logo.png", 0, 0), file("bun.lock", 0, 9)];
        assert_eq!(summarize(&files), (lines(10, 13), vec![(Kind::Code, lines(7, 1)), (Kind::Tests, lines(3, 3)), (Kind::Generated, lines(0, 9))]));
        assert_eq!(summarize(&[]), (Lines::default(), Vec::new()));
    }
}

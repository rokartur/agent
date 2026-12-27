import { DiffReviewBody, DiffReviewRoot, DiffReviewToolbar, parsePatch, useDiffReviewSurface } from "@rokartur/ui/diff-review";
import { useDiffDecoration } from "../../src/diff-decoration";
import { LargeDiffFiles } from "../../src/diff-large";
import type { DiffSearchMatch } from "../../src/review-model";

// A tab and a blank at the end now and then, which the marks of blanks show. The gpui twin writes the same lines.
const line = (at: number) => `${at % 7 === 0 ? "\t" : ""}line ${at} of the cache${at % 5 === 0 ? "  " : ""}`;
const files = parsePatch(`--- /dev/null\n+++ b/long.txt\n@@ -0,0 +1,200 @@\n${Array.from({ length: 200 }, (_, at) => `+${line(at + 1)}\n`).join("")}`);
const match: DiffSearchMatch = { filePath: "long.txt", hunkIndex: 0, rowIndex: 78, lineNumber: 79, offset: line(79).indexOf("cache"), side: "new", text: line(79) };
const nobody = {};

function Marks() {
  useDiffDecoration(useDiffReviewSurface().state.listRef, "cache", true, match, nobody, true);
  return null;
}

// The long list of the app without its strips, with "Find in diff" at a line beside the end of the first 80.
export default () => (
  <div style={{ width: 700, height: 600 }}>
    <DiffReviewRoot files={files} view="unified" readOnly largeDiffLines={Number.MAX_SAFE_INTEGER}>
      <DiffReviewToolbar />
      <DiffReviewBody>
        <LargeDiffFiles collapsed={false} controls={() => null} match={match} selected={null} />
        <Marks />
      </DiffReviewBody>
    </DiffReviewRoot>
  </div>
);

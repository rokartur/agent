// What the diff review's pieces show, in both of its layouts.
import { parsePatch, type DiffComment, type DiffFile } from "@rokartur/ui/diff-review";
import after from "./pieces/diff_review.after.txt?raw";
import before from "./pieces/diff_review.before.txt?raw";
import patch from "./pieces/diff_review.patch?raw";

export const files: DiffFile[] = [{ path: "src/store/cache.rs", before, after }, ...parsePatch(patch)];

const at = (id: string, line: number, text: string): DiffComment => ({
  id, path: "src/store/cache.rs", side: "new", startSide: "new", lines: { start: line, end: line }, excerpt: "+", text, createdAt: 0, author: { name: "You" },
});

export const comments = [at("one", 23, "Is this comment needed? It says what the next line does."), at("two", 23, "Fine by me.\nLeave it.")];

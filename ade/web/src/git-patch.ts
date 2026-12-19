import { parsePatch, type DiffFile } from "@rokartur/ui/diff-review";

/** Git prefixes every hunk row with a space, plus, minus or backslash. Only an unprefixed
 * "diff --git" can start the next file, even when the file contains patch headers itself. */
export function parseGitPatch(patch: string): DiffFile[] {
  return patch.split(/(?<=\n)(?=diff --git )/).flatMap((section) => {
    const boundary = section.indexOf("\n@@ ");
    if (boundary < 0) return parsePatch(section);
    const files = parsePatch(section.slice(0, boundary));
    const hunks = section.slice(boundary + 1);
    return files.map((file) => ({ ...file, patch: hunks }));
  });
}

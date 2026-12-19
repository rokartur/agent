Explore this repository and write or update `AGENTS.md` at the git root (or the current directory if not inside a git repository).

Focus on what a coding agent actually needs on every turn:
1. Build, test, lint, and format commands (exact commands CI runs, including required flags and working directories).
2. Repository layout (key crates, packages, entry points, and where tests live).
3. Project conventions, non-obvious pitfalls, and environment/tool requirements.

Rules:
- Keep `AGENTS.md` concise, factual, and scannable. Do not invent commands or conventions you did not verify in the repo.
- If `AGENTS.md` already exists, read it first and propose/apply focused edits (a diff) rather than overwriting it from scratch.
- If `CLAUDE.md` exists, inspect it and offer to merge its unique guidance into `AGENTS.md` or keep them linked (symlink on Unix; on Windows where symlinks may require Developer Mode, use a short include note or copy).
- Use LF line endings by default; preserve CRLF only if the existing file or `.gitattributes` uses CRLF.

$ARGUMENTS

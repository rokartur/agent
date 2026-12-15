Review a change for the defects it introduces. Change no files.

Target: $ARGUMENTS

1. Resolve the target into one diff. Empty: the uncommitted work, `git diff HEAD` plus each untracked file from `git ls-files --others --exclude-standard`. A range `a..b`: `git diff a b`. A ref: `git diff <ref>...HEAD`. A number that is not a ref of this repository is a pull request: `git fetch origin pull/<number>/head`, then `gh pr diff <number>`. A ref that does not resolve or an empty diff: say exactly that and stop.
2. Read the rules: `REVIEW.md` at the repository root when it exists, then the `AGENTS.md` files that cover the changed paths. A `REVIEW.md` rule decides what to look for, what to leave out and how severe a finding is, and it wins over your own defaults.
3. Read every changed hunk. For each one read the code it calls and the callers of what it changes, until you can say what the change does at run time. Read that code as of the head of the diff: the working tree when the head is `HEAD` or the uncommitted work, otherwise `git show <head>:<path>`, with `b` as the head of a range and `FETCH_HEAD` as the head of a pull request.
4. Report every defect the change introduces, one finding per place. A finding names `path:line`, the input or state that breaks, and what goes wrong then.
   - `important`: wrong behavior, lost data, a crash, a security hole or a broken caller that a user or another system would hit.
   - `nit`: anything else worth saying.

Reply with the findings alone, important ones first, then one line with the two counts:

- important `path:line`: the finding
- nit `path:line`: the finding

Without findings the reply is `No findings.`

Build and run an eval of `/code-review` on this repository's past bugs: which of them the review catches, and whether a `REVIEW.md` rule helps.

My note: $ARGUMENTS

The eval lives in `.agents/code-review/eval/`, committed to share it: `cases.jsonl` is the test set, `runs/<UTC timestamp>.jsonl` holds one run each.

A case is one line of `cases.jsonl`. A bug case lists the defects its change introduced, a healthy case has `"bugs": []`:

{"id": "pr-412", "base": "<commit before the change>", "head": "<commit of the change as merged>", "bugs": [{"path": "src/a.rs", "what": "the defect and the input that breaks, in one sentence", "fixed_by": "<commit>"}], "split": "tune"}

Start where the folder is. Without `cases.jsonl`: step 1. With it: show the set's size and the last run's scores, then ask which of steps 1, 2 or 4 I want.

1. Find past bugs. When `git rev-parse --is-shallow-repository` prints `true`, stop: the eval needs the full history, and `git fetch --unshallow` gets it. Ask where incidents are recorded (an issue label, a document), or use Git history alone: reverts, and commits whose message says fix, regression or hotfix or closes a bug issue. For each one find the change that introduced the defect: the commit a revert names, or `git blame <fix>^ -- <path>` on the lines the fix replaced. Keep a candidate only when both diffs, read whole, show that the first change introduced the defect and the second fixed it. The first time find up to 3 bug cases; when I ask to grow the set, as many as I ask for, toward 20. Pair every bug case with a healthy case: a change of similar size in the same area and months that no later fix or revert touches. `base` and `head` are a merge commit's first parent and the merge commit, or a single commit's parent and the commit.
   Show every case with what its change did and, for a bug case, what the fix did. Wait until I confirm that each change introduced its bug and each description is right, then write `cases.jsonl`. When the set first reaches 20 bug cases, mark every third bug case and every third healthy case of the whole set `"split": "holdout"`, and after that every third new case of each kind; from then on a case keeps its split.
2. Run the eval. Each case gets 3 reviews, each one a subagent run that counts toward usage. Show the number of reviews and wait for my go. That number is the run's limit: start no review past it, and report a review that failed, never run it again.
   Per case: `git worktree add --detach <temp dir>/<id> <head>`, then one `Agent` call with that worktree as `cwd` and one task per review, each with `effort: "high"`. Each task's prompt is the text in <code_review_prompt> with `<range>` replaced by `<base>..<head>`, followed by the `REVIEW.md` of this checkout as the rules to use in place of the worktree's own file, and by this line: `Judge the change as of <head>. Commits after it are off limits: no git log --all, no later tags, no reflog.` Nothing from `bugs` goes into a task's prompt. Remove the worktrees when their reviews are back.
   Score every review against its case yourself: a review found a bug when one of its `important` findings names the same defect, the same cause and not merely the same file. Write the run file: a first line `{"review_md": "<git hash-object REVIEW.md, or none>", "model": "<model of the reviews>"}`, then one line per review:

   {"case": "pr-412", "review": 1, "found": [0], "comments": 5, "important": 2, "findings": ["important src/a.rs:10: ..."]}

   `found` holds the indexes of the case's bugs this review found, `findings` every comment of the review as the review wrote it. A comment that names a defect in the case's `real` list is counted in neither `comments` nor `important`.
3. Report the scores, counted from the run file with `jq`:
   - Recall: a bug is caught when more than half of its case's reviews found it. `Recall  3 of 4 findings caught`
   - Noise: over the reviews of healthy cases, the mean of `comments` and the mean of `important`, without the comments I labeled as real bugs. `Noise  4.1 comments per review of a healthy PR, 0.3 of them important`
   Tune cases get detail: each missed bug with what the reviews said instead. Holdout cases get the two totals alone, with no case id and no finding, so a rule cannot be fitted to them.
   When I ask for the important comments on healthy cases, list them; the ones I label real go into that case's line as `"real": [<finding>]` and leave the noise count.
4. Tune `REVIEW.md`. Below 20 bug cases there is no holdout: say that the scores are unsteady and that a rule may fit these cases alone, then go on.
   The step is three runs, so show the reviews of all three as one limit. Run the eval twice with `REVIEW.md` as it is: the gap between those two runs is what chance alone does. When `REVIEW.md` already differs from `HEAD`, those two runs take `git show HEAD:REVIEW.md` as the rules and the edited file is the rule under test. Compare only runs whose first line names the same `model` and that cover the same case ids, and run the baseline again when they differ. Then add one rule to the `REVIEW.md` at the repository root, mine or one you propose from a missed tune bug, worded for the class of defect and never for the one case. Run again. The rule changed a score by more than chance when the change is larger than that gap on the tune cases and the holdout totals do not move the other way. Recommend keeping or dropping the rule, and list the comments that disappeared from healthy cases: some may have been real bugs.

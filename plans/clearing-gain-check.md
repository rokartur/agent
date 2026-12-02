# Check: real gain of client-side clearing

Status: open. Started 2026-11-30. The change shipped in 0.1.104 (commit `3b18abe`).

## What to check

The change (client-side clearing for Anthropic, `docs/condense-upstream.md`) should remove the cache misses that server-side clearing caused. Measure it on real sessions after 0.1.104 has run for a few days.

0.1.104 has no `context-management-2025-06-27` in its binary; 0.1.103 has it.

## Baseline (old binary, measured 2026-11-30)

From `~/.agents/sessions`, Anthropic requests. Cost in input-token units: input 1, cache read 0.1, cache write 1.25 (1h write 2), output 5.

| Metric | Since 2026-11-28 | 7 days |
| :- | -: | -: |
| Requests with clearing, share of cost | 28.9% | 23.7% |
| Excess cost of warm misses with clearing | 20.4% of all cost | 15.6% |
| Clearing savings if the cache held (0.1 x cleared tokens) | 4.1% | 7.0% |

A warm miss: the gap to the previous request in the same session is under 290 s, the prompt is over 40k tokens, and cache read is under 30% of the prompt. Excess: actual cost minus (0.1 x previous prompt + 1.25 x growth + input).

## Live check done (2026-11-30, session `9bb6da25`)

16 reads, a wait past the 5 min TTL, then a resume with 6 reads. The first resumed request had a prompt of 32,230 tokens, 9,143 below the 41,333 before the wait, so six results were cleared. The next 6 requests each read the previous prompt from cache.

## Still to do

1. Run 0.1.104 as the daily agent for a few days.
2. Measure the warm-miss rate only over sessions made with the new build. The journal no longer has `cleared` in usage rows, so tell old from new sessions by date or session id. A miss is a request whose prompt shrank with no cold gap before it, or whose cache read is under 30% of the prompt on a warm gap.
3. Expect: warm misses near the 24 of 42,561 measured without clearing; savings near 4 to 7% of cost.
4. Check for re-reads after a move of the cut: Read calls of a path already read in the same session, right after a cold resume. Compare with sessions before the change.
5. Not covered live yet: the cut does not move while a tool call is open, and results under 500 chars stay. Unit tests cover both.
6. If the numbers fall short: open an issue with the measurement.

# Flaky test: ls_into_a_closed_pipe_exits_quietly sometimes exits 0 instead of 13

## Where
`tests/cli.rs:298`, scenario `ls_into_a_closed_pipe_exits_quietly`.

## What
Seen twice on 2026-12-21 on `feat/cloud` (once in a full `cargo test` run by the main agent, once in
the slice 6 task 2 run): the scenario got exit 0 where it expects 13. Reruns, focused and full, were
green (9 of 10 full runs passed). The cloud slices do not touch the `ls` or pipe path. The likely
cause is a race: `ls` can finish writing before the reader closes the pipe, so no EPIPE happens.

## Done when
The scenario is deterministic (for example the reader closes before `yman` writes, or the output is
large enough to overflow the pipe buffer). 50 consecutive runs of
`cargo test --test cli ls_into_a_closed_pipe_exits_quietly` pass.

## 2026-12-19T21:49:24Z — Bronnikov Aleksandr

phase: design
decision: Config half of #116 adds only the KNOWN_KEYS row (mirror, [poke_url]); the typed Config field waits for the POST slice
why: smallest change that removes the warning; nothing reads the value before the client exists
evidence: inferred: src/config.rs:29-58
result: open

## 2026-12-21T12:32:30Z — Bronnikov Aleksandr

phase: -
decision: Poke runs from sync's summary() through a helper that returns (), after the synced line, only when !no_push && totals.pushed > 0; covers both normal and --continue paths
why: a helper with no Result cannot change sync's exit code; summary() is the one success tail both paths share
evidence: inferred: src/commands/sync.rs normal() and resume() both end in summary(), which is reached only after a successful push
result: open

## 2026-12-21T12:32:30Z — Bronnikov Aleksandr

phase: -
decision: Poke uses its own 10 s whole-request timeout (connect 5 s), one attempt, no retry; only 202 counts as success
why: sync holds the lock while it pokes; 30 s on a dead mirror is too long for a best-effort call; the server always answers 202 so anything else is a wrong URL or a proxy
evidence: inferred: api.md section 10 keyed poke always answers 202, git-mirror.md section 5 says one POST
result: open

## 2026-12-21T12:32:31Z — Bronnikov Aleksandr

phase: -
decision: A non-string [mirror] poke_url is a config error: invalid .yman/config.toml: mirror.poke_url must be a string; in both builds
why: other mistyped keys already fail the load; a silently ignored typo would make the poke look broken
evidence: inferred: Config::parse typed parse fails every other wrong type
result: open

## 2026-12-21T12:32:31Z — Bronnikov Aleksandr

phase: -
decision: No poke after autosync pushes; only yman sync pokes
why: the server contract names yman sync only; autosync pushes on every mutating command and would poke per command
evidence: measured: git-mirror.md section 5 text 'after a yman sync that exits 0 and pushed at least one commit'
result: open

## 2026-12-21T12:50:08Z — Bronnikov Aleksandr

phase: -
decision: Task 1's planted 2xx defect used the 'any response succeeds' form
why: the literal any-2xx mutation still fails a 500 answer, so the plan's named 500 check stayed green; the plan's parenthetical 'or any response at all' is the form that turns it red
evidence: measured: cargo test --test cloud a_poke_answered_500_warns_and_sync_exits_0 red under any-response-success, green on revert
result: open

## 2026-12-21T14:05:22Z — Bronnikov Aleksandr

phase: -
decision: Task 2 adds a fourth cloud scenario, a_poke_answered_200_warns, beyond the plan's three: the 500 scenario cannot see a 2xx mutation
why: The plan's 500 case only catches 'any response is success'; under an '(200..300) is success' mutation the 500 test stays green, so 'only 202 is success' needs a 2xx that is not 202 to be pinned (Task 1 concern)
evidence: measured: with poke mutated to (200..300).contains(&status), a_poke_answered_500_warns_and_sync_exits_0 passed and a_poke_answered_200_warns failed
result: open


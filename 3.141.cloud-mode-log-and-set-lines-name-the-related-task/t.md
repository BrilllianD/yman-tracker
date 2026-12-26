# Cloud mode: log and set lines name the related task

Found on 2026-12-26 by scripts/yman-check.sh of yman-tracker-server with yman 0.13.0. In cloud mode `log` prints a bare `set related` where git mode prints `set related=+2`. The server sends only the uuid of the target today, so this waits for its half: the task "Relation changes in events carry no local id" in the tracker of yman-tracker-server. Where: src/cloud/set.rs (change_tokens, the `relations` branch), src/cloud/log.rs.

Done when: with a server that sends the reference, `log` prints the same token as git mode; with an older one it keeps the bare token.

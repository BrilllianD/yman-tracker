# `retire` and `state set` overwrite without a check

🟡 `retire` publishes an address without comparing it with the one the user named. The form of `moved_to` and the key are checked, but the address may differ from the url the user named, and `http://localhost:…` passes, so a server with a wrong base url sends every old clone to a dead address. After the base url is corrected, a rerun sees the old tombstone as a foreign head and asks to enter that commit "by hand" (src/cloud/retire.rs:393); the test `retire_refuses_another_tombstone` pins this.

🟡 `state set` overwrites another writer's state without a word. The whole document is replaced, with no base revision (the API has no field for it). In git mode two writers meet in a merge (src/commands/state.rs:5-7). An agent that read the state before another one saved it erases that text, and the cloud paragraph of the docs does not mention it.

- Where: src/cloud/retire.rs:199; src/cloud/state.rs:52, docs/commands.md:1211-1216
- Done when:
  - `retire --cloud https://a` with an answer of `http://localhost:1#LGT` refuses, or warns before the push, and a rerun over a tombstone with another address says that it is a tombstone with that address.
  - the docs state that the last write wins; for a real guard, the API takes a base revision and a test with a stale one expects a refusal. The second part needs the server.

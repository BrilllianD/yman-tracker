# Cloud mode: speak the new HTTP API of yman-tracker-server

Where: src/cloud/, tests/cloud.rs, docs/errors.md, docs, the skill, CHANGELOG.md. The server's side is step 133 of epic 124 in /pro/tools/yman-tracker-server; the contract is docs/http-contract.md there.

yman 0.13.0 calls /api/v1, which the server no longer serves after e6665cc. Two slices on the branch feat/http-api: slice 16 moves the client core and the reads, slice 17 the writes, the documents and the skill. The branch is not merged or released between them, because no single server serves both halves.

Done when: no /api/v1 is left in src/cloud, exit codes and stdout are as in 0.13.0, scripts/yman-check.sh --compare of the server repository shows only explained differences, and an older server gives an understandable error.

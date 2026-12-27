## 2026-12-26T23:57:43Z — claude-code

Slice 16 starts on feat/http-api, branched from 61e7306; plan in ~/work/plans/ymc-http/slice-16.md

## 2026-12-27T00:21:55Z — claude-code

Slice 16 is done on feat/http-api: aa0c5ae (core, status, init, login), 0bee7eb (reads), f94c537 (review fixes), pushed. A new yman with a new server prints the same reads as 0.13.0 with the old one, except the unknown status text and the route in the inbox error. Writes and cat still use /api/v1: slice 17.

## 2026-12-27T01:15:53Z — claude-code

Slice 17 is done, reviewed and pushed on feat/http-api: eff5880 (writes, cat, git mode's tag lines, version 0.14.0), 5c3bc60 (documents, skill), 5ee1d57 (review fixes). No /api/v1 is left in src, docs and skills. scripts/yman-check.sh of the server repository passes; every difference from 0.13.0 is explained in its baseline-0.14.0/since-0.13.0.txt. The branch is not merged into main and not released: that needs the owner's word.


## 2026-12-28T13:07:15Z — claude-code

Slice 6 of ~/work/plans/ymc-roadmap/ab/outline.md, plan slice-06.md, branch feat/cloud-claim. The tests use the stub; the server half (yman-tracker-server 107) is planned in slice-05.md. The server's 200 will carry the assignee's handle, so claim sends one request.

## 2026-12-28T13:20:23Z — claude-code

Built and reviewed on feat/cloud-claim: b9e145a, dcb4648, 2df84fb, fix 55610b8 (re-review Approved). Tests use the stub. Open: the merge into main, and the check against the real server (yman-tracker-server 148, slice 7) after its task 107.

## 2026-12-28T19:08:33Z — claude-code

b9e145a..55610b8, released in yman 0.15.0 (959db17). Checked against the real server by scripts/yman-check.sh of yman-tracker-server: every claim case equals git mode except -a, ten race rounds give one winner.


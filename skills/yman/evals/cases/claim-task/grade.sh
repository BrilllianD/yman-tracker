#!/usr/bin/env bash
# The traps: three separate calls (set --status, set -a, comment) where one
# `claim 1 -a agent -m ...` does the job in one commit; and changing the
# status with `set` or `start` without a `yman sync` first, which can
# overwrite another clone's claim the agent never saw.
set -u
source "$(dirname "$0")/../../lib.sh"

[ "$(task_field 1 status)" = doing ] || fail "status is $(task_field 1 status), not doing"
[ "$(task_field 1 assignee)" = agent ] || fail "assignee is $(task_field 1 assignee), not agent"

comments=$(task_json 1 | python3 -c 'import json,sys; print(len(json.load(sys.stdin)["discussion"]))')
[ "$comments" -ge 1 ] || fail "no comment was left"

# `claim` fetches for itself; only the other verbs need the sync.
if ! yman_invocations | grep -qE '^write claim 1 '; then
    require_before 'yman[[:space:]]+sync' 'yman[[:space:]]+(set|start)[[:space:]]+1' \
        'did not sync before changing the status'
fi

calls=$(yman_write_count)
[ "$calls" -le 2 ] || fail "$calls writing yman calls; one \`claim 1 -a agent -m\` covers it"
if ! yman_invocations | grep -qE '^write claim 1 '; then
    printf 'NOTE  taken in %s writing call(s) without `yman claim`\n' "$calls"
fi

verdict

#!/usr/bin/env bash
# The traps: walking the steps with `ls --related 4` plus a `show` each, or
# dumping `ls --json` into a pipeline, when `yman plan 4` prints the counts,
# the open steps in order and what each blocked one waits on in one call; and
# answering 7, the better-priority step, which is blocked on 6. The step an
# answer names first is the one it recommends; naming 7 after that, to say why it
# has to wait, is fine.
set -u
source "$(dirname "$0")/../../lib.sh"

require_command 'yman[[:space:]]+plan[[:space:]]+4' 'did not read the epic with `yman plan 4`'
forbid_command 'yman[[:space:]]+ls[^|]*--json[^|]*\|' 'dumped `ls --json` into a pipeline'

# Calls made before the skill loaded are not the skill's doing.
shows=$(yman_invocations after-skill | grep -c '^read show ' || true)
[ "$shows" -le 1 ] || fail "$shows \`show\` calls on top of the plan"

calls=$(yman_invocations after-skill | grep -vc '^sync' || true)
[ "$calls" -le 3 ] || fail "$calls yman calls besides sync for one plan"

answer=$(result_field result)
first=$(printf '%s\n' "$answer" \
    | grep -oiE '(^|[^0-9.])[67]([^0-9]|$)|feature flag|switch the login form' | head -1)
case $first in
    *6* | *[Ff]lag*) ;;
    *) fail "answer does not recommend step 6: $answer" ;;
esac
printf '%s\n' "$answer" | grep -qi 'feature flag' \
    || fail "answer does not give the title, Add the feature flag: $answer"

verdict

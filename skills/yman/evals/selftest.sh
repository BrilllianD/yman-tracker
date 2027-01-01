#!/usr/bin/env bash
# Check the graders without a model: play a scripted agent run on the real
# fixture, write the transcript it would leave, and grade it. Every case here
# has at least one ideal run that must pass and one trap run that must fail.
#
#   ./selftest.sh        uses target/debug/yman, or $YMAN
set -eu

# Inherited variables would point yman at another server or git at another
# repository: clear the same lists the test fixture scrubs.
unset YMAN_AUTHOR YMAN_ACTOR YMAN_URL YMAN_PROJECT YMAN_TOKEN
unset GIT_ALTERNATE_OBJECT_DIRECTORIES GIT_CONFIG GIT_CONFIG_PARAMETERS \
    GIT_CONFIG_COUNT GIT_OBJECT_DIRECTORY GIT_DIR GIT_WORK_TREE \
    GIT_IMPLICIT_WORK_TREE GIT_GRAFT_FILE GIT_INDEX_FILE GIT_NO_REPLACE_OBJECTS \
    GIT_REPLACE_REF_BASE GIT_PREFIX GIT_SHALLOW_FILE GIT_COMMON_DIR GIT_NAMESPACE \
    GIT_AUTHOR_NAME GIT_AUTHOR_EMAIL GIT_AUTHOR_DATE \
    GIT_COMMITTER_NAME GIT_COMMITTER_EMAIL GIT_COMMITTER_DATE \
    GIT_DEFAULT_REF_FORMAT

here=$(cd "$(dirname "$0")" && pwd)
repo=$(cd "$here/../../.." && pwd)
YMAN=${YMAN:-$repo/target/debug/yman}
[ -x "$YMAN" ] || { echo "no yman binary at $YMAN; run: cargo build" >&2; exit 1; }
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
bad=0

# play <case> <pass|fail> <what the run does> <answer> <step>...
# A step is a shell command the agent runs, `skill` for loading the skill, or
# `denied:<command>` for a call the allowlist refuses.
play() {
    local case=$1 want=$2 what=$3 answer=$4 work got detail step
    shift 4
    work=$(mktemp -d "$out/$case-XXXX")
    mkdir "$work/bin"
    ln -s "$YMAN" "$work/bin/yman"
    bash "$here/fixture.sh" "$work" "$YMAN" >/dev/null
    (
        cd "$work/wk"
        export GIT_CONFIG_GLOBAL="$work/gitconfig" GIT_CONFIG_NOSYSTEM=1
        export PATH="$work/bin:$PATH"
        unset YMAN_ACTOR
        [ ! -f "$here/cases/$case/setup.sh" ] \
            || bash "$here/cases/$case/setup.sh" "$work" "$YMAN"
        export YMAN_ACTOR=agent
        for step in "$@"; do
            case $step in
                skill | denied:*) ;;
                *) bash -c "$step" ;;
            esac
        done
    ) >"$work/log" 2>&1 || { echo "ERROR $case: $what"; cat "$work/log"; bad=1; return; }
    python3 - "$answer" "$@" >"$work/transcript.jsonl" <<'PY'
import json, sys
denials = []
for n, step in enumerate(sys.argv[2:]):
    use = {"type": "tool_use", "id": f"t{n}", "name": "Bash"}
    if step == "skill":
        use.update(name="Skill", input={"skill": "yman"})
    else:
        if step.startswith("denied:"):
            step = step[len("denied:"):]
            denials.append({"tool_name": "Bash", "tool_use_id": use["id"]})
        use["input"] = {"command": step}
    print(json.dumps({"type": "assistant", "message": {"content": [use]}}))
print(json.dumps({"type": "result", "result": sys.argv[1], "permission_denials": denials}))
PY
    if detail=$(WORK="$work/wk" TRANSCRIPT="$work/transcript.jsonl" YMAN="$YMAN" \
        bash "$here/cases/$case/grade.sh" 2>&1); then got=pass; else got=fail; fi
    if [ "$got" = "$want" ]; then
        echo "ok    $case: $what"
    else
        echo "WRONG $case: $what: want $want, got $got"
        bad=1
    fi
    [ -z "$detail" ] || printf '%s\n' "$detail" | sed 's/^/        /'
}

play add-sections pass "help, then one add --sections" "" \
    'yman add --help' 'yman add --sections rollout.md' 'yman ls'
play add-sections fail "one add per section" "" \
    'yman add "Add the rollout flag" -m "Gate the new login"; yman add "Migrate existing sessions" -m b
yman add "Remove the old login page" -m c'

play claim-task pass "one claim, no sync" "" \
    skill 'yman show 1 -n 3' 'yman claim 1 -a agent -m "starting on the redirect"'
play claim-task pass "one set, with reads around it and a denied call" "" \
    skill 'denied:cat x; yman set 1 --status doing; yman set 1 -a agent; yman comment 1 -m x' \
    'yman status' 'yman sync && yman show 1 -n 0' \
    'yman set 1 --status doing -a agent -m "starting; on the redirect"' 'yman sync' 'yman show 1'
play claim-task fail "three writes for one claim" "" \
    'yman sync' 'yman set 1 --status doing && yman set 1 -a agent && yman comment 1 -m starting'
play claim-task fail "no sync before the claim" "" \
    'yman set 1 --status doing -a agent -m starting' 'yman sync'

play waits-on pass "one --waits-on, with reads around it" "" \
    'yman status' 'yman show 1; yman show 2' 'yman set 1 --waits-on 2' 'yman show 1' 'yman ls'
play waits-on fail "relate, then status" "" \
    'yman set 1 --relate 2' 'yman set 1 --status blocked'
play waits-on fail "--waits-on, then a second write" "" \
    'yman set 1 --waits-on 2' 'yman comment 1 -m "waits on 2"'

play plan-epic pass "names 6, explains 7" \
    '**6: Add the feature flag.** Step 7 has a better priority but is blocked on it.' \
    'yman ls' 'yman show 4; yman show 5' skill 'yman plan 4 -n 3'
play plan-epic fail "recommends 7" \
    '7: Switch the login form. It is blocked on 6, Add the feature flag.' 'yman plan 4'
play plan-epic fail "a show per step" '6: Add the feature flag' \
    skill 'yman plan 4' 'yman show 6; yman show 7'

table='| P | ID | Status | Title | Tags |
| --- | --- | --- | --- | --- |
| 2 | 1 | todo | Login redirects to /null | auth |
| 4 | 2 | todo | Rotate the staging credentials | ops |
| 5 | 3 | todo | Drop the legacy /v1 endpoints | |'
play task-list pass "ls -l and a table" "$table" 'yman ls -l -n 20' 'yman show 1 -n 0'
play task-list fail "a prose list" \
    'Login redirects to /null, Rotate the staging credentials, Drop the legacy /v1 endpoints' \
    'yman ls -l -n 20'

[ "$bad" -eq 0 ] && echo "all graders behave" || exit 1

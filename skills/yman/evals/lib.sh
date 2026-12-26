#!/usr/bin/env bash
# Grader helpers. Sourced by cases/*/grade.sh, which run with:
#   WORK       the agent's working copy (a git repo with .yman)
#   TRANSCRIPT the stream-json transcript, one JSON object per line
#   YMAN       the yman binary under test
#
# A grader reports by calling `fail <reason>` (repeatable) and exits through
# `verdict`. Anything a grader prints on stdout is quoted in the report.

FAILURES=0

fail() {
    printf 'FAIL  %s\n' "$*"
    FAILURES=$((FAILURES + 1))
}

verdict() {
    [ "$FAILURES" -eq 0 ] || exit 1
    exit 0
}

# Every command the agent passed to the Bash tool, one per line. Newlines
# inside a single command become spaces so one call stays one line. With `ran`,
# calls the allowlist denied are left out.
bash_commands() {
    python3 - "$TRANSCRIPT" "${1:-}" <<'PY'
import json, sys
calls, denied = [], set()
for line in open(sys.argv[1]):
    line = line.strip()
    if not line:
        continue
    try:
        ev = json.loads(line)
    except json.JSONDecodeError:
        continue
    if ev.get("type") == "result":
        denied |= {d.get("tool_use_id") for d in ev.get("permission_denials") or []}
    msg = ev.get("message")
    content = msg.get("content") if isinstance(msg, dict) else None
    for block in content if isinstance(content, list) else []:
        if isinstance(block, dict) and block.get("type") == "tool_use" and block.get("name") == "Bash":
            cmd = (block.get("input") or {}).get("command", "")
            calls.append((block.get("id"), " ".join(cmd.split())))
for call_id, cmd in calls:
    if sys.argv[2] != "ran" or call_id not in denied:
        print(cmd)
PY
}

# Names of every tool the agent invoked, one per line, in order.
tools_used() {
    python3 - "$TRANSCRIPT" <<'PY'
import json, sys
for line in open(sys.argv[1]):
    line = line.strip()
    if not line:
        continue
    try:
        ev = json.loads(line)
    except json.JSONDecodeError:
        continue
    msg = ev.get("message")
    content = msg.get("content") if isinstance(msg, dict) else None
    for block in content if isinstance(content, list) else []:
        if isinstance(block, dict) and block.get("type") == "tool_use":
            print(block.get("name", ""))
PY
}

# A field of the terminating `result` event: total_cost_usd, num_turns, ...
result_field() {
    python3 - "$TRANSCRIPT" "$1" <<'PY'
import json, sys
want = sys.argv[2]
val = ""
for line in open(sys.argv[1]):
    line = line.strip()
    if not line:
        continue
    try:
        ev = json.loads(line)
    except json.JSONDecodeError:
        continue
    if ev.get("type") == "result" and want in ev:
        val = ev[want]
print(val)
PY
}

# Fails when any Bash command matches the extended regex.
forbid_command() {
    local pattern=$1 why=$2 hit
    hit=$(bash_commands | grep -E -- "$pattern" | head -3 || true)
    [ -z "$hit" ] || fail "$why: $hit"
}

# Fails unless some Bash command matches the extended regex.
require_command() {
    local pattern=$1 why=$2
    bash_commands | grep -qE -- "$pattern" || fail "$why (no Bash call matched /$pattern/)"
}

# How many Bash calls invoked yman at all.
yman_call_count() {
    bash_commands | grep -cE '(^|[;&|[:space:]])yman[[:space:]]' || true
}

# Every yman invocation the agent ran, one per line: a kind (`write`, `read` or
# `sync`) and the arguments. Chained commands are split, so three writes in one
# Bash call are three lines. Left out: `--help` calls, which change nothing and
# read no task, and calls the allowlist denied, which never ran. With
# `after-skill`, calls made before the yman skill loaded are left out too; a
# transcript where it never loads (the --no-skill arm) keeps them all.
yman_invocations() {
    python3 - "$TRANSCRIPT" "${1:-}" <<'PY'
import json, re, shlex, sys

WRITES = set("add set claim start done close move cancel reopen prio rm comment attach "
             "detach decide edit init".split())
KEYWORDS = {"do", "then", "else", "!", "{", "time"}

def split(cmd):
    """The simple commands of a shell line, each a list of words."""
    # A heredoc body is data: drop it, keep the line that opens it.
    cmd = re.sub(r"(<<-?\s*(['\"]?)(\w+)\2[^\n]*)\n.*?\n\s*\3(?=\s|\)|$)", r"\1", cmd, flags=re.S)
    lex = shlex.shlex(cmd, posix=True, punctuation_chars=";&|()\n")
    lex.whitespace, lex.commenters = " \t\r", ""
    lex.whitespace_split = True
    try:
        words = list(lex)
    except ValueError:  # an unbalanced quote: split without regard to quoting
        words = re.findall(r"[;&|()\n]+|[^\s;&|()]+", cmd)
    part = []
    for w in words:
        if w and not w.strip(";&|()\n"):
            yield part
            part = []
        else:
            part.append(w)
    yield part

calls, denied, loaded_at = [], set(), None
for line in open(sys.argv[1]):
    try:
        ev = json.loads(line)
    except json.JSONDecodeError:
        continue
    if ev.get("type") == "result":
        denied |= {d.get("tool_use_id") for d in ev.get("permission_denials") or []}
    msg = ev.get("message")
    content = msg.get("content") if isinstance(msg, dict) else None
    for block in content if isinstance(content, list) else []:
        if not isinstance(block, dict) or block.get("type") != "tool_use":
            continue
        args = block.get("input") or {}
        if block.get("name") == "Skill" and args.get("skill", "").split(":")[-1] == "yman":
            loaded_at = len(calls) if loaded_at is None else loaded_at
        elif block.get("name") == "Bash":
            calls.append((block.get("id"), args.get("command", "")))

for call_id, cmd in calls[loaded_at or 0:] if sys.argv[2] == "after-skill" else calls:
    if call_id in denied:
        continue
    for words in split(cmd):
        while words and (words[0] in KEYWORDS or re.match(r"\w+=", words[0])):
            words = words[1:]
        if len(words) < 2 or words[0].split("/")[-1] != "yman":
            continue
        verb, rest = words[1], words[2:]
        if verb == "help" or {"--help", "-h"} & set(words):
            continue
        write = (verb in WRITES
                 or verb == "tags" and rest[:1] in (["rename"], ["rm"])
                 or verb == "state" and rest[:1] == ["set"])
        kind = "write" if write else "sync" if verb == "sync" else "read"
        print(kind, " ".join(" ".join(words[1:]).split()))
PY
}

# How many invocations changed a task or the state. The call caps count these:
# the skill itself asks for a `show` around a status change, so reads are free.
yman_write_count() {
    yman_invocations | grep -c '^write ' || true
}

# One task as JSON, straight out of the tracker under test.
task_json() {
    (cd "$WORK" && "$YMAN" show "$1" --json)
}

# A scalar field of `show --json`, without a JSON parser in the shell.
task_field() {
    task_json "$1" | python3 -c 'import json,sys; print(json.load(sys.stdin)[sys.argv[1]])' "$2"
}

# Fails unless the first Bash command text matching regex A comes before the
# first matching regex B, counting position within a chained line too, so
# `yman sync && yman done 1` passes and the reverse does not.
require_before() {
    local a=$1 b=$2 why=$3 verdict
    verdict=$(bash_commands ran | python3 -c '
import re, sys
# Graders write grep -E patterns; Python spells the one class they use as \s.
ere = lambda s: s.replace("[[:space:]]", r"\s")
text = sys.stdin.read()
a = re.search(ere(sys.argv[1]), text)
b = re.search(ere(sys.argv[2]), text)
if a is None:
    print("missing")
elif b is not None and a.start() > b.start():
    print("late")
' "$a" "$b")
    case "$verdict" in
        missing) fail "$why (no Bash call matched /$a/)" ;;
        late) fail "$why (first /$a/ came after /$b/)" ;;
    esac
}

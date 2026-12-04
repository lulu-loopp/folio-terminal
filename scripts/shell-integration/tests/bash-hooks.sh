#!/usr/bin/env bash
# What `folio.bash` puts on the wire, measured rather than remembered.
#
# Every case below starts a real `bash`, hands it a HOME of its own holding
# fixture startup files, feeds it a line the way a console session does, and
# reads the `OSC 7` and `OSC 133` sequences back out of the streams the shell
# writes them to. Nothing on this machine is read or written outside the
# temporary HOME each case builds: the reader's own `~/.bashrc`, `~/.profile`
# and `~/.bash_profile` are never edited and never read, and `/etc/profile` is
# only ever read — by the shell, on the cases that ask for a login chain.
#
#     bash scripts/shell-integration/tests/bash-hooks.sh
#
# The two load paths are both exercised, because they are two different jobs:
#
#   * `--rcfile <a fixture>` that dot-sources this script, with no
#     `BT_SHELL_INTEGRATION` — the *hand installed* copy, dot-sourced by a
#     reader out of their own `~/.bashrc`;
#   * `--rcfile <the script itself>` with `BT_SHELL_INTEGRATION` set — the
#     *launch* path, where this file is responsible for the startup chain the
#     flag displaced, and the value of the flag says which chain that is.
#
# **Which bash.** The cases run the `bash` on `PATH`, and the script supports
# every bash from 3.2 (macOS's `/bin/bash`) on. Three things differ by version,
# and the cases that touch them say what each version owes:
#
#   * an array `PROMPT_COMMAND` is a list of hooks from 5.1; an older bash runs
#     element 0 alone, and the script chains it as the scalar it is there;
#   * `PS0` exists from 4.4: there the `133;C` is printed when the line is read,
#     before any of it runs (a line that starts with a subshell included), and
#     an empty line is no command; before 4.4 the mark comes from the DEBUG
#     trap, which does not fire for a subshell, and every prompt takes a number;
#   * nothing else — the startup chain, the trap and the status are the same.
#
# The harness itself is POSIX `sed`/`awk`/`tr`, so it runs on GNU and BSD alike.

set -u

here=$(cd -- "$(dirname -- "$0")" && pwd)
script=${1:-$here/../folio.bash}
[ -f "$script" ] || { printf 'no such script: %s\n' "$script" >&2; exit 2; }
script=$(cd -- "$(dirname -- "$script")" && pwd)/$(basename -- "$script")

# The version of the bash under test (the one on `PATH`, which need not be the
# one running this file), as `major minor`.
subject=$(env -i PATH="$PATH" bash -c 'printf "%s %s" "${BASH_VERSINFO[0]}" "${BASH_VERSINFO[1]}"')
subject_major=${subject% *}
subject_minor=${subject#* }

# Whether the bash under test is at least `major.minor`.
bash_at_least() {
    [ "$subject_major" -gt "$1" ] ||
        { [ "$subject_major" -eq "$1" ] && [ "$subject_minor" -ge "$2" ]; }
}

work=${TMPDIR:-/tmp}/folio-bash-hooks-$$
mkdir -p "$work" || exit 2
trap 'rm -rf "$work"' EXIT
transcript=$work/transcript

failures=0
checked=0

# One case's markers, in the order the shell wrote them: the payload of every
# `OSC 7` and `OSC 133`, one per line, and nothing else. `OSC 0` titles and the
# colours a prompt is drawn with are not under test and are dropped here. The
# directory a case is run from is not either, so `7;<uri>` is reported as `7`.
#
# The prompt's own A and B travel with `PS1`, which bash writes to stderr, while
# `printf` writes C, D and the directory to stdout — so the order the reader's
# terminal sees is the order of the two streams merged, which is what each case
# captures.
#
# BEL is spelled as the byte itself: `\a` in a bracket is GNU `sed`'s alone.
bel=$(printf '\007')
markers() {
    tr '\033' '\n' < "$transcript" |
        sed -n "s/^\]\(7;[^$bel]*\)$bel.*/\1/p;s/^\]\(133;[^$bel]*\)$bel.*/\1/p" |
        sed 's/^7;.*/7/' |
        awk '
            { lines[NR] = $0 }
            END {
                count = NR
                # Cygwin Bash 5.3 can redraw PS1 once after the final prompt
                # hook when stdin reaches EOF. It has no OSC 7, C, or D and
                # therefore is not a command region; discard only that exact
                # terminal orphan pair.
                if (count >= 4 && lines[count - 3] == "133;A" &&
                        lines[count - 2] == "133;B" &&
                        lines[count - 1] == "133;A" && lines[count] == "133;B") {
                    count -= 2
                }
                for (i = 1; i <= count; i++) print lines[i]
            }
        '
}

# Run one bash with `home` as its whole world, `rcfile` as its startup file and
# the remaining arguments as the lines a reader types.
#
# `env -i` is deliberate: the case's environment is exactly what it names, so a
# variable this session happens to carry cannot decide what the case measures.
# `PATH` is the one thing carried over, because a shell with no `PATH` cannot
# run the `sed` and `grep` its own startup files call.
run_case() {
    local home=$1 rcfile=$2 marker=$3
    shift 3
    if [ -n "$marker" ]; then
        printf '%s\n' "$@" | env -i HOME="$home" TERM=dumb PATH="$PATH" \
            BT_SHELL_INTEGRATION="$marker" \
            bash --rcfile "$rcfile" -i > "$transcript" 2>&1
    else
        printf '%s\n' "$@" | env -i HOME="$home" TERM=dumb PATH="$PATH" \
            bash --rcfile "$rcfile" -i > "$transcript" 2>&1
    fi
}

expect() {
    local name=$1 want=$2 got=$3
    checked=$((checked + 1))
    if [ "$want" != "$got" ]; then
        failures=$((failures + 1))
        printf 'FAIL %s\n' "$name" >&2
        printf '    expected: %s\n' "$(printf '%s' "$want" | tr '\n' '|')" >&2
        printf '    actual:   %s\n' "$(printf '%s' "$got" | tr '\n' '|')" >&2
    fi
}

# The trace one command typed at one prompt is owed: the prompt that offered it,
# the region the command opened, and the prompt that closed it.
one_command_trace='7
133;A
133;B
133;C;folio=1
133;D;0
7
133;A
133;B'

# ---------------------------------------------------------------------------
# R3-5 — an array-valued PROMPT_COMMAND (bash 5.1 and later)
#
# The reader's hooks run **once** per prompt, and the `133;C` that opens a
# command region belongs to the command the reader typed, not to a prompt hook
# that happened to run after the region was declared open. Before 5.1 bash runs
# element 0 alone, with or without this file, and the region is the same.
# ---------------------------------------------------------------------------
case_array_prompt_command() {
    local home=$work/array
    rm -rf "$home"; mkdir -p "$home"
    cat > "$home/rc" <<EOF
PS1='\$ '
mark_one() { printf 'HOOK1\n'; }
mark_two() { printf 'HOOK2\n'; }
PROMPT_COMMAND=(mark_one mark_two)
. '$script'
EOF
    run_case "$home" "$home/rc" '' 'echo RUN'
    expect 'R3-5 an array PROMPT_COMMAND keeps one region per command' \
        "$one_command_trace" "$(markers)"
    if bash_at_least 5 1; then
        expect 'R3-5 an array PROMPT_COMMAND runs each hook once per prompt' \
            'HOOK1,HOOK2,HOOK1,HOOK2,' "$(grep -a -o 'HOOK[12]' "$transcript" | tr '\n' ',')"
    else
        expect 'R3-5 before 5.1, element 0 of the array runs once per prompt' \
            'HOOK1,HOOK1,' "$(grep -a -o 'HOOK[12]' "$transcript" | tr '\n' ',')"
    fi
}

# The scalar form has to keep behaving exactly as it did, because it is what
# every bash before 5.1 has and what most readers still write.
case_scalar_prompt_command() {
    local home=$work/scalar
    rm -rf "$home"; mkdir -p "$home"
    cat > "$home/rc" <<EOF
PS1='\$ '
mark_one() { printf 'HOOK1\n'; }
PROMPT_COMMAND='mark_one'
. '$script'
EOF
    run_case "$home" "$home/rc" '' 'echo RUN'
    expect 'R3-5 a scalar PROMPT_COMMAND is still chained and still marked once' \
        "$one_command_trace" "$(markers)"
    expect 'R3-5 a scalar PROMPT_COMMAND runs once per prompt' \
        '2' "$(grep -o 'HOOK1' "$transcript" | wc -l | tr -d ' ')"
}

# The status a command left has to survive both halves of the split: `D` carries
# it, and the reader's own hook is handed it as though this file were not here.
case_exit_status_through_the_chain() {
    local home=$work/status
    rm -rf "$home"; mkdir -p "$home"
    cat > "$home/rc" <<EOF
PS1='\$ '
saw() { printf 'SAW[%s]
' "\$?"; }
PROMPT_COMMAND=(saw)
. '$script'
EOF
    run_case "$home" "$home/rc" '' 'sh -c "exit 7"' 'true'
    expect 'R3-5 the D mark carries the status of the command it closes'         '133;D;7
133;D;0' "$(markers | grep '^133;D')"
    expect "R3-5 the reader's own hook is handed that status too"         'SAW[7],SAW[0],'         "$(grep -a -o 'SAW\[[0-9]*\]' "$transcript" | tail -n +2 | tr '
' ',')"
}

# ---------------------------------------------------------------------------
# R3-8 — the startup chain this file is responsible for
#
# `--init-file` displaces exactly one file, and which one depends on the mode
# the pane asked for. An interactive shell that is not a login shell reads
# `~/.bashrc` and nothing else; a login shell reads `/etc/profile` and then the
# first of `~/.bash_profile`, `~/.bash_login`, `~/.profile` — and not
# `~/.bashrc`.
# ---------------------------------------------------------------------------
chain_home() {
    local home=$1
    rm -rf "$home"; mkdir -p "$home"
    printf 'printf "BASHRC\\n"\n' > "$home/.bashrc"
    printf 'printf "BASH_PROFILE\\n"\n' > "$home/.bash_profile"
    printf 'printf "BASH_LOGIN\\n"\n' > "$home/.bash_login"
    printf 'printf "PROFILE\\n"\n' > "$home/.profile"
}

chain_read() {
    grep -E '^(BASHRC|BASH_PROFILE|BASH_LOGIN|PROFILE)$' "$transcript" | tr '\n' ','
}

case_chain_interactive() {
    local home=$work/chain-interactive
    chain_home "$home"
    run_case "$home" "$script" 'interactive' 'exit'
    expect 'R3-8 an interactive shell that is not a login shell reads ~/.bashrc alone' \
        'BASHRC,' "$(chain_read)"
}

case_chain_login() {
    local home=$work/chain-login
    chain_home "$home"
    run_case "$home" "$script" 'login' 'exit'
    expect 'R3-8 a login shell reads the first of the profile files and not ~/.bashrc' \
        'BASH_PROFILE,' "$(chain_read)"
}

case_chain_login_falls_through() {
    local home=$work/chain-login-tail
    chain_home "$home"
    rm -f "$home/.bash_profile" "$home/.bash_login"
    run_case "$home" "$script" 'login' 'exit'
    expect 'R3-8 a login shell with no ~/.bash_profile falls to ~/.profile' \
        'PROFILE,' "$(chain_read)"
}

# ---------------------------------------------------------------------------
# R3-17 — reading the DEBUG trap that was already there
#
# The reader's own trap is kept and run, and the shell keeps its own positional
# parameters: a file that is dot-sourced may not take a script's arguments away.
# ---------------------------------------------------------------------------
case_previous_debug_trap() {
    local home=$work/debug-trap
    rm -rf "$home"; mkdir -p "$home"
    cat > "$home/rc" <<EOF
PS1='\$ '
theirs() { printf 'THEIRS\n'; }
trap 'theirs' DEBUG
set -- alpha beta gamma
. '$script'
printf 'ARGV[%s]\n' "\$*"
EOF
    run_case "$home" "$home/rc" '' 'echo RUN'
    # After the file has been read, not before it: the trap ran on its own until
    # this file installed one, so the only evidence that it was *kept* is a run
    # from after the install — the `ARGV` line the fixture prints as its last act.
    local kept
    kept=$(awk '/^ARGV\[/ { seen = 1; next } seen && /THEIRS/ { n++ }
        END { print (n > 0 ? "kept" : "lost") }' "$transcript")
    expect 'R3-17 the trap that was already installed still runs' 'kept' "$kept"
    expect 'R3-17 chaining the trap does not cost the command mark' \
        '1' "$(markers | grep -c '^133;C;folio=1$')"
}

# The same, in a session that has `set -T` on — the one setting that makes bash
# put the DEBUG trap in effect inside a call frame, and therefore the one that
# reaches the second half of this row: the read did find the trap there, and it
# recovered the command by writing the shell's own positional parameters.
case_previous_debug_trap_functrace() {
    local home=$work/debug-trap-functrace
    rm -rf "$home"; mkdir -p "$home"
    cat > "$home/rc" <<EOF
PS1='\$ '
set -T
theirs() { printf 'THEIRS\n'; }
trap 'theirs' DEBUG
set -- alpha beta gamma
. '$script'
printf 'ARGV[%s]\n' "\$*"
EOF
    run_case "$home" "$home/rc" '' 'echo RUN'
    expect 'R3-17 the shell keeps its own positional parameters' \
        'ARGV[alpha beta gamma]' \
        "$(grep -a -m1 -o 'ARGV\[[^]]*\]' "$transcript")"
    local kept
    kept=$(awk '/^ARGV\[/ { seen = 1; next } seen && /THEIRS/ { n++ }
        END { print (n > 0 ? "kept" : "lost") }' "$transcript")
    expect 'R3-17 the trap is kept under functrace too' 'kept' "$kept"
}

# ---------------------------------------------------------------------------
# C1 — the command number (the session-identity note's §2.6)
#
# Each command the reader runs is numbered from 1, on its `133;C` and in its
# own environment as `FOLIO_COMMAND`, before it starts: what an agent started by
# the command, and that agent's hooks, inherit. A prompt hook running between
# two commands is not given one: it still holds the number of the command it
# follows.
# ---------------------------------------------------------------------------
case_command_number() {
    local home=$work/number
    rm -rf "$home"; mkdir -p "$home"
    cat > "$home/rc" <<EOF
PS1='\$ '
mark_one() { printf 'HOOK[%s]\n' "\${FOLIO_COMMAND-none}"; }
PROMPT_COMMAND=(mark_one)
. '$script'
EOF
    run_case "$home" "$home/rc" '' 'sh -c '\''printf "SEEN[%s]\n" "$FOLIO_COMMAND"'\''' \
        'sh -c '\''printf "SEEN[%s]\n" "$FOLIO_COMMAND"'\'''
    expect 'C1 each command is numbered on its own 133;C, from 1' \
        '133;C;folio=1
133;C;folio=2' "$(markers | grep '^133;C')"
    expect 'C1 the command itself inherits its number' \
        'SEEN[1],SEEN[2],' "$(grep -a -o 'SEEN\[[0-9]*\]' "$transcript" | tr '\n' ',')"
    # The first prompt runs before any command, each later one after the command
    # it follows and still holding its number: nothing is numbered twice.
    expect 'C1 a prompt hook between commands takes no number of its own' \
        'HOOK[none],HOOK[1],HOOK[2],' \
        "$(grep -a -o 'HOOK\[[^]]*\]' "$transcript" | tr '\n' ',')"
}

# A line that starts with a subshell (review T-05-05B item 3): the DEBUG trap
# does not fire before it, so the number is the prompt's to give. Every bash
# gives the subshell's command its own number, on its `133;C` and in its
# environment; from 4.4 the mark is printed when the line is read, so it
# precedes the subshell's output as it does for any line. Before 4.4 the mark
# comes from the first command the prompt hook runs, after that output.
case_subshell_number() {
    local home=$work/subshell
    rm -rf "$home"; mkdir -p "$home"
    cat > "$home/rc" <<EOF
PS1='\$ '
. '$script'
EOF
    run_case "$home" "$home/rc" '' \
        '( sh -c '\''printf "SEEN[%s]\n" "$FOLIO_COMMAND"'\'' )' \
        'sh -c '\''printf "SEEN[%s]\n" "$FOLIO_COMMAND"'\'''
    expect 'C1 a command in a subshell inherits its own number' \
        'SEEN[1],SEEN[2],' "$(grep -a -o 'SEEN\[[0-9]*\]' "$transcript" | tr '\n' ',')"
    expect 'C1 a subshell line is numbered on its 133;C like any other' \
        '133;C;folio=1
133;C;folio=2' "$(markers | grep '^133;C')"
    expect 'C1 a subshell line is closed by its D' \
        '133;D;0
133;D;0' "$(markers | grep '^133;D')"
    if bash_at_least 4 4; then
        # The two streams are one file: what was written first is earlier in it,
        # and `grep -o` reports its matches in the order they stand there.
        local order
        order=$(grep -a -o -e '133;C;folio=1' -e 'SEEN\[[0-9]*\]' "$transcript" | head -n 1)
        expect "C1 a subshell line's mark precedes the subshell's output" \
            '133;C;folio=1' "$order"
    fi
}

# An empty line. From 4.4 it is no command: `PS0` is not printed for it, so it
# takes no number and draws no region. Before 4.4 the DEBUG trap cannot tell it
# from a command, and it is marked and numbered as one, as it was before
# numbering.
case_empty_line_number() {
    local home=$work/empty
    rm -rf "$home"; mkdir -p "$home"
    cat > "$home/rc" <<EOF
PS1='\$ '
. '$script'
EOF
    run_case "$home" "$home/rc" '' \
        'sh -c '\''printf "SEEN[%s]\n" "$FOLIO_COMMAND"'\''' \
        '' \
        'sh -c '\''printf "SEEN[%s]\n" "$FOLIO_COMMAND"'\'''
    if bash_at_least 4 4; then
        expect 'C1 an empty line takes no number' \
            'SEEN[1],SEEN[2],' "$(grep -a -o 'SEEN\[[0-9]*\]' "$transcript" | tr '\n' ',')"
        expect 'C1 an empty line draws no region' \
            '133;C;folio=1
133;C;folio=2' "$(markers | grep '^133;C')"
    else
        expect 'C1 before 4.4 an empty line takes a number' \
            'SEEN[1],SEEN[3],' "$(grep -a -o 'SEEN\[[0-9]*\]' "$transcript" | tr '\n' ',')"
        expect 'C1 before 4.4 an empty line is marked as a command' \
            '133;C;folio=1
133;C;folio=2
133;C;folio=3' "$(markers | grep '^133;C')"
    fi
}

# `promptvars` off: `PS0` is printed and not expanded, so it cannot say a line
# was read; the script marks that shell the way it marks a bash before 4.4.
case_promptvars_off() {
    bash_at_least 4 4 || return 0
    local home=$work/promptvars
    rm -rf "$home"; mkdir -p "$home"
    cat > "$home/rc" <<EOF
PS1='\$ '
shopt -u promptvars
. '$script'
EOF
    run_case "$home" "$home/rc" '' \
        'sh -c '\''printf "SEEN[%s]\n" "$FOLIO_COMMAND"'\''' \
        'sh -c '\''printf "SEEN[%s]\n" "$FOLIO_COMMAND"'\'''
    expect 'C1 with promptvars off each command is still numbered once' \
        '133;C;folio=1
133;C;folio=2' "$(markers | grep '^133;C')"
    expect 'C1 with promptvars off the command inherits its number' \
        'SEEN[1],SEEN[2],' "$(grep -a -o 'SEEN\[[0-9]*\]' "$transcript" | tr '\n' ',')"
}

# A reader's strict shell (review T-05-05B, second pass): `set -u`, `set -e` and
# `pipefail` in effect at the prompt. Nothing this file expands at a prompt, in
# `PS0` or in its traps may be an unset name or a failing pipeline: each command
# is still numbered and closed, and the shell says nothing about this file.
case_strict_shell() {
    local options=$1 home=$work/strict
    rm -rf "$home"; mkdir -p "$home"
    cat > "$home/rc" <<EOF
PS1='\$ '
. '$script'
$options
EOF
    run_case "$home" "$home/rc" '' \
        'sh -c '\''printf "SEEN[%s]\n" "$FOLIO_COMMAND"'\''' \
        '( sh -c '\''printf "SEEN[%s]\n" "$FOLIO_COMMAND"'\'' )' \
        'true | true'
    expect "C1 under '$options' the shell reports no error from the integration" \
        '0' "$(grep -a -c -i 'unbound variable\|bad substitution\|syntax error' "$transcript")"
    expect "C1 under '$options' each command is numbered on its 133;C" \
        '133;C;folio=1
133;C;folio=2
133;C;folio=3' "$(markers | grep '^133;C')"
    expect "C1 under '$options' each command inherits its number" \
        'SEEN[1],SEEN[2],' "$(grep -a -o 'SEEN\[[0-9]*\]' "$transcript" | tr '\n' ',')"
    expect "C1 under '$options' each command is closed" \
        '133;D;0
133;D;0
133;D;0' "$(markers | grep '^133;D')"
}

case_command_number
case_strict_shell 'set -u'
case_strict_shell 'set -eu'
case_strict_shell 'set -o pipefail'
case_strict_shell 'set -euo pipefail'
case_subshell_number
case_empty_line_number
case_promptvars_off
case_array_prompt_command
case_scalar_prompt_command
case_exit_status_through_the_chain
case_chain_interactive
case_chain_login
case_chain_login_falls_through
case_previous_debug_trap
case_previous_debug_trap_functrace

if [ "$failures" -gt 0 ]; then
    printf '%s of %s bash-hook checks disagree with folio.bash (bash %s.%s).\n' \
        "$failures" "$checked" "$subject_major" "$subject_minor" >&2
    exit 1
fi
printf '%s bash-hook checks agree (bash %s.%s).\n' "$checked" "$subject_major" "$subject_minor"

#!/usr/bin/env bash
set -u

BIN=${1:-/home/nvidia/DataRelay-cli-final/target/debug/datarelay-engine}
CFG=${2:-/home/nvidia/DataRelay-cli-final/config/thermal-demo.json}
PORT=${PORT:-15001}
TMP=${TMPDIR:-/tmp}/datarelay-cli-lifecycle.$$
mkdir -p "$TMP"
trap 'rm -rf "$TMP"' EXIT

failures=0
record() {
    local name=$1
    shift
    set +e
    "$@" >"$TMP/$name.stdout" 2>"$TMP/$name.stderr"
    local rc=$?
    set -e
    printf 'CASE=%s RC=%s\n' "$name" "$rc"
    printf '%s_STDOUT<<\n' "$name"
    cat "$TMP/$name.stdout"
    printf '%s_STDOUT>>\n' "$name"
    printf '%s_STDERR<<\n' "$name"
    cat "$TMP/$name.stderr"
    printf '%s_STDERR>>\n' "$name"
    printf '%s_RC=%s\n' "$name" "$rc"
    return "$rc"
}

assert_rc() {
    local name=$1 expected=$2 actual=$3
    if [ "$actual" -ne "$expected" ]; then
        printf 'ASSERT_FAIL %s expected_rc=%s actual_rc=%s\n' "$name" "$expected" "$actual"
        failures=$((failures + 1))
    else
        printf 'ASSERT_PASS %s rc=%s\n' "$name" "$actual"
    fi
}

assert_output() {
    local name=$1 pattern=$2
    if grep -Fq "$pattern" "$TMP/$name.stdout" "$TMP/$name.stderr"; then
        printf 'ASSERT_PASS %s contains=%s\n' "$name" "$pattern"
    else
        printf 'ASSERT_FAIL %s missing=%s\n' "$name" "$pattern"
        failures=$((failures + 1))
    fi
}

assert_no_listener() {
    if ss -ltn 2>/dev/null | grep -Eq ":${PORT}([[:space:]]|$)"; then
        printf 'ASSERT_FAIL port_%s still_listening\n' "$PORT"
        failures=$((failures + 1))
    else
        printf 'ASSERT_PASS port_%s released\n' "$PORT"
    fi
}

printf 'LIFECYCLE_BEGIN bin=%s config=%s port=%s\n' "$BIN" "$CFG" "$PORT"

record version "$BIN" --version
version_rc=$?
assert_rc version 0 "$version_rc"
assert_output version 'datarelay-engine'

record check_valid "$BIN" --check-config "$CFG"
check_valid_rc=$?
assert_rc check_valid 0 "$check_valid_rc"
assert_output check_valid 'CONFIG_OK'

invalid="$TMP/invalid.json"
printf '{"schema_version":99}\n' >"$invalid"
record check_invalid "$BIN" --check-config "$invalid"
check_invalid_rc=$?
assert_rc check_invalid 2 "$check_invalid_rc"
assert_output check_invalid 'configuration rejected'

record timeout "$BIN" --config "$CFG" --run-for-ms 200
timeout_rc=$?
assert_rc timeout 0 "$timeout_rc"
assert_output timeout 'SHUTDOWN_COMPLETE joined=true'
assert_no_listener

record rebind "$BIN" --config "$CFG" --run-for-ms 100
rebind_rc=$?
assert_rc rebind 0 "$rebind_rc"
assert_output rebind 'SHUTDOWN_COMPLETE joined=true'
assert_no_listener

set +e
"$BIN" --config "$CFG" >"$TMP/sigterm.stdout" 2>"$TMP/sigterm.stderr" &
pid=$!
sleep 0.25
kill -TERM "$pid"
kill_rc=$?
wait "$pid"
sigterm_rc=$?
set -e
printf 'CASE=sigterm PID=%s KILL_RC=%s RC=%s\n' "$pid" "$kill_rc" "$sigterm_rc"
printf 'sigterm_STDOUT<<\n'
cat "$TMP/sigterm.stdout"
printf 'sigterm_STDOUT>>\n'
printf 'sigterm_STDERR<<\n'
cat "$TMP/sigterm.stderr"
printf 'sigterm_STDERR>>\n'
assert_rc sigterm_kill 0 "$kill_rc"
assert_rc sigterm 0 "$sigterm_rc"
if grep -Fq 'SHUTDOWN_SIGNAL signal=SIGTERM' "$TMP/sigterm.stdout" && grep -Fq 'SHUTDOWN_COMPLETE joined=true' "$TMP/sigterm.stdout"; then
    printf 'ASSERT_PASS sigterm_shutdown_markers\n'
else
    printf 'ASSERT_FAIL sigterm_shutdown_markers\n'
    failures=$((failures + 1))
fi
assert_no_listener

if [ "$failures" -eq 0 ]; then
    printf 'LIFECYCLE_RESULT=PASS\n'
else
    printf 'LIFECYCLE_RESULT=FAIL failures=%s\n' "$failures"
fi
exit "$failures"

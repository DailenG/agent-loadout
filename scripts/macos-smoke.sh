#!/usr/bin/env bash
# Smoke test of a built macOS app bundle (.github/workflows/macos-app.yml).
#
#   scripts/macos-smoke.sh <Surjection.app> <out-dir> <expected-version>
#
# Every program runs with a cleared environment that sees only a throwaway
# folder: HOME (and CFFIXED_USER_HOME, which Foundation and WebKit use for
# ~/Library) is a fresh temp home and SURJECTION_HOME a fresh data folder, the
# way the CLI tests isolate a run (surjection-testkit TempHome::command). No
# client config, keyring entry or data folder of the runner user is read or
# written.
#
# Checks: the bundle ships surjection, surject and the loadout shim; both CLIs
# print the expected version; `surject doctor` finds no problems and creates
# nothing; the app stays up for SMOKE_SECONDS (default 30), its frontend calls
# the backend (ipc.start lines in the log), the log has no outcome=error line,
# stderr has no panic, and neither the log nor `surject doctor --report` holds
# an absolute home path; the runner user's own data folder is not created.
#
# Writes to <out-dir>: screenshot.png (screencapture -x), app-stdout.log,
# app-stderr.log, surjection.log (the data folder's log), doctor-paths.txt and
# doctor-report.txt. Every check runs; the exit status is 1 when any failed.

set -euo pipefail

app=${1:?usage: macos-smoke.sh <Surjection.app> <out-dir> <expected-version>}
out=${2:?usage: macos-smoke.sh <Surjection.app> <out-dir> <expected-version>}
version=${3:?usage: macos-smoke.sh <Surjection.app> <out-dir> <expected-version>}
seconds=${SMOKE_SECONDS:-30}

failures=0
fail() {
  echo "::error::$*"
  failures=$((failures + 1))
}

mkdir -p "$out"
out=$(cd "$out" && pwd -P)
app=$(cd "$app" && pwd -P)
bin="$app/Contents/MacOS"

# The real profile, before HOME is replaced: only used to check that the run
# left it alone.
real_data="$HOME/Library/Application Support/Surjection"
real_data_existed=false
if [ -e "$real_data" ]; then
  real_data_existed=true
fi

# pwd -P: /var is /private/var, and the log redacts the resolved spelling.
root=$(mktemp -d "${RUNNER_TEMP:-${TMPDIR:-/tmp}}/surjection-smoke.XXXXXX")
root=$(cd "$root" && pwd -P)
home="$root/home"
data="$root/data"
tmp="$root/tmp"
mkdir -p "$home/Library/Application Support" "$home/Library/Caches" \
  "$home/Library/Preferences" "$tmp"

clean_env=(
  "HOME=$home"
  "CFFIXED_USER_HOME=$home"
  "SURJECTION_HOME=$data"
  "TMPDIR=$tmp/"
  "PATH=/usr/bin:/bin:/usr/sbin:/sbin"
  "USER=${USER:-runner}"
  "LOGNAME=${LOGNAME:-${USER:-runner}}"
  "SHELL=/bin/zsh"
  "LANG=en_US.UTF-8"
)
run() {
  env -i "${clean_env[@]}" "$@"
}

pid=
stop_app() {
  if [ -n "$pid" ] && kill -0 "$pid" 2>/dev/null; then
    kill -TERM "$pid" 2>/dev/null || true
    for _ in $(seq 1 10); do
      kill -0 "$pid" 2>/dev/null || break
      sleep 1
    done
    if kill -0 "$pid" 2>/dev/null; then
      echo "the app did not exit on SIGTERM; sending SIGKILL"
      kill -KILL "$pid" 2>/dev/null || true
    fi
    wait "$pid" 2>/dev/null || true
  fi
  pid=
}
trap stop_app EXIT

echo "== bundle"
for b in surjection surject loadout; do
  if [ ! -x "$bin/$b" ]; then
    fail "the bundle has no Contents/MacOS/$b"
  fi
done
ls -la "$bin"
if [ "$failures" -ne 0 ]; then
  exit 1
fi
codesign -dv "$app" 2>&1 || true
if ! codesign --verify --deep --strict "$app"; then
  fail "codesign --verify --deep --strict failed for the (ad-hoc signed) bundle"
fi

echo "== CLI"
got=$(run "$bin/surject" --version) || fail "surject --version failed"
echo "$got"
if [ "$got" != "surject $version" ]; then
  fail "surject --version printed '$got', expected 'surject $version'"
fi
# The legacy shim forwards to the sibling surject.
got=$(run "$bin/loadout" --version) || fail "loadout (shim) --version failed"
echo "$got"
case "$got" in
  *"$version"*) ;;
  *) fail "loadout --version printed '$got', expected version $version" ;;
esac

if ! run "$bin/surject" doctor; then
  fail "surject doctor failed"
fi
doc=$(run "$bin/surject" --json doctor --paths) || fail "surject --json doctor --paths failed"
echo "$doc" > "$out/doctor-paths.txt"
if [ "$(jq -c '.findings' <<<"$doc")" != "[]" ]; then
  fail "surject doctor reports findings: $(jq -c '.findings' <<<"$doc")"
fi
if [ -e "$data" ]; then
  fail "surject doctor created SURJECTION_HOME"
fi

# A log is written only into an existing data folder (it never creates one),
# so the app gets an empty folder, like a first run after `mkdir`.
mkdir -p "$data"

echo "== app"
run "$bin/surjection" >"$out/app-stdout.log" 2>"$out/app-stderr.log" &
pid=$!
echo "started pid $pid; waiting ${seconds}s"
alive=true
for _ in $(seq 1 "$seconds"); do
  if ! kill -0 "$pid" 2>/dev/null; then
    alive=false
    break
  fi
  sleep 1
done
if [ "$alive" = true ]; then
  echo "the app is running after ${seconds}s"
  if ! screencapture -x "$out/screenshot.png"; then
    echo "::warning::screencapture failed (no screen recording access on this runner?)"
  fi
else
  status=0
  wait "$pid" || status=$?
  pid=
  fail "the app exited within ${seconds}s (status $status)"
fi
stop_app

echo "== app stderr (last 50 lines)"
tail -n 50 "$out/app-stderr.log" || true
if grep -n "panicked" "$out/app-stderr.log"; then
  fail "the app panicked (app-stderr.log)"
fi

echo "== log"
log="$data/logs/surjection.log"
if [ -f "$log" ]; then
  cp "$log" "$out/surjection.log"
  cat "$log"
  if ! grep -q " app pid=.* ipc\.start " "$log"; then
    fail "the log has no ipc.start line from the app: the frontend never called the backend"
  fi
  if grep -n "outcome=error" "$log"; then
    fail "the log has outcome=error lines (above)"
  fi
  if grep -nF -e "/Users/" -e "$root" "$log"; then
    fail "the log holds an absolute home or temp path (above); folders must appear as ~ or <SURJECTION_HOME>"
  fi
else
  fail "the app wrote no log ($log)"
fi

echo "== doctor --report"
if run "$bin/surject" doctor --report > "$out/doctor-report.txt"; then
  if grep -nF -e "/Users/" -e "$root" "$out/doctor-report.txt"; then
    fail "surject doctor --report holds an absolute home or temp path (above)"
  fi
else
  fail "surject doctor --report failed"
fi

if [ "$real_data_existed" = false ] && [ -e "$real_data" ]; then
  fail "the run created the runner user's own data folder ($real_data)"
fi

if [ "$failures" -ne 0 ]; then
  echo "$failures check(s) failed"
  exit 1
fi
echo "smoke test passed"

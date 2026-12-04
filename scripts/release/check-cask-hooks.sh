#!/bin/sh
#
# The cask's hooks, installed with Homebrew (0.4.6 ticket U-2).
#
# usage: check-cask-hooks.sh <Folio-<version>-macos-arm64.dmg>
#
# `packaging/homebrew/folio.rb` is rendered with a `file://` URL to the image
# given, put in a scratch tap, and taken through what the cask promises
# (docs/RELEASING.md, "Distribution manifests"):
#
#   1. `brew install --cask`: `postflight_steps` wrote the marker attribute
#      `io.github.lulu-loopp.folio.install` on the installed bundle and the
#      Caskroom attribute `io.github.lulu-loopp.folio.caskroom` naming
#      `$(brew --caskroom)/folio`
#      (0.4.8 D1: where Folio reads which app Homebrew installed), and a Folio
#      started from it says in `diagnostics.log` that it is managed by homebrew
#      (with no uninstall hook: E-10).
#   2. `brew upgrade --cask` to a bumped version, and `brew reinstall --cask`:
#      the marker and the Caskroom attribute are there after each
#      (`postflight_steps` write them again), and
#      Folio's cleanup did not run (a planted update entrance is still there).
#   3. plain `brew uninstall --cask`: the app is gone and the cleanup did not
#      run — the consequence of `uninstall_hook: false`, recorded.
#   4. `brew uninstall --cask --zap` while that Folio runs: the door refuses
#      with exit 2 and the zap stops on it (`must_succeed: true`): brew fails,
#      the door said why, its marks and the data folder are there, and the
#      cask is still installed. Since Homebrew 7.0.10 the zap's `script:` runs
#      before the app is removed, through the Caskroom's link to it, so the
#      app is there too; before, it ran after the app was moved back into the
#      Caskroom. The run prints which.
#   5. `brew uninstall --cask --zap` with Folio closed: the door ran, the
#      planted entrance is gone, and the data folder, a planted remover's
#      folder (`Folio-uninstall`) and a planted update home beside the app
#      (`.Folio.app.folio-update`, recorded in the data folder's
#      `update-homes.json` as an update records it) are gone. On Homebrew
#      7.0.10 and later the door leaves that home, whose app is still there,
#      and the cask's `trash:` takes it after the app is removed; on an older
#      Homebrew the door removes it. The run prints which order this Homebrew
#      took.
#
# **Nothing of this account is touched but its Trash.** Every brew command and
# the Folio it starts run with HOME pointed at a scratch folder, so the cleanup
# door's account-wide rows (LaunchAgents, agent hooks, shell profiles) and the
# zap's `~/Library/Application Support/Folio` are the scratch folder's. The app
# is installed with `--appdir` into the scratch folder, never /Applications. The
# scratch tap is removed at the end. A zap's `trash:` goes through the system's
# trash, which is this account's `~/.Trash` whatever HOME says, so what steps 4
# and 5 trash lands there (the 0.4.10 rehearsal saw it). It refuses to start
# where a cask named `folio` is already installed: that is somebody's Folio,
# and a second one of the same token cannot be installed beside it.
#
# The planted entrance is a plist named as the update's entrance is
# (`io.github.lulu-loopp.folio.update-` and eight hex digits), in the scratch
# home's LaunchAgents; the door's sweep removes it (`launch_agent::sweep`).
#
# Homebrew refuses a cask from a file path unless HOMEBREW_DEVELOPER is set, so
# the cask goes into a tap made with `brew tap-new --no-git`. The image is
# quarantined by Homebrew as any download is; macOS may ask once before the
# first start.

set -eu

[ $# -eq 1 ] || { echo "usage: check-cask-hooks.sh <Folio-<version>-macos-arm64.dmg>" >&2; exit 2; }
dmg=$(cd "$(dirname "$1")" && pwd)/$(basename "$1")
[ -f "$dmg" ] || { echo "check-cask-hooks.sh: no image at $dmg" >&2; exit 2; }
version=$(basename "$dmg" | sed -nE 's/^Folio-([0-9]+\.[0-9]+\.[0-9]+)-macos-arm64\.dmg$/\1/p')
[ -n "$version" ] || { echo "check-cask-hooks.sh: $dmg is not named Folio-<version>-macos-arm64.dmg" >&2; exit 2; }
command -v brew >/dev/null || { echo "check-cask-hooks.sh: brew is not on PATH" >&2; exit 2; }
if brew list --cask folio >/dev/null 2>&1; then
	echo "check-cask-hooks.sh: a cask named folio is installed here; this check needs a machine without one" >&2
	exit 2
fi

repo=$(cd "$(dirname "$0")/../.." && pwd)
work=$(mktemp -d "${TMPDIR:-/tmp}/folio-cask-hooks.XXXXXX")
home="$work/home"
apps="$work/Applications"
mkdir -p "$home/Library/LaunchAgents" "$apps"
tap="folio-u2-check/hooks"
attribute="io.github.lulu-loopp.folio.install"
expected='{"v":1,"manager":"homebrew","uninstall_hook":false}'
caskroom_attribute="io.github.lulu-loopp.folio.caskroom"
planted="$home/Library/LaunchAgents/io.github.lulu-loopp.folio.update-00c0ffee.plist"
diagnostics="$home/Library/Application Support/Folio/diagnostics.log"
sha=$(shasum -a 256 "$dmg" | cut -d' ' -f1)
folio=""
failures=0

# Every brew command: the scratch home, no auto-update, no API (the tap is local).
b() {
	HOME="$home" HOMEBREW_NO_AUTO_UPDATE=1 HOMEBREW_NO_INSTALL_FROM_API=1 \
		HOMEBREW_NO_ANALYTICS=1 HOMEBREW_NO_ENV_HINTS=1 brew "$@"
}
installed() { b list --cask "$1" >/dev/null 2>&1; }

# 0 when the command succeeds, 1 when it does not — without `set -e` ending
# the script at the first check that fails.
ok() {
	if "$@"; then echo 0; else echo 1; fi
}

check() {
	if [ "$1" = "0" ]; then echo "ok   $2"; else echo "FAIL $2"; failures=$((failures + 1)); fi
}

cleanup() {
	if [ -n "$folio" ] && kill -0 "$folio" 2>/dev/null; then kill "$folio"; fi
	if b list --cask "$tap/folio" >/dev/null 2>&1; then b uninstall --cask --force "$tap/folio" || true; fi
	b untap "$tap" >/dev/null 2>&1 || true
	rm -rf "$work"
}
trap cleanup EXIT

# The cask as this repository publishes it, at a version, from the local image.
render() {
	sed -E \
		-e "s|^([[:space:]]*version )\"[^\"]*\"|\1\"$1\"|" \
		-e "s|^([[:space:]]*sha256 )\"[^\"]*\"|\1\"$sha\"|" \
		-e "s|^([[:space:]]*url )\"[^\"]*\"|\1\"file://$dmg\"|" \
		"$repo/packaging/homebrew/folio.rb" >"$casks/folio.rb"
}

marker_is_there() {
	[ "$(xattr -p "$attribute" "$apps/Folio.app" 2>/dev/null)" = "$expected" ]
}

caskroom_is_there() {
	[ "$(xattr -p "$caskroom_attribute" "$apps/Folio.app" 2>/dev/null)" = "$(b --caskroom)/folio" ]
}

plant() {
	printf '<?xml version="1.0" encoding="UTF-8"?>\n<plist version="1.0"><dict><key>Label</key><string>io.github.lulu-loopp.folio.update-00c0ffee</string></dict></plist>\n' >"$planted"
}

# Started, and waited for until this run's install channel line is in the log;
# then a moment more, for the data folder's claim the cleanup door asks about.
start_folio() {
	seen=$(grep -c 'install channel' "$diagnostics" 2>/dev/null || true)
	seen=${seen:-0}
	HOME="$home" "$apps/Folio.app/Contents/MacOS/folio" >/dev/null 2>&1 &
	folio=$!
	echo "started Folio, pid $folio"
	tries=0
	until [ "$(grep -c 'install channel' "$diagnostics" 2>/dev/null || true)" -gt "$seen" ] 2>/dev/null ||
		[ $tries -ge 120 ]; do
		sleep 0.5
		tries=$((tries + 1))
	done
	sleep 2
}

stop_folio() {
	kill "$folio"
	wait "$folio" 2>/dev/null || true
	folio=""
}

b tap-new --no-git "$tap" >/dev/null
casks="$(b --repository "$tap")/Casks"
mkdir -p "$casks"

# ── 1. install ────────────────────────────────────────────────────────────────
render "$version"
b install --cask --appdir="$apps" "$tap/folio"
check "$(ok marker_is_there)" "install: the marker attribute is $(xattr -p "$attribute" "$apps/Folio.app" 2>/dev/null)"
check "$(ok caskroom_is_there)" "install: the Caskroom attribute is $(xattr -p "$caskroom_attribute" "$apps/Folio.app" 2>/dev/null)"
start_folio
line=$(grep 'install channel' "$diagnostics" | tail -1 || true)
case "$line" in
*"install channel managed by homebrew — marker"*) check 0 "install: diagnostics.log says '$line'" ;;
*) check 1 "install: diagnostics.log says '$line'" ;;
esac
stop_folio
plant

# ── 2. upgrade and reinstall ─────────────────────────────────────────────────
render "$version.1"
b upgrade --cask --appdir="$apps" "$tap/folio"
check "$(ok marker_is_there)" "upgrade: the marker attribute is there after the upgrade"
check "$(ok caskroom_is_there)" "upgrade: the Caskroom attribute is there after the upgrade"
check "$(ok [ -f "$planted" ])" "upgrade: the cleanup did not run"
b reinstall --cask --appdir="$apps" "$tap/folio"
check "$(ok marker_is_there)" "reinstall: the marker attribute is there after the reinstall"
check "$(ok caskroom_is_there)" "reinstall: the Caskroom attribute is there after the reinstall"
check "$(ok [ -f "$planted" ])" "reinstall: the cleanup did not run"

# ── 3. plain uninstall ────────────────────────────────────────────────────────
b uninstall --cask "$tap/folio"
check "$(ok [ ! -e "$apps/Folio.app" ])" "uninstall: the app is gone"
check "$(ok [ -f "$planted" ])" "uninstall: the cleanup did not run (uninstall_hook false; its marks stay)"

# ── 4. zap while Folio runs ───────────────────────────────────────────────────
b install --cask --appdir="$apps" "$tap/folio"
start_folio
if said=$(b uninstall --cask --zap "$tap/folio" 2>&1); then stopped=1; else stopped=0; fi
echo "$said"
check "$stopped" "zap while Folio runs: brew failed on the door's refusal (must_succeed)"
case "$said" in
*"A Folio instance is running"*) check 0 "zap while Folio runs: the door refused, and said why" ;;
*) check 1 "zap while Folio runs: the door refused, and said why" ;;
esac
check "$(ok [ -f "$planted" ])" "zap while Folio runs: the door changed nothing"
check "$(ok [ -d "$home/Library/Application Support/Folio" ])" "zap while Folio runs: the data folder is there"
check "$(ok installed "$tap/folio")" "zap while Folio runs: the cask is still installed, to zap again"
if [ -e "$apps/Folio.app" ]; then
	echo "info this Homebrew stopped the zap before it removed the app (7.0.10 and later)"
else
	echo "info this Homebrew had removed the app before the zap's script ran (before 7.0.10)"
fi
stop_folio

# ── 5. zap ────────────────────────────────────────────────────────────────────
[ -e "$apps/Folio.app" ] || b reinstall --cask --appdir="$apps" "$tap/folio"
# What a remover ended before it could retire leaves behind (REMOVER_HOME).
mkdir -p "$home/Library/Application Support/Folio-uninstall/uninstall-0123"
# What an update that finished leaves beside the app it updated (update_txn::Home::for_bundle):
# its `admission` and `lock`, and the record's entry, written before the home was made.
update_home="$(cd "$apps" && pwd -P)/.Folio.app.folio-update"
mkdir -p "$update_home"
: >"$update_home/admission"
: >"$update_home/lock"
mkdir -p "$home/Library/Application Support/Folio"
printf '{"version":1,"homes":["%s"]}\n' "$update_home" >"$home/Library/Application Support/Folio/update-homes.json"
said=$(b uninstall --cask --zap "$tap/folio" 2>&1)
echo "$said"
case "$said" in
*"Update entrances (LaunchAgents)"*) check 0 "zap: the door ran and brew printed its lines" ;;
*) check 1 "zap: the door ran and brew printed its lines" ;;
esac
# Which order this Homebrew took, for the record: the line numbers of the script's run and of
# the app's removal in brew's own output.
script_at=$(echo "$said" | grep -n 'Running uninstall script' | head -1 | cut -d: -f1)
removed_at=$(echo "$said" | grep -n 'Removing App' | head -1 | cut -d: -f1)
if [ -n "$script_at" ] && [ -n "$removed_at" ] && [ "$script_at" -lt "$removed_at" ]; then
	echo "info this Homebrew ran the zap's script before it removed the app (7.0.10 and later)"
else
	echo "info this Homebrew ran the zap's script after it removed the app (before 7.0.10)"
fi
check "$(ok [ ! -e "$update_home" ])" "zap: the update home beside the app is gone"
check "$(ok [ ! -f "$planted" ])" "zap: the planted entrance is gone"
check "$(ok [ ! -e "$home/Library/Application Support/Folio" ])" "zap: the data folder is trashed"
check "$(ok [ ! -e "$home/Library/Application Support/Folio-uninstall" ])" "zap: the remover's folder is trashed"

echo
if [ "$failures" -gt 0 ]; then
	echo "$failures check(s) failed"
	exit 1
fi
echo "the cask's hooks hold, installed"

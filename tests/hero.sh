#!/usr/bin/env bash
# End-to-end course run with its own X server, SQLite DB and US keyboard.
set -Eeuo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
source tests/calibration.bash
if [[ ${1:-} != --isolated ]]; then exec xvfb-run -a "$PWD/tests/hero.sh" --isolated; fi
tmp=$(mktemp -d)
trap 'if [[ -n ${pid:-} ]]; then kill "$pid" 2>/dev/null || true; fi; rm -rf -- "$tmp"' EXIT
export XDG_CONFIG_HOME=$tmp/config XDG_DATA_HOME=$tmp/data XDG_CACHE_HOME=$tmp/cache XDG_STATE_HOME=$tmp/state GTK_A11Y=none GDK_BACKEND=x11
mkdir -p "$tmp/config/octotype"
echo 'ru=false' >"$tmp/config/octotype/config.toml"
db="$tmp/data/octotype/octotype.db"
book=crates/octotype-desktop/src/hero/touch_typing_en.json
mapfile -t lines < <(sqlite3 :memory: "SELECT json_extract(value,'$.text') FROM json_each(CAST(readfile('$book') AS TEXT) -> '$.levels[0].lessons[0].exercises')")
[[ ${#lines[@]} == 7 ]]
open_course(){
    ./run.sh &
    pid=$!
    win=$(timeout 8 xdotool search --onlyvisible --sync --name '^OctoType$' | head -1)
    xdotool windowfocus --sync "$win"
    complete_onboarding
    sleep .5
    xdotool mousemove --window "$win" 740 110 click 1
    sleep .52
}
stop_app(){
    xdotool key alt+F4
    timeout 6 tail --pid="$pid" -f /dev/null
    wait "$pid"
    pid=
}
enter(){ xdotool key Return; sleep .38; }
state(){ sqlite3 "$db" "SELECT json_extract(value,'$1') FROM settings WHERE profile=0 AND key='hero.v1'"; }
open_course
enter
enter
enter # Confirm opening the selected lesson.
xdotool key x BackSpace
xdotool type --delay 20 "${lines[0]}"
sleep .45
stop_app
[[ $(sqlite3 "$db" "SELECT coalesce(max(json_extract(value,'$.days')),0) FROM settings WHERE key='streak.v1'") == 0 ]]
[[ $(state '$.attempts.en-01-01.next') == en-01-01-02 ]]
open_course
enter
for i in {1..6}; do
    xdotool type --delay 18 "${lines[i]}"
    sleep .4
    if (( i < 6 )); then enter; fi
done
xdotool mousemove --window "$win" 120 275 click 1
sleep .5
stop_app
[[ $(sqlite3 "$db" "SELECT coalesce(max(json_extract(value,'$.days')),0) FROM settings WHERE key='streak.v1'") == 1 ]]
[[ $(state '$.passed[0]') == en-01-01 ]]
[[ $(sqlite3 "$db" "SELECT count(*) FROM settings WHERE profile=1 AND key='hero.v1'") == 0 ]]
echo 'Zero-to-Hero lesson, checkpoint, two checks and language isolation passed'

#!/usr/bin/env bash
# Synthetic sessions only. The first English word uses the default bundled corpus and seed.
set -Eeuo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
source tests/calibration.bash
if [[ ${1:-} != --isolated ]]; then exec xvfb-run -a "$PWD/tests/rhythm.sh" --isolated; fi
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
export XDG_CONFIG_HOME=$tmp/config XDG_DATA_HOME=$tmp/data XDG_CACHE_HOME=$tmp/cache XDG_STATE_HOME=$tmp/state GTK_A11Y=none GDK_BACKEND=x11
mkdir -p "$tmp/config/octotype"
cfg=$tmp/config/octotype/config.toml
db=$tmp/data/octotype/octotype.db
sql() { sqlite3 -cmd '.timeout 1500' "$db" "$1"; }
draft() { sql "SELECT json_extract(value,'$.progress.$1') FROM settings WHERE key='calibration.draft'"; }
profile() { sql "SELECT json_extract(value,'$.baseline.wpm') FROM settings WHERE key='rhythm.v1'"; }
launch() {
    ./run.sh &
    pid=$!
    w=$(timeout 8 xdotool search --onlyvisible --sync --name '^OctoType$' | tail -1)
    xdotool windowfocus --sync "$w"
    sleep .4
}
stop_app() {
    xdotool key alt+F4
    timeout 6 tail --pid="$pid" -f /dev/null
    wait "$pid"
}
printf 'ru=false\nmode=17\nwords=1\n' >"$cfg"
launch
text=$(draft target)
[[ $(wc -w <<<"$text") == 20 ]]
xdotool key Escape F2 F5 Return
xdotool type --delay 70 "${text:0:5}"
stop_app
[[ $(draft metrics.pos) == 5 && -z $(profile) ]]
launch
[[ $(draft target) == "$text" && $(draft metrics.pos) == 5 ]]
xdotool type --delay 48 "${text:5}"
sleep .5
baseline=$(profile)
[[ -n $baseline && -z $(draft target) && $(sql 'SELECT count(*) FROM sessions') == 0 ]]
xdotool type 'declaratiox'
sleep .35
[[ $(sql 'SELECT count(*) FROM sessions WHERE done=1') == 0 ]]
xdotool type 'n'
sleep .5
[[ $(sql "SELECT count(*) FROM run_details WHERE target='declaration' AND json_extract(parameters,'$.rhythm.victory')=1 AND json_extract(parameters,'$.rhythm.errors')=1 AND mistakes='[10]'") == 1 ]]
xdotool key Return
sleep .3
xdotool key F2
sleep .4
xdotool mousemove --window "$w" 156 552 click 1
sleep .5
xdotool mousemove --window "$w" 700 195 click 1
sleep .4
stop_app
[[ $(profile) == "$baseline" ]]
# Upgrade with previous runs and no valid profile still requires calibration.
sql "DELETE FROM settings WHERE key='rhythm.v1'"
launch
[[ -n $(draft target) ]]
complete_onboarding
stop_app
[[ $(sql 'SELECT count(*) FROM run_details') == 1 ]]
# Reuse calibration but isolate the skill-dependent word selector.
sql "DELETE FROM skill_states"
launch
[[ -z $(draft target) ]]
xdotool type 'd'
sleep .3
xdotool windowsize "$w" 815 650
xmessage -title Pause -buttons Close focus &
other=$!
pause=$(timeout 5 xdotool search --onlyvisible --sync --name '^Pause$' | tail -1)
xdotool windowfocus --sync "$pause"
sleep 7
[[ $(sql 'SELECT count(*) FROM sessions WHERE done=1') == 1 ]]
xdotool windowfocus --sync "$w"
kill "$other"
sleep .3
xdotool type e
sleep 7.5
[[ $(sql "SELECT count(*) FROM sessions JOIN run_details ON session=id WHERE done=1 AND mode=17 AND us BETWEEN 5000000 AND 7500000 AND json_extract(parameters,'$.rhythm.victory')=0 AND chars=2") == 1 ]]
xdotool key Return
sleep .35
xdotool key F5
sleep .35
stop_app
[[ $(sql 'SELECT count(*) FROM run_details') == 2 ]]
echo 'Onboarding, exact resume, upgrade, win, focus pause, catch and restart passed'

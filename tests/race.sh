#!/usr/bin/env bash
# Cold skill model and bundled dictionary give a deterministic first word.
set -Eeuo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
source tests/calibration.bash
if [[ ${1:-} != --isolated ]]; then exec xvfb-run -a "$PWD/tests/race.sh" --isolated; fi
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
export XDG_CONFIG_HOME=$tmp/config XDG_DATA_HOME=$tmp/data XDG_CACHE_HOME=$tmp/cache XDG_STATE_HOME=$tmp/state GTK_A11Y=none GDK_BACKEND=x11
mkdir -p "$tmp/config/octotype"
cfg=$tmp/config/octotype/config.toml
db="$tmp/data/octotype/octotype.db"
sql() { sqlite3 -cmd '.timeout 1500' "$db" "$1"; }
launch() {
    ./run.sh &
    pid=$!
    w=$(timeout 8 xdotool search --onlyvisible --sync --name '^OctoType$' | tail -1)
    xdotool windowfocus --sync "$w"
    sleep .35
}
stop_app() {
    xdotool key alt+F4
    wait "$pid"
}
click(){ xdotool mousemove --window "$w" "$1" "$2" click 1; sleep .4; }
printf 'ru=false\nwords=1\n' >"$cfg"
launch
complete_onboarding
click 589 110
click 668 183
click 683 245
grep -q '^opponent_wpm = 80$' "$cfg"
stop_app
# Exercise the previous release's XDG layout. Keep the old copy unchanged.
old=no
old+=type
mv "$tmp/config/octotype" "$tmp/config/$old"
mv "$tmp/data/octotype" "$tmp/data/$old"
mv "$tmp/data/$old/octotype.db" "$tmp/data/$old/$old.db"
launch
cmp "$cfg" "$tmp/config/$old/config.toml"
[[ $(sql "SELECT count(*) FROM settings WHERE key='rhythm.v1'") == 1 ]]
xdotool type --delay 35 'declaratioxn'
sleep .45
[[ $(sql "SELECT count(*) FROM run_details WHERE json_extract(parameters,'$.race.winner')='Player' AND json_extract(parameters,'$.race.wpm')=80 AND mistakes='[10]'") == 1 ]]
click 587 46
xdotool key Escape
sleep .25
xdotool key Return
sleep .35
# A wrong first character starts the clock but does not advance the player.
xdotool type x
xdotool key F2
sleep 3
[[ $(sql 'SELECT count(*) FROM run_details') == 1 ]]
xdotool key Escape
sleep .2
xdotool type x
sleep 3
[[ $(sql "SELECT count(*) FROM sessions JOIN run_details ON session=id WHERE mode=18 AND done=1 AND json_extract(parameters,'$.race.winner')='Octopus' AND us=length(target)*150000") == 1 ]]
xdotool key Return
sleep .3
xdotool type x
xdotool key F5
sleep .4
click 260 112
stop_app
[[ $(sql 'SELECT count(*) FROM run_details') == 2 ]]
[[ $(sqlite3 "$tmp/data/$old/$old.db" 'SELECT count(*) FROM run_details') == 0 ]]
./run.sh --export >/dev/null
[[ $(sql 'SELECT count(*) FROM run_details') == 2 ]]
echo "Race settings, upgrade, win, pause, defeat, restart and history passed"

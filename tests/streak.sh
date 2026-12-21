#!/usr/bin/env bash
# Rescue yesterday's missed streak in a private profile using the Digits menu.
set -Eeuo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
source tests/calibration.bash
if [[ ${1:-} != --isolated ]]; then exec xvfb-run -a "$PWD/tests/streak.sh" --isolated; fi
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
export XDG_CONFIG_HOME=$tmp/config XDG_DATA_HOME=$tmp/data XDG_CACHE_HOME=$tmp/cache XDG_STATE_HOME=$tmp/state
export GTK_A11Y=none GDK_BACKEND=x11
export TZ=Etc/UTC
mkdir -p "$XDG_CONFIG_HOME/octotype"
echo 'ru=false' >"$XDG_CONFIG_HOME/octotype/config.toml"
db=$XDG_DATA_HOME/octotype/octotype.db
sql(){ sqlite3 -cmd '.timeout 1500' "$db" "$1"; }
launch(){
    ./run.sh &
    pid=$!
    w=$(timeout 8 xdotool search --onlyvisible --sync --name '^OctoType$' | tail -1)
    xdotool windowfocus --sync "$w"
    complete_onboarding
    sleep .4
}
stop(){
    xdotool key alt+F4
    wait "$pid"
}
progress(){
    sql "SELECT json_extract(value,'$.days') || '/' || json_extract(value,'$.words') FROM settings WHERE key='streak.v1'"
}
launch
xdotool mousemove --window "$w" 777 183 click 1
sleep .35
xdotool mousemove --window "$w" 780 340 click 1
sleep .45
xdotool key x BackSpace
sleep .5
stop
target=$(sql "SELECT json_extract(CAST(state AS TEXT),'$.target') FROM resume")
[[ $target =~ ^[0-9\ ]+$ && $(wc -w <<<"$target") == 60 ]]
seed(){
    sql "INSERT OR REPLACE INTO settings(profile,key,value) VALUES(0,'streak.v1',
         json_object('last',(unixepoch()-$1)/86400,'last_at',unixepoch()-$1,
                     'days',5,'practice_day',null,'words',0))"
}
# The timer must appear only while frozen, including when a deadline
# passes with the app running. Sample the leading digits left of the flame.
timer_region(){ import -window "$w" -crop 45x26+268+32 -depth 8 gray:- |
    python3 -c 'import sys; print(sum(c>80 for c in sys.stdin.buffer.read()))'; }
seed 86395
launch
(( $(timer_region) == 0 ))
sleep 5.5
(( $(timer_region) > 20 ))
stop
seed 129595
launch
(( $(timer_region) > 20 ))
sleep 5.5
(( $(timer_region) == 0 ))
stop
[[ $(progress) == 0/0 ]]
seed 100800
launch
# Countdown changes even while the statistics drawer is open.
timer(){ import -window "$w" -crop 90x33+260+28 -depth 8 gray:-; }
month(){ import -window "$w" -crop 540x245+300+391 -depth 8 gray:-; }
xdotool key F3
sleep .55
timer > "$tmp/first"
month > "$tmp/current"
sleep 1.6
timer > "$tmp/second"
! cmp -s "$tmp/first" "$tmp/second" || exit 1
xdotool mousemove --window "$w" 100 409 click 1
sleep .4
month > "$tmp/prior"
! cmp -s "$tmp/current" "$tmp/prior" || exit 1
xdotool mousemove --window "$w" 1027 410 click 1
sleep .4
month > "$tmp/returned"
cmp "$tmp/current" "$tmp/returned"
xdotool key Escape
sleep .4
xdotool type --delay 22 "$(cut -d' ' -f1-19 <<<"$target") "
stop
[[ $(progress) == 5/19 ]]
launch
xdotool type --delay 22 "$(cut -d' ' -f20 <<<"$target")"
sleep .45
stop
[[ $(progress) == 6/20 ]]
[[ $(sql "SELECT count(*) FROM settings, json_each(settings.value,'$.calendar') AS d WHERE settings.key='streak.v1' AND d.value=1") == 1 ]]
echo 'Digits, calendar navigation, countdown and frozen streak recovery passed'

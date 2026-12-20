#!/usr/bin/env bash
# Real input across rolling boundaries and an old checkpoint. Private data only.
set -Eeuo pipefail
cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.."
source tests/calibration.bash
if [[ ${1:-} != --isolated ]]; then exec xvfb-run -a "$PWD/tests/practice.sh" --isolated; fi
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
export XDG_CONFIG_HOME=$tmp/config XDG_DATA_HOME=$tmp/data XDG_STATE_HOME=$tmp/state XDG_CACHE_HOME=$tmp/cache
export GTK_A11Y=none GDK_BACKEND=x11
mkdir -p "$tmp/config/octotype"
cfg="$tmp/config/octotype/config.toml"
db="$tmp/data/octotype/octotype.db"
printf 'ru=false\nraw_days=0\n[display]\nscroll="line"\n' > "$cfg"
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
    timeout 6 tail --pid="$pid" -f /dev/null
    wait "$pid"
}
checkpoint(){
    sqlite3 "$db" "SELECT json_extract(CAST(state AS TEXT),'$.$1') FROM resume"
}
launch
# Overflow must consume input while open and return focus on Escape.
xdotool windowsize "$w" 514 625
sleep .35
xdotool mousemove --window "$w" 289 99 click 1
sleep .3
xdotool type ignored
xdotool key Escape
sleep .35
xdotool key a
sleep .4
[[ $(checkpoint metrics.pos) == 1 ]]
xdotool key BackSpace
sleep .4
retired=0
for block in 1 2; do
    original=$(checkpoint target)
    [[ $(wc -w <<<"$original") == 60 ]]
    prefix=$(cut -d' ' -f1-30 <<<"$original")
    suffix=$(cut -d' ' -f31-60 <<<"$original")
    xdotool type --delay 12 "$prefix "
    sleep .45
    retired=$((retired+${#prefix}+1))
    [[ $(checkpoint metrics.retired) == "$retired" ]]
    [[ $(checkpoint metrics.pos) == 0 ]]
    [[ $(checkpoint metrics.correct) == "$retired" ]]
    [[ $(checkpoint target) == "$suffix "* ]]
done
xdotool type --delay 60 "${suffix:0:8}"
sleep .5
xdotool key F3
sleep .5
before=$(checkpoint metrics.elapsed)
xdotool type ignored
sleep .8
xdotool key Escape
sleep .35
xdotool type "${suffix:8:1}"
sleep .45
[[ $(checkpoint metrics.pos) == 9 ]]
[[ $(($(checkpoint metrics.elapsed)-before)) -lt 900000 ]]
stop
[[ $(sqlite3 "$db" "SELECT coalesce(max(json_extract(value,'$.days')),0) FROM settings WHERE key='streak.v1'") == 1 ]]
[[ $(sqlite3 "$db" 'SELECT count(*) FROM sessions WHERE done=1') == 0 ]]
[[ $(sqlite3 "$db" 'SELECT count(*) FROM keystroke_events') == 0 ]]
[[ $(sqlite3 "$db" 'SELECT count(*) FROM transitions') -gt 0 ]]
launch
xdotool key BackSpace
sleep .5
[[ $(checkpoint metrics.pos) == 8 && $(checkpoint metrics.retired) == "$retired" ]]
stop
# Recreate the 0.4 structure without retired counters and exercise the upgrade.
sqlite3 "$db" "DROP TABLE transitions; PRAGMA user_version=3;
 UPDATE sessions SET mode=0;
 UPDATE resume SET state=CAST(json_remove(json_set(CAST(state AS TEXT),
 '$.metrics.attempts',9,'$.metrics.correct',8,'$.metrics.first',9),
 '$.metrics.retired','$.metrics.retired_correct') AS BLOB);"
printf 'ru=false\nmode=0\nraw_days=0\n' > "$cfg"
launch
xdotool key x
sleep .45
[[ $(checkpoint metrics.pos) == 9 ]]
[[ $(sqlite3 "$db" 'SELECT mode FROM sessions') == 0 ]]
xdotool key F5
sleep .4
xdotool type 'start'
sleep .4
stop
[[ $(sqlite3 "$db" 'SELECT mode FROM sessions ORDER BY id DESC LIMIT 1') == 14 ]]
[[ $(sqlite3 "$db" 'PRAGMA integrity_check') == ok ]]
echo 'Practice rollover, pause, resume, privacy and v3 checkpoint upgrade passed'

#!/usr/bin/env bash
# Synthetic data in a private X server. Never reset a user's database.
set -Eeuo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
source tests/calibration.bash
if [[ ${1:-} != --isolated ]]; then exec xvfb-run -a "$PWD/tests/features.sh" --isolated; fi
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
export XDG_CONFIG_HOME=$tmp/config XDG_DATA_HOME=$tmp/data XDG_CACHE_HOME=$tmp/cache XDG_STATE_HOME=$tmp/state GTK_A11Y=none GDK_BACKEND=x11
mkdir -p $tmp/config/octotype
cfg="$tmp/config/octotype/config.toml"
db="$tmp/data/octotype/octotype.db"
echo 'ru=false' >"$cfg"
findwin(){ timeout 6 xdotool search --onlyvisible --sync --name "^${1}$" |tail -1; }
click(){ xdotool mousemove --window "$1" "$2" "$3" click 1; sleep .38; }
./run.sh &
pid=$!
w=$(findwin OctoType)
xdotool windowfocus --sync "$w"
complete_onboarding
sleep .35
# Direct controls are in the second row, with the mode selector above.
click "$w" 400 183
click "$w" 493 183
click "$w" 681 183
grep '^mode = 14' "$cfg"
grep '^half = true' "$cfg"
grep '^capitals = true' "$cfg"
grep '^punctuation = true' "$cfg"
xdotool windowfocus "$w" type 'wrong'
sleep .45
check_pos(){
    [[ $(sqlite3 "$db" "SELECT json_extract(CAST(state AS TEXT),'$.metrics.pos') FROM resume") == 5 ]]
}
check_pos
bottom(){
    xdotool mousemove --window "$w" 150 510 click --repeat 18 --delay 30 5
    sleep .4
}
confirm_intent(){
    xdotool key F2
    sleep .4
    bottom
    click "$w" 140 712
    bottom
    click "$w" 180 663
    bottom
}
# Use an actual Cyrillic keymap on the private X server when available.
# This avoids xdotool remapping keycodes while GTK still handles the last key.
type_confirmation(){
    if command -v setxkbmap >/dev/null; then
        setxkbmap ru
        sleep .2
    fi
    xdotool type --delay 55 "$1"
    sleep .35
    if command -v setxkbmap >/dev/null; then
        setxkbmap us
    fi
}
confirm_intent
type_confirmation 'Я подтверждаю сброс статистики '
click "$w" 160 665
check_pos
xdotool key Escape
sleep .35
check_pos
confirm_intent
type_confirmation 'Я подтверждаю сброс статистики'
click "$w" 160 665
sleep .4
[[ $(sqlite3 "$db" "SELECT count(*) FROM sessions") == 0 ]]
[[ $(sqlite3 "$db" "SELECT count(*) FROM skill_states") == 0 ]]
grep -q '^mode = 14' "$cfg"
xdotool windowfocus "$w" type 'start'
sleep .45
check_pos
# Switching modes replaces the lower row. Edit the word count in place.
click "$w" 430 110
click "$w" 798 183
click "$w" 810 295
xdotool key ctrl+a type 8
click "$w" 790 345
xdotool type 'xy'
sleep .45
[[ $(sqlite3 "$db" "SELECT json_extract(CAST(state AS TEXT),'$.metrics.pos') FROM resume") == 2 ]]
click "$w" 520 183
target(){
    xdotool type 'abc'
    sleep .45
    sqlite3 "$db" "SELECT json_extract(CAST(state AS TEXT),'$.target') FROM resume"
}
weak=$(target)
[[ $(wc -w <<<"$weak") == 8 && "$weak" != *,* ]]
# The previous Free Practice punctuation and unlimited buffer survive.
click "$w" 260 110
free=$(target)
[[ $(wc -w <<<"$free") == 60 && "$free" == *,* ]]
click "$w" 430 110
xdotool key alt+F4
wait "$pid"
./run.sh &
pid=$!
w=$(findwin OctoType)
xdotool windowfocus --sync "$w"
sleep .35
weak=$(target)
[[ $(wc -w <<<"$weak") == 8 && "$weak" != *,* ]]
grep -m1 '^keyboard =' "$cfg" | grep -q true
# The exam strip switches between seconds and words without opening F2.
click "$w" 350 110
click "$w" 250 183
click "$w" 430 183
grep -q '^seconds = 30$' "$cfg"
click "$w" 311 183
click "$w" 520 183
grep -q '^seconds = 0$' "$cfg"
grep -m1 '^words =' "$cfg" | grep -q ' 50$'
xdotool key alt+F4
wait "$pid"
echo 'Mode settings, Blind Mode, reset safeguards and independent word counts passed'

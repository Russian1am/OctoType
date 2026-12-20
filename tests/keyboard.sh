#!/usr/bin/env bash
# Observe the actual key rows, including intermediate frames of the GTK reveal.
set -Eeuo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
source tests/calibration.bash
if [[ ${1:-} != --isolated ]]; then exec xvfb-run -a "$PWD/tests/keyboard.sh" --isolated; fi
tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
export XDG_CONFIG_HOME=$tmp/config XDG_DATA_HOME=$tmp/data XDG_CACHE_HOME=$tmp/cache XDG_STATE_HOME=$tmp/state GTK_A11Y=none GDK_BACKEND=x11
mkdir -p "$tmp/config/octotype"
cfg=$tmp/config/octotype/config.toml
launch() {
    ./run.sh &
    pid=$!
    w=$(timeout 8 xdotool search --onlyvisible --sync --name '^OctoType$' | tail -1)
    xdotool windowfocus --sync "$w"
    complete_onboarding
    sleep .35
}
stop_app() {
    xdotool key alt+F4
    wait "$pid"
}
coverage() {
    import -window "$w" -crop 510x184+309+554 -depth 8 gray:- |
        python3 -c 'import sys; p=sys.stdin.buffer.read(); print(sum(x>36 for x in p)*100//len(p))'
}
for mode in 14 16 17 18; do
    x=475
    if [[ $mode == 14 ]]; then x=540; fi
    if [[ $mode == 18 ]]; then x=398; fi
    for view in static line code sentence; do
        printf 'ru=false\nmode=%d\nwords=1\n[display]\nscroll="%s"\n' "$mode" "$view" >"$cfg"
        launch
        hidden=$(coverage)
        xdotool mousemove --window "$w" "$x" 183 click 1
        sleep .3
        visible=$(coverage)
        (( visible > hidden + 25 ))
        xdotool mousedown 1 mouseup 1
        prev=$visible
        for _ in {1..9}; do
            frame=$(coverage)
            (( frame <= prev + 4 ))
            prev=$frame
        done
        (( prev <= hidden + 2 ))
        xdotool click --repeat 6 --delay 65 1
        sleep .4
        (( $(coverage) <= hidden + 2 ))
        stop_app
        grep -q '^keyboard = false' "$cfg"
        echo "$mode $view passed"
    done
done
launch
(( $(coverage) <= hidden + 2 ))
xdotool mousemove --window "$w" 398 183 click 1
sleep .35
stop_app
launch
(( $(coverage) > hidden + 25 ))
stop_app

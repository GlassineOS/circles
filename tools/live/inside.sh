#!/bin/sh
# SPDX-License-Identifier: GPL-2.0-or-later
# The live run, inside the container (tools/live/run.sh): the app on a headless sway against the
# fake service. A virtual pointer does what the person does; where to tap comes from the app
# (GLASSINE_CIRCLES_HITS). grim takes the pictures into /out/live.
#   SIZES="536x724 936x702 702x936"  VOICES="white editorial"  LANGS="en de"
set -u
export XDG_RUNTIME_DIR=/tmp/xdg XDG_CONFIG_HOME=/tmp/cfg WAYLAND_DISPLAY=wayland-1 GLASSINE_LOCALEDIR=/tmp/locale
export GLASSINE_CIRCLES_HITS=/tmp/hits
T=$CARGO_TARGET_DIR/debug
OUT=/out/live
mkdir -p "$OUT" "$XDG_CONFIG_HOME" $XDG_RUNTIME_DIR/glassine && chmod 700 "$XDG_RUNTIME_DIR"
cargo build -q -p glassine-circles-app --examples --bins || exit 1
command -v pgrep >/dev/null || exit 1
tools/i18n compile "$GLASSINE_LOCALEDIR"

WLR_BACKENDS=headless WLR_LIBINPUT_NO_DEVICES=1 WLR_RENDERER=pixman sway -c tools/live/sway.conf >/tmp/sway.log 2>&1 &
for i in $(seq 50); do ls $XDG_RUNTIME_DIR/sway-ipc.*.sock >/dev/null 2>&1 && break; sleep 0.1; done
export SWAYSOCK=$(ls $XDG_RUNTIME_DIR/sway-ipc.*.sock | head -1)
python3 tools/live/fake-service.py $XDG_RUNTIME_DIR/glassine-circles/socket /tmp/ctl >/tmp/fake.log 2>&1 &
sleep 0.5

fail=0
ctl() { echo "$@" >/tmp/ctl; sleep 0.5; }
shot() { grim "$OUT/$P-$1.png"; }
# the middle of the first place to tap whose action begins with $1
where() { awk -v a="$1" 'index($0, $1 " " $2 " " a) == 1 { print $1, $2; exit }' /tmp/hits; }
tap() {
  at=$(where "$1")
  if [ -z "$at" ]; then echo "FAIL $P: nothing to tap for $1"; fail=1; return 1; fi
  echo "move $at" >&3; sleep 0.1; echo click >&3; sleep "${2:-0.5}"
}
# the same, on a later page of the body if need be
seek() {
  for i in 1 2 3 4 5; do [ -n "$(where "$1")" ] && break; [ -n "$(where PageNext)" ] || break; tap PageNext; done
}
# back to the first page of a long body
first_page() { for i in 1 2 3 4 5; do [ -n "$(where PagePrev)" ] || break; tap PagePrev; done; }
draw() { # a few strokes on the canvas, which fills the middle
  for s in "30 30 70 30 50 45" "30 60 50 72 70 60" "36 40 37 41 38 40"; do
    set -- $s
    echo "move $((W * $1 / 100)) $((H * $2 / 100))" >&3; echo press >&3
    for k in 1 2 3 4 5 6; do echo "move $((W * ($1 + ($3 - $1) * k / 6) / 100)) $((H * ($2 + ($4 - $2) * k / 6) / 100))" >&3; done
    for k in 1 2 3 4 5 6; do echo "move $((W * ($3 + ($5 - $3) * k / 6) / 100)) $((H * ($4 + ($6 - $4) * k / 6) / 100))" >&3; done
    echo release >&3
  done
  sleep 0.6
}
app_up() { : >/tmp/hits; "$T/glassine-circles-app" >>/tmp/app.log 2>&1 & APP=$!; sleep 1.2; }
app_down() { kill $APP; wait $APP 2>/dev/null; sleep 0.3; }

for SIZE in ${SIZES:-536x724 936x702 702x936}; do
  W=${SIZE%x*}; H=${SIZE#*x}
  swaymsg -q output HEADLESS-1 mode $((W * 2))x$((H * 2)) scale 2
  # the densities of the devices these sizes stand for, as the session would write them
  case $SIZE in 536x724) d=11.81 ;; *) d=8.94 ;; esac
  echo "2 $d reported HEADLESS-1" >$XDG_RUNTIME_DIR/glassine/output-scale
  rm -f /tmp/vp; mkfifo /tmp/vp
  W=$W H=$H $T/examples/vptr </tmp/vp >/tmp/vptr.log 2>&1 & VP=$!
  exec 3>/tmp/vp
  for voice in ${VOICES:-white editorial}; do
    for lang in ${LANGS:-en de}; do
      P=$SIZE-$voice-$lang
      export GLASSINE_CIRCLES_VOICE=$voice LANG=$([ $lang = de ] && echo de_DE.UTF-8 || echo C.UTF-8)
      ctl home empty; app_up; shot 01-first
      ctl home full; shot 02-home
      seek OpenDoodle; shot 03-home-doodles
      tap OpenDoodle 1.5; shot 04-view
      tap Delete; shot 05-view-delete; tap DeleteNo; tap Back
      first_page; tap 'Person('; shot 06-person
      seek Remove; tap Remove; shot 07-person-remove; tap RemoveNo
      seek Rename; tap Rename; shot 08-rename; tap Back; tap Back
      tap MyName; shot 09-name; tap Back; first_page
      tap OpenAdd; shot 10-add-looking
      ctl stage nobody; shot 11-add-nobody
      ctl stage asking; shot 12-add-asking
      ctl stage show; shot 13-add-show
      ctl stage tap; shot 14-add-tap
      tap 'Tap(0)'; tap 'Tap(1)'; tap 'Tap(2)'; shot 15-add-tap-three
      ctl stage confirm; shot 16-add-confirm
      tap 'Ring(true)'; shot 17-add-confirm-me
      ctl stage failed pictures; shot 18-add-failed
      tap Back; tap OpenDraw; shot 19-draw-empty
      draw; shot 20-draw
      tap Undo; shot 21-draw-undone
      tap Choose; tap 'Toggle("a1")'; shot 22-choose
      ctl full; tap SendNow 1.2; shot 23-send-full
      tap SendNow 1.5; shot 24-sent
      app_down
      echo "shots $P"
    done
  done
  exec 3>&-; kill $VP 2>/dev/null
done

# the app starts the service it finds in PATH, and starts it again when it goes away
P=spawn
printf '#!/bin/sh\nrm -f /tmp/ctl2\nexec python3 /ws/tools/live/fake-service.py "$XDG_RUNTIME_DIR/glassine-circles/socket"\n' >/tmp/glassine-circles-service
chmod +x /tmp/glassine-circles-service
pkill -f fake-service.py; rm -f $XDG_RUNTIME_DIR/glassine-circles/socket; sleep 0.3
: >/tmp/hits; PATH=/tmp:$PATH "$T/glassine-circles-app" >>/tmp/app.log 2>&1 & APP=$!; sleep 2
first=$(pgrep -f fake-service.py); [ -n "$(where OpenAdd)" ] && [ -n "$first" ] && echo "ok   the service was started" || { echo "FAIL $P: not started"; fail=1; }
kill $first; sleep 3
second=$(pgrep -f fake-service.py); [ -n "$(where OpenAdd)" ] && [ -n "$second" ] && [ "$second" != "$first" ] && echo "ok   started again after it went away" || { echo "FAIL $P: not started again"; fail=1; }
kill $APP $second 2>/dev/null; sleep 0.5

# without a service: none to be found, so the app says that it can't start
P=cant-start
export LANG=C.UTF-8 XDG_RUNTIME_DIR=/tmp/none WAYLAND_DISPLAY=/tmp/xdg/wayland-1
mkdir -p /tmp/none
"$T/glassine-circles-app" >>/tmp/app.log 2>&1 & APP=$!; sleep 1.5; shot 0-starting; sleep 6; shot 1-said; kill $APP
echo "--- app log"; cat /tmp/app.log
echo "--- service log (the last lines)"; tail -20 /tmp/fake.log
exit $fail

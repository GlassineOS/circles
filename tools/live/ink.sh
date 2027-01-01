#!/bin/sh
# SPDX-License-Identifier: GPL-2.0-or-later
# What the app tells an e-ink panel about drawing, on GlassineOS's compositor:
#   docker build -t circles-app-ink -f tools/live/ink.Dockerfile tools/live
#   CIRCLES_APP_IMAGE=circles-app-ink tools/live/cargo.sh tools/live/ink.sh
# The mouse stands for the pen and, with GLASSINE_CIRCLES_FINGER, for a finger.
set -u
export XDG_RUNTIME_DIR=/tmp/xdg XDG_CONFIG_HOME=/tmp/cfg WAYLAND_DISPLAY=wayland-1 GLASSINE_CIRCLES_HITS=/tmp/hits
T=$CARGO_TARGET_DIR/debug OUT=/out/ink W=536 H=724
mkdir -p $OUT $XDG_CONFIG_HOME $XDG_RUNTIME_DIR/glassine && chmod 700 $XDG_RUNTIME_DIR
cargo build -q -p glassine-circles-app --examples --bins || exit 1
WLR_BACKENDS=headless WLR_LIBINPUT_NO_DEVICES=1 WLR_RENDERER=pixman sway-glassine -c tools/live/sway.conf >/tmp/sway.log 2>&1 &
for i in $(seq 50); do ls $XDG_RUNTIME_DIR/sway-ipc.*.sock >/dev/null 2>&1 && break; sleep 0.1; done
export SWAYSOCK=$(ls $XDG_RUNTIME_DIR/sway-ipc.*.sock | head -1)
python3 tools/live/fake-service.py $XDG_RUNTIME_DIR/glassine-circles/socket /tmp/ctl >/tmp/fake.log 2>&1 &
echo "2 11.81 reported HEADLESS-1" >$XDG_RUNTIME_DIR/glassine/output-scale
mkfifo /tmp/vp; W=$W H=$H $T/examples/vptr </tmp/vp & exec 3>/tmp/vp
sleep 0.5
fail=0
check() { if [ "$2" = "$3" ]; then echo "ok   $1"; else echo "FAIL $1: $2, not $3"; fail=1; fi; }
tap() { awk -v a="$1" 'index($0, $1 " " $2 " " a) == 1 { print "move", $1, $2; exit }' /tmp/hits >&3; sleep 0.1; echo click >&3; sleep 0.6; }
stroke() { # down, and a slanted line; the mouse stays down
  echo "move 120 250" >&3; echo press >&3
  for k in $(seq 20); do echo "move $((120 + k * 12)) $((250 + k * 7))" >&3; echo "sleep 15" >&3; done
  sleep 0.8
}
# what the app said between two marks of its log: the contents of its commits, each once
said() { sed -n "$1,\$p" /tmp/$who.log | grep -oE 'set_content\([0-9]\)' | uniq | tr '\n' ' '; }
at() { echo $(($(wc -l </tmp/$who.log) + 1)); }
# the pixels of the canvas that are neither black nor white
greys() { python3 -c "
import sys; from PIL import Image
h = Image.open(sys.argv[1]).convert('L').crop((220, 480, 760, 820)).histogram(); print('none' if sum(h[1:255]) == 0 else 'some', 'line' if h[0] > 500 else 'empty')" $1; }

for who in pen finger; do
  [ $who = finger ] && export GLASSINE_CIRCLES_FINGER=1
  : >/tmp/hits; WAYLAND_DEBUG=1 $T/glassine-circles-app 2>/tmp/$who.log & APP=$!; sleep 1.5
  check "$who: nothing is said before the drawing page" "$(grep -cE 'set_areas|set_brush' /tmp/$who.log)" 0
  tap OpenDraw
  check "$who: both ends of the pen draw on the canvas" "$(grep -cE 'set_brush\([01], 2, ' /tmp/$who.log) $(grep -c 'set_areas(wl_region' /tmp/$who.log)" "2 1"
  grep -hE 'set_brush|wl_region.*add' /tmp/$who.log | tail -3
  m=$(at); stroke; grim $OUT/$who-down.png
  [ $who = pen ] && want='set_content(4) ' || want='set_content(2) '
  check "$who: what the steps are" "$(said $m)" "$want"
  [ $who = pen ] && want='some line' || want='none line'
  check "$who: greys while it draws" "$(greys $OUT/$who-down.png)" "$want"
  m=$(at); echo release >&3; sleep 1; grim $OUT/$who-up.png
  [ $who = pen ] || check "$who: what comes after" "$(said $m)" 'set_content(2) set_content(4) '
  check "$who: greys in the end" "$(greys $OUT/$who-up.png)" "some line"
  m=$(at); sleep 1.2
  check "$who: then it is quiet" "$(tail -n +$m /tmp/$who.log | grep -c commit)" 0
  tap 'Eraser'
  check "$who: the eraser whitens" "$(grep -cE 'set_brush\([01], 3, ' /tmp/$who.log)" 2
  tap Back; tap Back
  check "$who: no area on other pages" "$(grep -E 'wl_region.*add|set_areas' /tmp/$who.log | tail -2 | grep -c 'wl_region.*add')" 0
  check "$who: no error" "$(kill -0 $APP 2>/dev/null && echo runs; grep -ciE 'wl_display.*error\(' /tmp/$who.log)" "runs
0"
  kill $APP; wait $APP 2>/dev/null
done
cmp -s $OUT/pen-up.png $OUT/finger-up.png; check "pen and finger leave the same picture" $? 0
exit $fail

#!/bin/sh
# SPDX-License-Identifier: GPL-2.0-or-later
# The live run of the app on the host: a headless sway and the fake service in a container (needs
# docker, the image glassine-assistant-dev of GlassineOS/assistant, and
#   docker build -t circles-app-live -f tools/live/live.Dockerfile tools/live).
# Screenshots land in ~/.cache/glassine/circles/app/out/live. SIZES, VOICES and LANGS pick less
# than all (see inside.sh).
set -eu
cd "$(dirname "$0")/../.."
exec tools/live/cargo.sh env SIZES="${SIZES:-536x724 936x702 702x936}" VOICES="${VOICES:-white editorial}" \
  LANGS="${LANGS:-en de}" tools/live/inside.sh

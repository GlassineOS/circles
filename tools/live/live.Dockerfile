# SPDX-License-Identifier: GPL-2.0-or-later
# The image for the tests and the live run of the app (tools/live/run.sh): the assistant's dev
# image (Alpine, Rust, libglassine-ui built from the pinned commit of GlassineOS/ui) plus a
# headless sway, a screenshot tool, Python for the fake service, and DejaVu and EB Garamond.
# Build: docker build -t circles-app-live -f tools/live/live.Dockerfile tools/live
FROM glassine-assistant-dev
RUN apk add --no-cache sway grim dbus python3 font-dejavu mesa-dri-gallium mesa-egl
RUN apk add --no-cache font-eb-garamond || true

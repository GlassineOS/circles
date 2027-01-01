#!/bin/sh
# SPDX-License-Identifier: GPL-2.0-or-later
# Runs a command in the app's build container, in a copy of the app's files with a workspace of
# its own (so that neither the other crates nor the checkout's Cargo.lock are touched):
#   tools/live/cargo.sh cargo test
# Output and caches are kept in ~/.cache/glassine/circles/app. Screenshots land in its out/.
set -eu
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
C=${CIRCLES_CACHE:-$HOME/.cache/glassine/circles/app}
mkdir -p "$C/cargo" "$C/target" "$C/out" "$C/ws"
docker run --rm --memory 6g --cpus 6 --cap-add SYS_NICE --user "$(id -u):$(id -g)" -v /etc/passwd:/etc/passwd:ro \
  -v "$ROOT:/src:ro" -v "$C/ws:/ws" -v "$C/cargo:/cargo" -v "$C/target:/target" -v "$C/out:/out" \
  -e HOME=/tmp -e CARGO_HOME=/cargo -e CARGO_TARGET_DIR=/target -w /ws "${CIRCLES_APP_IMAGE:-circles-app-live}" sh -c '
    rm -rf /ws/crates /ws/po /ws/tools /ws/data
    mkdir -p /ws/crates && cp -r /src/crates/app /ws/crates/ && cp -r /src/po /src/tools /src/data /ws/
    sed "s|^members = .*|members = [\"crates/app\"]|" /src/Cargo.toml >/ws/Cargo.toml
    cp /src/rustfmt.toml /ws/
    exec "$@"' sh "$@"

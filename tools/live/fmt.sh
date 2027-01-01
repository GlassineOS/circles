#!/bin/sh
# SPDX-License-Identifier: GPL-2.0-or-later
# rustfmt for the app's crate, with the toolchain of the build container.
set -eu
cd "$(dirname "$0")/../.."
docker run --rm --user "$(id -u):$(id -g)" -v "$PWD:/w" -w /w circles-app-live \
  sh -c "find crates/app -name '*.rs' ! -name pictures_data.rs | xargs rustfmt --edition 2021 ${1:-}"

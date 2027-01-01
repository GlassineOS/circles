# SPDX-License-Identifier: GPL-2.0-or-later
# Alpine as on the devices, with our package repository: what the package's recipe builds in, and
# what tools/run (this processor) and tools/device-build (others, emulated) use.
FROM alpine:3.24
ADD https://pkgs.glassine.org/keys/glassine-20261015.rsa.pub https://pkgs.glassine.org/keys/glassine-20261231.rsa.pub /etc/apk/keys/
RUN chmod 644 /etc/apk/keys/*.pub \
 && echo https://pkgs.glassine.org/alpine/v3.24/glassine >> /etc/apk/repositories \
 && apk add --no-cache build-base cargo git python3 cairo-dev pango-dev librsvg-dev glib-dev fontconfig-dev \
        wayland-dev libxkbcommon-dev libseccomp-dev glassine-ui-dev \
        rustfmt rust-clippy font-dejavu adwaita-icon-theme iproute2-tc

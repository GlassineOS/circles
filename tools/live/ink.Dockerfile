# SPDX-License-Identifier: GPL-2.0-or-later
# The live run's image with GlassineOS's own compositor, which knows glassine_ink_v1.
# Build: docker build -t circles-app-ink -f tools/live/ink.Dockerfile tools/live
FROM circles-app-live
ADD https://pkgs.glassine.org/keys/glassine-20261015.rsa.pub https://pkgs.glassine.org/keys/glassine-20261231.rsa.pub /etc/apk/keys/
RUN chmod 644 /etc/apk/keys/*.pub \
 && echo https://pkgs.glassine.org/alpine/v3.24/glassine >>/etc/apk/repositories \
 && apk add --no-cache sway-glassine py3-pillow

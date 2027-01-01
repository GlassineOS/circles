# SPDX-License-Identifier: GPL-2.0-or-later
# make check: format, lints, tests. In the development image: tools/run make check
CARGO ?= cargo
PREFIX ?= /usr
SYSCONFDIR ?= /etc
DESTDIR ?=
CARGO_TARGET_DIR ?= target
RELEASE = $(CARGO_TARGET_DIR)/release

.PHONY: all build check fmt install nettest

all: build

build:
	$(CARGO) build --release --locked

fmt:
	$(CARGO) fmt --all

check:
	tools/i18n check
	$(CARGO) fmt --all --check
	$(CARGO) clippy --workspace --all-targets --locked -- -D warnings
	CARGO_PROFILE_TEST_OPT_LEVEL=1 $(CARGO) test --workspace --locked

# Two accounts on a network of their own, in containers: needs docker, so it runs on the host.
CACHE ?= $(HOME)/.cache/glassine/circles/build
nettest:
	tools/run cargo build --locked -p glassine-circles-service
	tools/nettest $(CACHE)/target/debug/glassine-circles-service

install: build
	install -Dm755 $(RELEASE)/glassine-circles-service -t $(DESTDIR)$(PREFIX)/bin
	install -Dm755 $(RELEASE)/glassine-circles-app -t $(DESTDIR)$(PREFIX)/bin
	install -Dm644 data/org.glassine.Circles.desktop -t $(DESTDIR)$(PREFIX)/share/applications
	install -Dm644 data/org.glassine.Circles.svg -t $(DESTDIR)$(PREFIX)/share/icons/hicolor/scalable/apps
	install -Dm644 data/60-circles.conf -t $(DESTDIR)$(SYSCONFDIR)/glassine/sway.d
	tools/i18n compile $(DESTDIR)$(PREFIX)/share/locale
	install -Dm644 LICENSE -t $(DESTDIR)$(PREFIX)/share/licenses/glassine-circles
	install -Dm644 LICENSES/*.txt -t $(DESTDIR)$(PREFIX)/share/licenses/glassine-circles

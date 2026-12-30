PREFIX ?= $(HOME)/.local

.PHONY: build test install uninstall

build:
	cargo build --release

test:
	cargo test

install: build
	install -Dm755 target/release/reloj $(DESTDIR)$(PREFIX)/bin/reloj
	install -Dm644 reloj.desktop $(DESTDIR)$(PREFIX)/share/applications/reloj.desktop
	install -Dm644 assets/reloj.svg $(DESTDIR)$(PREFIX)/share/icons/hicolor/scalable/apps/reloj.svg

uninstall:
	rm -f $(DESTDIR)$(PREFIX)/bin/reloj $(DESTDIR)$(PREFIX)/share/applications/reloj.desktop \
		$(DESTDIR)$(PREFIX)/share/icons/hicolor/scalable/apps/reloj.svg

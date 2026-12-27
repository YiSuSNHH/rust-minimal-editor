NAME := rust-minimal-editor
CRATES := platform/rust/helper platform/rust/config platform/rust/entity platform/rust/i18n packages/rust/editor apps/$(NAME)
VERSION := $(shell sed -n 's/^version = "\(.*\)"/\1/p' apps/$(NAME)/Cargo.toml)
PACKAGE := $(NAME)-$(VERSION)-x86_64-linux
PREFIX ?= $(HOME)/.local

.PHONY: test clippy build package install uninstall

test:
	for crate in $(CRATES); do (cd $$crate && cargo test --locked) || exit 1; done

clippy:
	for crate in $(CRATES); do (cd $$crate && cargo clippy --locked --all-targets -- -D warnings) || exit 1; done

build:
	cd apps/$(NAME) && cargo build --release --locked --target-dir target

# The same folder is used by `make install` and by the download on GitHub.
package: build
	mkdir -p dist/$(PACKAGE)
	cp apps/$(NAME)/target/release/$(NAME) apps/$(NAME)/$(NAME).desktop README.md README.vi.md LICENSE THIRD_PARTY_LICENSES.txt packaging/install.sh packaging/uninstall.sh dist/$(PACKAGE)/
	cp apps/$(NAME)/logo.svg dist/$(PACKAGE)/$(NAME).svg
	tar -C dist -czf dist/$(PACKAGE).tar.gz $(PACKAGE)
	cd dist && sha256sum $(PACKAGE).tar.gz > $(PACKAGE).tar.gz.sha256

install: package
	PREFIX="$(PREFIX)" sh dist/$(PACKAGE)/install.sh

uninstall:
	PREFIX="$(PREFIX)" sh packaging/uninstall.sh

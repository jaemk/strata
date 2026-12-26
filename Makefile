.PHONY: ci fmt lint test test-js crate wasm npm build

# Everything a change has to pass.
ci: fmt lint test test-js crate

fmt:
	cargo fmt --all

lint:
	cargo clippy --all-targets -- -D warnings
	cargo clippy -p strata-wasm --target wasm32-unknown-unknown -- -D warnings

test:
	cargo test

# These compare the wasm, from the packed npm package, with the native build.
test-js: build npm
	node --test 'web/*.test.mjs' 'tests/*.test.mjs'

# Pack git-strata as for crates.io, and build it from that.
crate:
	cargo package --package git-strata --locked --allow-dirty

# Panics name source files. This keeps where they are on this machine out of the wasm, until
# cargo's trim-paths is stable.
wasm: export CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_RUSTFLAGS := \
	--remap-path-prefix=$(or $(CARGO_HOME),$(HOME)/.cargo)=/cargo \
	--remap-path-prefix=$(shell rustc --print sysroot)=/rust \
	--remap-path-prefix=$(CURDIR)=/strata
# Needs `rustup target add wasm32-unknown-unknown`.
wasm:
	cargo build --profile wasm -p strata-wasm --target wasm32-unknown-unknown
	install -m 644 target/wasm32-unknown-unknown/wasm/strata_wasm.wasm web/strata.wasm

# target/npm/jaemk-strata-VERSION.tgz
npm: wasm
	bin/npm-package.sh target/npm

build:
	cargo build --release

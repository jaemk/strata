.PHONY: ci fmt lint test test-js build

# Everything a change has to pass.
ci: fmt lint test test-js

fmt:
	cargo fmt

lint:
	cargo clippy --all-targets -- -D warnings

test:
	cargo test

test-js:
	node --test 'web/*.test.mjs'

build:
	cargo build --release

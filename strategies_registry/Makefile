default: build

all: test

test: build
	cargo test

build:
	cargo build --target wasm32v1-none --release
	stellar contract optimize --wasm ../target/wasm32v1-none/release/strategies_registry.wasm
	@rm ../target/wasm32v1-none/release/strategies_registry.wasm

fmt:
	cargo fmt --all --check

clean:
	cargo clean

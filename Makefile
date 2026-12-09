.PHONY: help clean test build package

PLUGIN_NAME := hackernews
WASM_TARGET := wasm32-wasip1
WASM_OUT := target/$(WASM_TARGET)/release/wox_plugin_hackernews.wasm
DIST_DIR := dist
CARGO := $(shell if [ -x "$$HOME/.cargo/bin/cargo" ]; then echo "$$HOME/.cargo/bin/cargo"; else echo cargo; fi)

help:
	@echo "Available commands:"
	@echo "  make test    - Run Rust unit tests"
	@echo "  make build   - Build wasm32-wasip1 release binary"
	@echo "  make package - Build and package wox.plugin.$(PLUGIN_NAME).wox"
	@echo "  make clean   - Remove build artifacts"

clean:
	rm -rf $(DIST_DIR) target wox.plugin.$(PLUGIN_NAME).wox

test:
	$(CARGO) test

build:
	$(CARGO) build --target $(WASM_TARGET) --release
	rm -rf $(DIST_DIR)
	mkdir -p $(DIST_DIR)/images
	cp $(WASM_OUT) $(DIST_DIR)/wox_plugin_hackernews.wasm
	cp plugin.json $(DIST_DIR)/plugin.json
	cp images/app.svg $(DIST_DIR)/images/app.svg

package: build
	rm -f wox.plugin.$(PLUGIN_NAME).wox
	cd $(DIST_DIR) && zip -r ../wox.plugin.$(PLUGIN_NAME).wox .
	rm -rf $(DIST_DIR)

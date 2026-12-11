APP := target/apple-app/Build/Products/Debug/Sanson PDF.app
PROJECT := apple/SansonPDF/SansonPDF.xcodeproj
ARCH := $(shell uname -m)
RUST_BIN := $(shell if command -v rustup >/dev/null 2>&1; then rustup which cargo 2>/dev/null | xargs dirname 2>/dev/null; fi)
CARGO_CMD = env PATH="$(if $(RUST_BIN),$(RUST_BIN):)$(PATH)" cargo

.PHONY: mac run test test-rust test-mac xcode dmg release site

mac:
	$(CARGO_CMD) run --locked -p xtask -- mac-app

dmg:
	$(CARGO_CMD) run --locked -p xtask -- mac-release

release:
	$(CARGO_CMD) run --locked -p xtask -- release

run: mac
	$(if $(strip $(PDF)),open -a "$(APP)" "$(PDF)",open "$(APP)")

test: test-rust test-mac

test-rust:
	$(CARGO_CMD) test --locked -p sanson-core -p sanson-ffi

test-mac: mac
	swift test --package-path apple/SansonCore
	xcodebuild -project "$(PROJECT)" -scheme SansonPDF \
	  -derivedDataPath target/apple-app-test -destination 'platform=macOS,arch=$(ARCH)' test

xcode:
	$(CARGO_CMD) run --locked -p xtask -- apple
	xcodegen --spec apple/SansonPDF/project.yml
	open "$(PROJECT)"

site:
	cd web && npm ci && npm run build

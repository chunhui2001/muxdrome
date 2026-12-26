# muxdrome 快捷指令
#
#   make update               更新依赖（刷新 Cargo.lock）
#   make build-cli            调试构建 CLI
#   make package-cli          发布构建，并把 CLI 二进制打成 dist/ 归档
#   make run-cli ARGS=…       调试构建并运行（ARGS 原样传给 muxdrome-cli）
#   make run-release-cli ARGS=…   运行 CLI 的 release 可执行文件
#   make build-gui            调试构建 GUI（默认 GUI_PROVIDER=gpui；可选 GUI_PROVIDER=iced）
#   make run-gui              调试构建并启动 GUI 窗口
#   make run-release-gui      发布构建并启动 GUI 窗口
#   make package-gui          发布构建，并把 GUI 二进制打成 dist/ 归档
#   make package-gui-dmg-apple  发布构建 Apple Silicon GUI，并打成 DMG
#   make package-gui-dmg-intel  发布构建 Intel GUI，并打成 DMG
#   make release-tag          推送当前分支、打 tag、创建 GitHub Release
#
# ARGS 示范：
#   make run-cli ARGS=--help
#   make run-cli ARGS=doctor
#   make run-cli ARGS=devices
#   make run-cli ARGS=connect
#   make run-cli ARGS=quit
#   make run-cli ARGS=certs
#   make run-cli ARGS='sign ./app-unsigned.ipa'
#   make run-cli ARGS='install ./app-unsigned.ipa'
#   make run-release-cli ARGS=certs

CARGO       ?= cargo

# gpui = gpui-kit shell (default). iced = iced shell.
# GUI_PROVIDER         ?= gpui
GUI_PROVIDER         ?= iced

ifeq ($(filter $(GUI_PROVIDER),gpui iced),)
$(error GUI_PROVIDER must be gpui or iced)
endif

GUI_CARGO_FLAGS := --no-default-features --features $(GUI_PROVIDER)
LOG_TAG		?=info,iced_winit=off,iced_wgpu=off,iced_runtime=off,wgpu_core=off,wgpu_hal=off,naga=off
# LOG_TAG		?=debug,iced_winit=off,iced_wgpu=off,iced_runtime=off,wgpu_core=off,wgpu_hal=off,naga=off

# Strip surrounding quotes with tr octal \042 so this line has no raw " (keeps editor highlighting intact).
VERSION := $(shell awk '/^version = / { print $$3; exit }' Cargo.toml | tr -d '\042')
HOST    := $(shell rustc -vV | awk '/^host:/ { print $$2 }')
DIST    := dist

CLI_BIN     ?= muxdrome-cli
GUI_BIN     ?= muxdrome-gui

CLI_ARCHIVE := $(DIST)/$(CLI_BIN)-$(VERSION)-$(HOST).tar.gz
GUI_ARCHIVE := $(DIST)/$(GUI_BIN)-$(VERSION)-$(HOST).tar.gz

GUI_DMG_APPLE := $(DIST)/$(GUI_BIN)-$(VERSION)-apple-silicon.dmg
GUI_DMG_INTEL := $(DIST)/$(GUI_BIN)-$(VERSION)-intel.dmg

RELEASE_CLI_BIN := target/release/$(CLI_BIN)
RELEASE_GUI_BIN := target/release/$(GUI_BIN)
CLI_PACKAGE ?= muxdrome-cli
GUI_PACKAGE ?= muxdrome-gui

GUI_BUNDLE_ID ?= com.muxdrome.gui
GUI_APP_NAME ?= MuxDrome
# 默认 ad-hoc（-）。Developer ID 公证需同时设置 GUI_CODESIGN_IDENTITY 与 GUI_NOTARY_PROFILE。
GUI_CODESIGN_IDENTITY ?= -
GUI_NOTARY_PROFILE ?=
GUI_APP_ICON ?= crates/gui/assets/AppIcon.icns
GUI_DMG_TARGET ?=
GUI_DMG_OUTPUT ?=
GUI_DMG_STAGING = target/dmg/$(GUI_DMG_TARGET)
GUI_APP_PATH = $(GUI_DMG_STAGING)/$(GUI_APP_NAME).app
GUI_APP_CONTENTS = $(GUI_APP_PATH)/Contents
GUI_NOTARY_DIR = target/notary/$(GUI_DMG_TARGET)
GUI_NOTARY_ZIP = $(GUI_NOTARY_DIR)/$(GUI_APP_NAME).zip

RELEASE_ASSETS := $(CLI_ARCHIVE) $(CLI_ARCHIVE).sha256 \
	$(GUI_ARCHIVE) $(GUI_ARCHIVE).sha256 \
	$(GUI_DMG_APPLE) $(GUI_DMG_APPLE).sha256 \
	$(GUI_DMG_INTEL) $(GUI_DMG_INTEL).sha256

.PHONY: help update build-cli package-cli run-cli run-release-cli build-gui run-gui run-release-gui package-gui \
	package-gui-dmg-apple package-gui-dmg-intel _package-gui-dmg release-tag

.DEFAULT_GOAL := help

help: ## 显示快捷指令
	@echo muxdrome
	@echo ''
	@echo '  make update                         更新依赖（cargo update，写入 Cargo.lock）'
	@echo '  make build-cli                      调试构建 CLI'
	@echo '  make package-cli                    发布构建并打包到 $(CLI_ARCHIVE)'
	@echo '  make run-cli ARGS=…                 调试构建并运行，参数经 ARGS 传入'
	@echo '  make run-release-cli ARGS=…         构建并运行 $(RELEASE_CLI_BIN)'
	@echo '  make build-gui GUI_PROVIDER=gpui|iced        调试构建 GUI（默认 $(GUI_PROVIDER)）'
	@echo '  make run-gui GUI_PROVIDER=gpui|iced          调试构建并启动 GUI 窗口'
	@echo '  make run-release-gui GUI_PROVIDER=gpui|iced  发布构建并启动 GUI 窗口'
	@echo '  make package-gui GUI_PROVIDER=gpui|iced      发布构建并打包到 $(GUI_ARCHIVE)'
	@echo '  make package-gui-dmg-apple                  发布构建 Apple Silicon GUI 并打包到 $(GUI_DMG_APPLE)'
	@echo '  make package-gui-dmg-intel                  发布构建 Intel GUI 并打包到 $(GUI_DMG_INTEL)'
	@echo '  make release-tag                    推送当前分支、打 v$(VERSION) tag，并创建 GitHub Release'
	@echo ''
	@echo 'ARGS 示范（run-cli / run-release-cli 通用）：'
	@echo '  RUST_LOG=debug make run-cli ARGS=--help'
	@echo '  RUST_LOG=debug make run-cli ARGS=doctor'
	@echo '  RUST_LOG=debug make run-cli ARGS=devices'
	@echo '  RUST_LOG=debug make run-cli ARGS=connect'
	@echo '  RUST_LOG=debug make run-cli ARGS=quit'
	@echo '  RUST_LOG=debug make run-cli ARGS=certs'
	@echo "  RUST_LOG=debug make run-cli ARGS='sign ./app-unsigned.ipa'"
	@echo "  RUST_LOG=debug make run-cli ARGS='sign ./app-unsigned.ipa --udid 00008120-00066CE114380032'  # 新设备首次签名时登记 UDID；老设备可省略"
	@echo "  RUST_LOG=debug make run-cli ARGS='sign ./app-unsigned.ipa --name Demo --bundle-id com.example.app'"
	@echo "  RUST_LOG=debug make run-cli ARGS='install ~/.config/muxdrome/work/app-signed.ipa'"
	@echo "  RUST_LOG=debug make run-cli ARGS='install ~/.config/muxdrome/work/app-signed.ipa --udid 00008120-00066CE114380032'"
	@echo "  RUST_LOG=debug make run-cli ARGS='refresh'"
	@echo "  RUST_LOG=debug make run-cli ARGS='refresh com.example.app.TEAMID'"
	@echo '  RUST_LOG=debug make run-release-cli ARGS=certs'
	@echo '  make run-gui'
	@echo '  make run-gui GUI_PROVIDER=iced'
	@echo '  make run-release-gui'
	@echo '  make run-release-gui GUI_PROVIDER=iced'
	@echo '  make package-gui'
	@echo '  make package-gui GUI_PROVIDER=gpui'
	@echo '  make package-gui-dmg-apple'
	@echo '  make package-gui-dmg-intel'
	@echo '  make package-gui-dmg-intel GUI_PROVIDER=iced'
	@echo ''
	@echo '当前版本 $(VERSION)  目标 $(HOST)'

update: ## 更新依赖
	$(CARGO) update

build-cli: ## 调试构建 CLI
	$(CARGO) build -p $(CLI_PACKAGE)

package-cli: ## 发布构建并打包 CLI 二进制
	$(CARGO) build --release -p $(CLI_PACKAGE)
	mkdir -p $(DIST)
	rm -f $(CLI_ARCHIVE) $(CLI_ARCHIVE).sha256
	tar -C target/release -czf $(CLI_ARCHIVE) $(CLI_BIN)
	shasum -a 256 $(CLI_ARCHIVE) > $(CLI_ARCHIVE).sha256
	@echo "packed $(CLI_ARCHIVE)"
	@cat $(CLI_ARCHIVE).sha256

## 调试构建并运行 CLI
# make run-cli ARGS="doctor"
run-cli:
	MUXDROME_CURL_LOG=1 RUST_LOG=$(LOG_TAG) $(CARGO) run -p $(CLI_PACKAGE) -- $(ARGS)

## 构建并运行 CLI 的 release 可执行文件
# make run-release-cli ARGS="doctor"
run-release-cli:
	$(CARGO) build --release -p $(CLI_PACKAGE)
	MUXDROME_CURL_LOG=1 RUST_LOG=$(LOG_TAG) ./$(RELEASE_CLI_BIN) $(ARGS)

## 调试构建 GUI
# GUI_PROVIDER=gpui（默认，gpui-kit）：完整 Xcode、Metal Toolchain 与 rustc 1.100+，见 docs/11-gpui-build-env.md
# GUI_PROVIDER=iced：本机 Command Line Tools 即可
build-gui:
	@# cargo build -p muxdrome-gui --no-default-features --features gpui
	@# cargo build -p muxdrome-gui --no-default-features --features iced
	$(CARGO) build -p $(GUI_PACKAGE) $(GUI_CARGO_FLAGS)

## 调试构建并启动 GUI
# make run-gui
# make run-gui GUI_PROVIDER=iced
run-gui:
	MUXDROME_CURL_LOG=1 RUST_LOG=$(LOG_TAG) $(CARGO) run -p $(GUI_PACKAGE) $(GUI_CARGO_FLAGS) -- $(ARGS)

## 发布构建并启动 GUI
# make run-release-gui
# make run-release-gui GUI_PROVIDER=iced
run-release-gui:
	$(CARGO) build --release -p $(GUI_PACKAGE) $(GUI_CARGO_FLAGS)
	MUXDROME_CURL_LOG=1 RUST_LOG=$(LOG_TAG) ./$(RELEASE_GUI_BIN) $(ARGS)

## 发布构建并打包 GUI
# GUI_PROVIDER=gpui 或 GUI_PROVIDER=iced；归档名带上壳名，避免互相覆盖
# make package-gui
# make package-gui GUI_PROVIDER=gpui
package-gui:
	$(CARGO) build --release -p $(GUI_PACKAGE) $(GUI_CARGO_FLAGS)
	mkdir -p $(DIST)
	rm -f $(GUI_ARCHIVE) $(GUI_ARCHIVE).sha256
	tar -C target/release -czf $(GUI_ARCHIVE) $(GUI_BIN)
	shasum -a 256 $(GUI_ARCHIVE) > $(GUI_ARCHIVE).sha256
	@echo "packed $(GUI_ARCHIVE)"
	@cat $(GUI_ARCHIVE).sha256

## 发布构建并打包 GUI DMG。两个目标分别支持 Apple Silicon 和 Intel。
# GUI_PROVIDER 与 package-gui 相同。默认 ad-hoc 签名；hdiutil 打出拖到 Applications 的磁盘镜像。
package-gui-dmg-apple: ## 打包 Apple Silicon (arm64) GUI DMG
	@$(MAKE) --no-print-directory _package-gui-dmg GUI_DMG_TARGET=aarch64-apple-darwin GUI_DMG_OUTPUT=$(GUI_DMG_APPLE)

package-gui-dmg-intel: ## 打包 Intel (x86_64) GUI DMG
	@$(MAKE) --no-print-directory _package-gui-dmg GUI_DMG_TARGET=x86_64-apple-darwin GUI_DMG_OUTPUT=$(GUI_DMG_INTEL)

_package-gui-dmg:
	@test -n "$(GUI_DMG_TARGET)" && test -n "$(GUI_DMG_OUTPUT)" || { \
		echo "内部目标需要 GUI_DMG_TARGET 和 GUI_DMG_OUTPUT"; \
		exit 1; \
	}
	@rustup target list --installed 2>/dev/null | grep -qx "$(GUI_DMG_TARGET)" || { \
		echo "缺少 Rust target $(GUI_DMG_TARGET)，请先执行：rustup target add $(GUI_DMG_TARGET)"; \
		exit 1; \
	}
	$(CARGO) build --release -p $(GUI_PACKAGE) $(GUI_CARGO_FLAGS) --target $(GUI_DMG_TARGET)
	rm -rf "$(GUI_DMG_STAGING)" "$(GUI_NOTARY_DIR)"
	mkdir -p "$(GUI_APP_CONTENTS)/MacOS" "$(GUI_APP_CONTENTS)/Resources"
	COPYFILE_DISABLE=1 cp "target/$(GUI_DMG_TARGET)/release/$(GUI_BIN)" "$(GUI_APP_CONTENTS)/MacOS/$(GUI_BIN)"
	chmod 755 "$(GUI_APP_CONTENTS)/MacOS/$(GUI_BIN)"
	COPYFILE_DISABLE=1 cp "$(GUI_APP_ICON)" "$(GUI_APP_CONTENTS)/Resources/AppIcon.icns"
	@printf '%s\n' \
		'<?xml version="1.0" encoding="UTF-8"?>' \
		'<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">' \
		'<plist version="1.0">' \
		'<dict>' \
		'  <key>CFBundleDevelopmentRegion</key><string>en</string>' \
		'  <key>CFBundleExecutable</key><string>$(GUI_BIN)</string>' \
		'  <key>CFBundleIconFile</key><string>AppIcon</string>' \
		'  <key>CFBundleIdentifier</key><string>$(GUI_BUNDLE_ID)</string>' \
		'  <key>CFBundleInfoDictionaryVersion</key><string>6.0</string>' \
		'  <key>CFBundleName</key><string>$(GUI_APP_NAME)</string>' \
		'  <key>CFBundleDisplayName</key><string>$(GUI_APP_NAME)</string>' \
		'  <key>CFBundlePackageType</key><string>APPL</string>' \
		'  <key>CFBundleShortVersionString</key><string>$(VERSION)</string>' \
		'  <key>CFBundleVersion</key><string>$(VERSION)</string>' \
		'  <key>NSHighResolutionCapable</key><true/>' \
		'</dict>' \
		'</plist>' > "$(GUI_APP_CONTENTS)/Info.plist"
	printf 'APPL????' > "$(GUI_APP_CONTENTS)/PkgInfo"
	@if [ "$(GUI_CODESIGN_IDENTITY)" = "-" ]; then \
		codesign --force --sign - "$(GUI_APP_CONTENTS)/MacOS/$(GUI_BIN)"; \
		codesign --force --sign - "$(GUI_APP_PATH)"; \
	else \
		codesign --force --options runtime --sign "$(GUI_CODESIGN_IDENTITY)" "$(GUI_APP_CONTENTS)/MacOS/$(GUI_BIN)"; \
		codesign --force --options runtime --sign "$(GUI_CODESIGN_IDENTITY)" "$(GUI_APP_PATH)"; \
	fi
	codesign --verify --verbose=4 "$(GUI_APP_PATH)"
	@if [ -n "$(GUI_NOTARY_PROFILE)" ] && [ "$(GUI_CODESIGN_IDENTITY)" != "-" ]; then \
		set -e; \
		mkdir -p "$(GUI_NOTARY_DIR)"; \
		ditto -c -k --keepParent "$(GUI_APP_PATH)" "$(GUI_NOTARY_ZIP)"; \
		xcrun notarytool submit "$(GUI_NOTARY_ZIP)" --keychain-profile "$(GUI_NOTARY_PROFILE)" --wait; \
		xcrun notarytool staple "$(GUI_APP_PATH)"; \
		stapler -v "$(GUI_APP_PATH)"; \
	fi
	mkdir -p "$(DIST)"
	rm -f "$(GUI_DMG_OUTPUT)" "$(GUI_DMG_OUTPUT).sha256"
	rm -f "$(GUI_DMG_STAGING)/Applications"
	ln -s /Applications "$(GUI_DMG_STAGING)/Applications"
	hdiutil create -volname "$(GUI_APP_NAME) $(VERSION)" -srcfolder "$(GUI_DMG_STAGING)" -ov -format UDZO "$(GUI_DMG_OUTPUT)"
	shasum -a 256 "$(GUI_DMG_OUTPUT)" > "$(GUI_DMG_OUTPUT).sha256"
	@echo "packed $(GUI_DMG_OUTPUT)"
	@cat "$(GUI_DMG_OUTPUT).sha256"

# 用 Cargo.toml 里的 version 打 release。改版本后再执行。
# 先检查再打包，避免工作区不干净或 tag 已存在时白做一次发布构建。
release-tag: ## 推送、打 tag、创建 GitHub Release
	@if [ -n "$$(git status --porcelain --untracked-files=all)" ]; then \
		echo "工作区有未提交改动，提交后再打 release"; \
		git status --short; \
		exit 1; \
	fi
	@if git rev-parse -q --verify "refs/tags/v$(VERSION)" >/dev/null; then \
		echo "tag v$(VERSION) 已存在，先改 Cargo.toml 里的 version"; \
		exit 1; \
	fi
	$(MAKE) package-cli package-gui package-gui-dmg-apple package-gui-dmg-intel
	git push origin HEAD
	git tag -a "v$(VERSION)" -m "muxdrome $(VERSION)"
	git push origin "refs/tags/v$(VERSION)"
	gh release create "v$(VERSION)" $(RELEASE_ASSETS) \
		--title "muxdrome $(VERSION)" \
		--notes "muxdrome $(VERSION)"

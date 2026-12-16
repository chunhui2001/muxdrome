# muxdrome 快捷指令
#
#   make update               更新依赖（刷新 Cargo.lock）
#   make build                调试构建
#   make package              发布构建，并把二进制打成 dist/ 归档
#   make run ARGS="doctor"          调试构建并运行
#   make run-release ARGS="doctor"  运行 release 可执行文件
#   make release                    推送当前分支、打 tag、创建 GitHub Release

CARGO   ?= cargo
PACKAGE ?= muxdrome-cli
BIN     ?= muxdrome

VERSION := $(shell awk '/^version = / { gsub(/"/, "", $$3); print $$3; exit }' Cargo.toml)
HOST    := $(shell rustc -vV | awk '/^host:/ { print $$2 }')
DIST    := dist
ARCHIVE := $(DIST)/$(BIN)-$(VERSION)-$(HOST).tar.gz
RELEASE_BIN := target/release/$(BIN)

.PHONY: help update build package run run-release release

.DEFAULT_GOAL := help

help: ## 显示快捷指令
	@printf '%s\n' \
		'muxdrome' \
		'' \
		'  make update                         更新依赖（cargo update，写入 Cargo.lock）' \
		'  make build                          调试构建' \
		'  make package                        发布构建并打包到 $(ARCHIVE)' \
		'  make run ARGS="doctor"              调试构建并运行，参数经 ARGS 传入' \
		'  make run-release ARGS="doctor"      构建并运行 $(RELEASE_BIN)' \
		'  make release                        推送当前分支、打 v$(VERSION) tag，并创建 GitHub Release' \
		'' \
		'当前版本 $(VERSION)  目标 $(HOST)'

update: ## 更新依赖
	$(CARGO) update

build: ## 调试构建
	$(CARGO) build -p $(PACKAGE)

package: ## 发布构建并打包二进制
	$(CARGO) build --release -p $(PACKAGE)
	mkdir -p $(DIST)
	rm -f $(ARCHIVE) $(ARCHIVE).sha256
	tar -C target/release -czf $(ARCHIVE) $(BIN)
	shasum -a 256 $(ARCHIVE) > $(ARCHIVE).sha256
	@echo "packed $(ARCHIVE)"
	@cat $(ARCHIVE).sha256

## 调试构建并运行
# make run ARGS="doctor"
run:
	$(CARGO) run -p $(PACKAGE) -- $(ARGS)

## 构建并运行 release 可执行文件
# make run-release ARGS="doctor"
run-release:
	$(CARGO) build --release -p $(PACKAGE)
	./$(RELEASE_BIN) $(ARGS)

# 用 Cargo.toml 里的 version 打 release。改版本后再执行。
# 先检查再打包，避免工作区不干净或 tag 已存在时白做一次发布构建。
release: ## 推送、打 tag、创建 GitHub Release
	@if [ -n "$$(git status --porcelain --untracked-files=all)" ]; then \
		echo "工作区有未提交改动，提交后再打 release"; \
		git status --short; \
		exit 1; \
	fi
	@if git rev-parse -q --verify "refs/tags/v$(VERSION)" >/dev/null; then \
		echo "tag v$(VERSION) 已存在，先改 Cargo.toml 里的 version"; \
		exit 1; \
	fi
	$(MAKE) package
	git push origin HEAD
	git tag -a "v$(VERSION)" -m "muxdrome $(VERSION)"
	git push origin "refs/tags/v$(VERSION)"
	gh release create "v$(VERSION)" "$(ARCHIVE)" "$(ARCHIVE).sha256" \
		--title "muxdrome $(VERSION)" \
		--notes "muxdrome $(VERSION)"

# Phase 3 迭代 1 — GUI spike 快捷指令
#
#   make help
#   make egui / iced / tauri / gpui / gpui-kit   开窗（可手动点按钮）
#   make egui-auto / iced-auto / …          SPIKE_AUTO_QUIT=1 自动跑完退出
#   make tauri-install                      首次：npm install
#
# 在 spikes/ 下执行；勿在 gui-tauri/ 裸 cargo run（会冒泡到根 muxdrome）。

CARGO ?= cargo
NPM   ?= npm

# 传 AUTO=1 等价 *-auto，例如：make egui AUTO=1
AUTO ?=
ifeq ($(AUTO),1)
SPIKE_ENV := SPIKE_AUTO_QUIT=1
else
SPIKE_ENV :=
endif

.PHONY: help egui iced tauri gpui gpui-kit \
	egui-auto iced-auto tauri-auto gpui-auto gpui-kit-auto \
	tauri-install

.DEFAULT_GOAL := help

help: ## 显示快捷指令
	@echo 'spikes GUI prototypes'
	@echo ''
	@echo '  make egui              运行 gui-egui'
	@echo '  make iced              运行 gui-iced'
	@echo '  make tauri             运行 gui-tauri（npm run dev；先 make tauri-install）'
	@echo '  make gpui              运行 gui-gpui（需完整 Xcode、Metal Toolchain、rustc 1.100+）'
	@echo '  make gpui-kit          运行 gui-gpui-kit（环境同 gpui）'
	@echo ''
	@echo '  make egui-auto         同上 + SPIKE_AUTO_QUIT=1'
	@echo '  make iced-auto'
	@echo '  make tauri-auto'
	@echo '  make gpui-auto'
	@echo '  make gpui-kit-auto'
	@echo '  make egui AUTO=1       任意目标加 AUTO=1 亦可'
	@echo ''
	@echo '  make tauri-install     cd gui-tauri && npm install'
	@echo ''

egui: ## 运行 egui spike
	cd gui-egui && $(SPIKE_ENV) $(CARGO) run

iced: ## 运行 iced spike
	cd gui-iced && $(SPIKE_ENV) $(CARGO) run

tauri: tauri-install ## 运行 Tauri spike（勿 cargo run 本目录）
	cd gui-tauri && $(SPIKE_ENV) $(NPM) run dev

gpui: ## 运行 gpui spike
	cd gui-gpui && $(SPIKE_ENV) $(CARGO) run

gpui-kit: ## 运行 gpui-kit spike
	cd gui-gpui-kit && $(SPIKE_ENV) $(CARGO) run

egui-auto: ## egui + 自动退出
	@$(MAKE) egui AUTO=1

iced-auto: ## iced + 自动退出
	@$(MAKE) iced AUTO=1

tauri-auto: ## tauri + 自动退出
	@$(MAKE) tauri AUTO=1

gpui-auto: ## gpui + 自动退出
	@$(MAKE) gpui AUTO=1

gpui-kit-auto: ## gpui-kit + 自动退出
	@$(MAKE) gpui-kit AUTO=1

tauri-install: ## 安装 Tauri spike 的 npm 依赖
	cd gui-tauri && $(NPM) install

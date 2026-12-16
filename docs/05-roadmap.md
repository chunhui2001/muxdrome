# 路线图

## Phase 0 — 文档与仓库

- [x] 建立仓库与脚手架
- [x] 背景 / 架构 / 开源 / 限制 / 未签名 IPA 衔接文档
- [x] Cargo workspace + 空 CLI 脚手架

## Phase 1 — MVP CLI（签 + 装）（当前）

验收标准：在一台已信任的 iPhone 上，用免费 Apple ID 安装自有流水线产出的 unsigned IPA，App 能打开到启动页。

迭代拆分、每步验收清单和功能测试点见 [07-phase1-plan.md](07-phase1-plan.md)。

- [ ] 接入 `isideload::init` + minimal 示例等价流程
- [ ] `muxdrome devices` 列出已连接设备
- [ ] `muxdrome install <ipa>`：登录 → 门户 → 重签 → 安装
- [ ] 2FA 交互输入
- [ ] 可读错误（未配对、证书满、安装失败）
- [ ] 密钥不写进仓库；本地配置目录约定落地

## Phase 2 — 实用增强

- [ ] `--bundle-id` / `--name` 覆盖
- [ ] `--udid` 指定设备
- [ ] 安装进度输出
- [ ] `muxdrome refresh <bundle-id>` 或按已装列表刷新
- [ ] 脱敏 debug 日志

## Phase 3 — 体验

- [ ] Wi‑Fi 安装（依赖配对与网络条件）
- [ ] 后台 / 定时刷新守护（可选 launchd）
- [ ] 简单 GUI（egui 或 Tauri），复用同一库

## Phase 4 — 高级（按需）

- [ ] dylib / framework 注入
- [ ] 去 app extension 以省 App ID 额度
- [ ] Apple Silicon Mac 安装 iOS App
- [ ] 与应用仓库 Makefile 集成：`make sideload-ios`

## 明确延后

- 完整复制 Sideloadly 全部长尾功能
- Windows 优先支持（可后做；先 macOS）
- 付费账号 App Store 上传（已有正式签名 / Transporter 路径）

## 里程碑记录

| 日期 | 里程碑 |
|------|--------|
| 2026-12-13 | 仓库与背景文档建立 |
| 2026-12-13 | 定名 muxdrome；文档去产品耦合 |
| 2026-12-17 | Phase 1 迭代 1：钉住 isideload 0.6.4 与 idevice 0.1.68，启动时 init，doctor 打出版本 |
| 2026-12-17 | Phase 1 迭代 2：本地配置目录 `$MUXDROME_HOME`，doctor 报告路径和邮箱 |
| 2026-12-17 | Phase 1 迭代 3：`devices` 经 usbmuxd 列出 UDID、连接类型和设备号 |

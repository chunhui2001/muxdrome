# 开源版图

优先 **库组合 + 参考实现**，避免闭源逆向。

## 核心库

| 项目 | 语言 | 用途 | License（以仓库为准） |
|------|------|------|------------------------|
| [nab138/isideload](https://github.com/nab138/isideload) | Rust | 连接 Apple ID 账号、门户、签名、安装封装 | MIT |
| [jkcoxson/idevice](https://github.com/jkcoxson/idevice) | Rust | usbmuxd / lockdown / AFC / installation_proxy 等 | MIT |
| apple-codesign 系（含社区 fork / quick 变体） | Rust | IPA / bundle 代码签名 | 以具体 crate 为准 |

`isideload` 文档明确依赖 `idevice`，并参考了 Impactor 的证书/P12 处理与 Dadoum Sideloader 对私有开发者接口的用法。

## 完整应用（可读源码对照）

| 项目 | 说明 |
|------|------|
| [claration/Impactor](https://github.com/claration/Impactor) | 跨平台侧载应用；流程说明清晰（注册设备 → 证书 → App ID → profile → codesign → install） |
| [van1dalgrr-arch/sideport](https://github.com/van1dalgrr-arch/sideport) | 终端侧载；强调纯 Rust 协议栈 + `isideload` 签名 |
| [llamajose/signer](https://github.com/llamajose/signer) | 机上签名方向；同样 vendored `isideload` / `idevice`（可作边界参考，不必作为主路径） |

## 建议采用策略

**路径 A（当前）**

1. **`isideload` 已 vendoring 进本仓库**（`third_party/isideload`，MIT，见该目录 `VENDOR.md` / `LICENSE`），path 依赖，可直接改源码；**不再** crates.io / git 引用上游仓库。
2. `idevice` 仍用 crates.io 钉死版本。
3. 自写 CLI：`muxdrome install ./app.ipa`。
4. 兼容性问题可对照 Impactor 等开源实现；与上游官方 crate 同步时按 `VENDOR.md` 手工合并。

**路径 B（更深可控）**

1. 设备层自己基于 `idevice`（或自研协议，成本高）。
2. 门户层对照开源重新封装，进一步减少对 vendored `isideload` 的依赖面。

**不推荐**

- 反编译 Sideloadly 二进制作为主参考。
- 从零实现全部 Apple 私有 Developer Services（除非现有库长期不可用）。

## 本地调研 checklist

克隆后建议阅读：

- [ ] `isideload` 的 `examples/minimal`
- [ ] Impactor README「How it works」
- [ ] sideport 中 usbmuxd → lockdown → AFC → install 的调用链
- [ ] 当前目标 iOS 版本下 pairing / installation 的已知 breaking change

## GUI 壳（Phase 3）

正式 GUI 选型见 [10-gui-tech-choice.md](10-gui-tech-choice.md)：**gpui-kit**（次选裸 gpui）。当前构建默认使用 iced，也可用 `GUI_PROVIDER=gpui` 选择 gpui-kit；放弃原生感硬约束后再评估 Tauri；本阶段不用 egui。业务仍只走共享 core，不在 UI 层复制门户 / 签名。`GUI_PROVIDER=gpui` 的构建环境见 [11-gpui-build-env.md](11-gpui-build-env.md)。

## 与本仓库的关系

本仓库定位为 **自有产品化侧载工具**（CLI 优先，可对接未签名 IPA 打包流水线），代码可吸收上游库；文档记录选型与分叉原因，升级依赖时回看本文。

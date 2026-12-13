# 背景

## 要解决什么问题

在 macOS 上把自建的 iOS 应用安装到真机时，常见路径有：

| 路径 | 优点 | 痛点 |
|------|------|------|
| Xcode + 付费开发者账号 | 官方、稳定 | 年费；流水线重 |
| Sideloadly | GUI 成熟、功能全 | 闭源；Gatekeeper / 版本兼容时常翻车 |
| AltStore / SideStore | 自动刷新生态好 | 依赖 AltServer / 配对；链路长 |
| 自研 Rust CLI/GUI | 可控、可修兼容、可对接自家 CI | 需自建与维护 |

本项目选择自研，直接动机：

1. **Sideloadly 存在兼容性 / 公证（Gatekeeper）问题**，影响日常装包。
2. 开发者具备 **Rust** 能力，适合做系统向工具（网络、加密、设备协议）。
3. 已有明确输入：自有应用流水线产出的 **未签名 IPA**，只需「重签 + 安装」。

## Sideloadly 是什么（对照）

Sideloadly 是 Windows / macOS 桌面侧载工具：用 Apple ID 给 IPA 签开发者签名并装到 iPhone / iPad / Apple Silicon Mac / Apple TV。官方 changelog 称其**核心已用 Rust 重写**；整体闭源。

本仓库**不以逆向 Sideloadly 为路径**，而是实现同类能力，并优先对接开源库。

## 能力边界（第一版要对齐的）

最小「同等核心」：

- 使用免费或付费 Apple ID
- 对本地 `.ipa` 重签
- USB 安装到已信任设备
- 可选：改 Bundle ID / 显示名（装多个或避开冲突）

可后置：Wi‑Fi 安装、后台自动刷新、tweak 注入、JIT、Apple TV、完整 GUI。

## 非目标

- 分发盗版或无权安装的应用
- 绕过设备完整性校验 / 越狱 exploit
- 批量滥用 Apple 开发者接口做灰产分发

仅用于本机开发与自有应用侧载。

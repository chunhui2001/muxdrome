# muxdrome

用 Rust 实现的 iOS / Apple Silicon 侧载工具（Sideloadly 类替代方案）。

目标：把本地未签名 `.ipa` 用免费或付费 Apple ID 重签后，经 USB / Wi‑Fi 安装到本机信任的设备上。

> 状态：Phase 1 / Phase 2 已完成，最新发布 [v0.1.5](https://github.com/chunhui2001/muxdrome/releases/tag/v0.1.5)（2026-12-27）。Phase 3 GUI 开发进行中（默认 iced，构建可选 gpui-kit），见 [09-phase3-plan.md](09-phase3-plan.md)。迭代 11（汉堡页签、登录容错、Logs）已完成。证书列表/撤销的 2FA 走登录同一页。真机签装、冷启动和网络设备验证已完成；真账号成功连接、2FA 与窗口内断开仍待本机补核。

## 文档索引

按编号阅读：

1. [01-background.md](01-background.md) — 问题背景、为何自研，以及与 Sideloadly 的关系
2. [02-architecture.md](02-architecture.md) — 模块划分与数据流
3. [03-open-source.md](03-open-source.md) — 可复用的开源库与参考实现
4. [04-apple-limits.md](04-apple-limits.md) — 免费/付费账号限制、entitlement 含义、签名账号与设备账号、合规边界
5. [05-roadmap.md](05-roadmap.md) — MVP 与完整功能路线图、实施顺序
6. [06-unsigned-ipa-pipeline.md](06-unsigned-ipa-pipeline.md) — 如何接入未签名 IPA 流水线
7. [07-phase1-plan.md](07-phase1-plan.md) — Phase 1 小步迭代、验收清单和功能测试点
8. [08-phase2-plan.md](08-phase2-plan.md) — Phase 2 小步迭代（覆盖、`--udid`、进度、refresh、脱敏 debug、撤销判定）、验收清单和验收指南
9. [09-phase3-plan.md](09-phase3-plan.md) — Phase 3 小步迭代（Wi‑Fi、迭代 6–8、迭代 11 已落地；迭代 9 Settings 与真账号补核仍待完成；刷新守护暂缓）、验收清单和验收指南
10. [10-gui-tech-choice.md](10-gui-tech-choice.md) — Phase 3 迭代 1 产出：GUI 选型结论（**gpui-kit**；候选含 egui / iced / Tauri / gpui）
11. [11-gpui-build-env.md](11-gpui-build-env.md) — 在 macOS 上构建 GPUI 所需的 Xcode / Metal Toolchain、环境依赖与安装步骤。正式 GUI：`make run-gui`（默认 iced）或 `make run-gui GUI_PROVIDER=gpui`
12. [12-gui-ux.md](12-gui-ux.md) — GUI 窗口、交互与设计稿（v0.17，已确认）。窗口实现按本文，顺序见 `09`。

实现过程中若选型变更，请同步改 `03` / `05` / `09`，并在 `05` 里程碑表补一行。GUI 观感与操作以 `12` 为准。

## 快速原则

1. **优先复用开源**：签名 / 门户 / 设备通信不要从零协议堆砌（见 `03-open-source.md`）。
2. **先 CLI，后 GUI**：clap 打通「签 + 装」，默认壳为 gpui-kit，构建可用 `GUI_PROVIDER=iced` 换壳（见 `09`）。
3. **不逆向 Sideloadly**：闭源兼容性差时，对照 Impactor / isideload / sideport 修协议更稳。
4. **密钥不进仓库**：Apple ID、p12、配对文件只放本机钥匙串或 gitignore 路径。

## 仓库结构（预期）

```text
muxdrome/
├── Cargo.toml          # workspace
├── crates/
│   ├── core/           # 共享库：config / devices / connect / sign / install / errors
│   ├── cli/            # 薄封装：clap → core；终端密码 / 2FA / 满证询问
│   └── gui/            # GUI：`common/` 无 UI 依赖；`provider/gpui/` / `provider/iced/` 各一底层。默认 iced，构建可选 gpui-kit；调用 muxdrome-core
├── third_party/
│   └── isideload/      # vendored：连接 Apple ID 账号 / 门户 / 重签 / 安装（可改源码）
└── docs/               # 背景与设计文档（含 README.md）
```

GUI 与 CLI 共用 `muxdrome-core`。后续可再拆可选 daemon。

## 开发

```bash
make help
make update              # 更新依赖
make build-cli           # 调试构建 CLI
make package-cli         # 发布构建并打包到 dist/
make run-cli ARGS="doctor"      # 调试构建并运行（ARGS 原样传给 muxdrome-cli）
make run-release-cli ARGS="certs"   # 运行 CLI 的 release 可执行文件
make release-tag                # 推送、打 tag，并创建包含 CLI/GUI 归档及双架构 DMG 的 GitHub Release

# ARGS 示范
make run-cli ARGS="--help"
make run-cli ARGS="devices"                   # 列出当前通过 USB / Wi‑Fi 连在本机 usbmuxd 上的设备
make run-cli ARGS="team-devices"              # 列出当前 Apple ID 开发团队下已登记的所有设备（含未连接）
make run-cli ARGS="connect"
make run-cli ARGS="quit"
make run-cli ARGS="certs"
make run-cli ARGS="certs --revoke"            # 先列出证书，按编号选择并二次确认后撤销（默认拒绝）
make run-cli ARGS="sign ./app-unsigned.ipa"   # 产物：$MUXDROME_HOME/work/*.app 与 *-signed.ipa（不传 --udid 时沿用账号已登记设备列表）
make run-cli ARGS="sign ./app-unsigned.ipa --udid 00008120-00066CE114380032"  # 新设备首次签名时登记 UDID 到开发团队
make run-cli ARGS="sign ./app-unsigned.ipa --name 'Demo' --bundle-id com.example.app"
make run-cli ARGS="install ~/.config/muxdrome/work/app-signed.ipa"
make run-cli ARGS="install ~/.config/muxdrome/work/app-signed.ipa --udid 00008120-00066CE114380032"
make run-cli ARGS="refresh --list"                                             # 列出选定设备（USB 或 Wi‑Fi）上的用户 App
make run-cli ARGS="refresh com.example.app.TEAMID --ipa ./app-unsigned.ipa"    # 重签并重装

# GUI：构建时选壳。默认 GUI_PROVIDER=iced（本机 Command Line Tools 即可）
make build-gui
make run-gui
make run-release-gui
make package-gui
# 或 gpui（需完整 Xcode、Metal Toolchain、rustc 1.100+，见 11-gpui-build-env.md）
make build-gui GUI_PROVIDER=gpui
make run-gui GUI_PROVIDER=gpui
make run-release-gui GUI_PROVIDER=gpui
make package-gui GUI_PROVIDER=gpui
make package-gui-dmg-apple   # Apple Silicon GUI DMG（ad-hoc 签名，hdiutil）
make package-gui-dmg-intel   # Intel GUI DMG
```

关闭 GUI 窗口后进程退出。当前窗口是紧凑壳：自定义标题栏，会话缺失时 OFF 主屏，会话存在时 ON 主屏。点 OFF 直接进入登录界面（预填当前配置账号；可编辑 Apple ID / 掩码密码、Anisette URL、2FA）。保存的多账号选择仅在 CLI 中提供。点 ON 先确认再断开当前账号（对齐 `quit` 单账号）。密码只进钥匙串。设备下拉、Sign / Install、左上 doctor 菜单分别在迭代 7–9。一次构建只启用一套壳。壳只负责窗口与控件；状态机、文案和 core 调用在 `crates/gui/src/common/`。

窗口交互以已确认的 [12-gui-ux.md](12-gui-ux.md) v0.17 为准，顺序见 [09-phase3-plan.md](09-phase3-plan.md)。刷新守护暂缓。

### 本机连接设备 vs 团队已登记设备

| 命令 | 数据来源 | 内容 |
|------|----------|------|
| `muxdrome devices` | 本机 `usbmuxd` | 当前通过 USB 或 Wi‑Fi 连着这台 Mac 的设备（不查 Apple 门户） |
| `muxdrome team-devices` | Apple 开发者门户 | 当前 Apple ID 开发团队下登记过的所有设备（无论当前是否连接） |

- 设备登记属于**开发团队级别**，不是按证书登记的；`certs --revoke` 撤销证书不会把设备从团队移除。
- `sign` 下载的团队描述文件会自动包含团队下所有已登记设备，因此不传 `--udid` 时仍会沿用已有设备列表；只有首次登记新设备时才需要传 `--udid`。

### Wi‑Fi 安装

`install` / `refresh` 也能装到 usbmuxd 列为 `network` 的设备。前置条件：设备曾用 USB 连过并「信任此电脑」，且在 Finder 里打开了「通过 Wi‑Fi 显示此设备」；手机解锁、与 Mac 同一局域网，`muxdrome devices` 能看到它。选择规则：带 `--udid` 时优先该设备的 USB 连接，没有就走网络；不带时，恰好一台 USB 设备就用它（忽略网络设备），没有 USB 设备时恰好一台网络设备就用它，否则提示用 `--udid` 选一台。签名包的描述文件必须包含目标 UDID（新设备先 `sign --udid`）。规则与失败文案见 [09-phase3-plan.md](09-phase3-plan.md) 迭代 1。

版本号取自 `Cargo.toml` 的 `workspace.package.version`。打 release 前先提交改动；要发新版本就改这个号再执行 `make release-tag`。该目标会构建并上传 CLI/GUI 归档、Apple Silicon / Intel GUI DMG 及 SHA-256。GUI DMG 默认 ad-hoc 签名（不启用 hardened runtime）；若系统拦截，在「隐私与安全性」中允许打开。发布后需同步更新根 `README.md`、本文、`05-roadmap.md` 和 [roadmap.html](https://chunhui2001.github.io/muxdrome/roadmap.html) 的发布状态。

## 日志与排障

- 默认日志级别为 `info`，不输出密码、Apple 会话 token、cookie、Anisette 机器材料或 p12 私钥。
- 排障时可用 `RUST_LOG=debug` 查看更多阶段与底层错误分类；默认仍对敏感请求头、GrandSlam 请求体和敏感 plist 做 `<redacted>` 脱敏。
- `DEBUG_SENSITIVE` 仅用于本机短时排障，开启后允许底层库输出未脱敏的请求正文与敏感字段。**不要默认打开**，也不要写入脚本、CI 或分享到公开日志中。

## 相关上游

- [isideload](https://github.com/nab138/isideload) — Apple ID 侧载库
- [idevice](https://github.com/jkcoxson/idevice) — 设备协议
- [Impactor](https://github.com/claration/Impactor) — 完整侧载应用参考
- [sideport](https://github.com/van1dalgrr-arch/sideport) — 终端侧载参考

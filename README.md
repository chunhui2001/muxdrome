# muxdrome

用 Rust 实现的 iOS / Apple Silicon 侧载工具（Sideloadly 类替代方案）。

目标：把本地未签名 `.ipa` 用免费或付费 Apple ID 重签后，经 USB / Wi‑Fi 安装到本机信任的设备上。

> 状态：Phase 1 迭代 1–8 已完成；迭代 7 已在 USB 真机上核对签装与冷启动。**完成线未完成**（总场景待单独重跑；仓库无密钥已核对）。细节见 [docs/07-phase1-plan.md](docs/07-phase1-plan.md)。Phase 3 迭代 4：GUI 可连接 / 退出 Apple ID 账号（默认 gpui-kit，构建可选 iced），见 [docs/09-phase3-plan.md](docs/09-phase3-plan.md)。真账号成功连接与 2FA 仍待本机窗口补核。

## 文档索引

| 文档 | 内容 |
|------|------|
| [docs/01-background.md](docs/01-background.md) | 问题背景、为何自研、与 Sideloadly 的关系 |
| [docs/02-architecture.md](docs/02-architecture.md) | 模块划分与数据流 |
| [docs/03-open-source.md](docs/03-open-source.md) | 可复用的开源库与参考实现 |
| [docs/04-apple-limits.md](docs/04-apple-limits.md) | 免费/付费账号限制、entitlement、签名账号与设备账号、合规边界 |
| [docs/05-roadmap.md](docs/05-roadmap.md) | MVP → 完整功能路线图 |
| [docs/06-unsigned-ipa-pipeline.md](docs/06-unsigned-ipa-pipeline.md) | 与未签名 IPA 流水线的衔接 |
| [docs/07-phase1-plan.md](docs/07-phase1-plan.md) | Phase 1 小步迭代与验收 |
| [docs/08-phase2-plan.md](docs/08-phase2-plan.md) | Phase 2 小步迭代与验收（覆盖 / `--udid` / 进度 / refresh / 脱敏日志） |
| [docs/09-phase3-plan.md](docs/09-phase3-plan.md) | Phase 3 小步迭代与验收（Wi‑Fi 已完成；下一步紧凑窗口 GUI；刷新守护暂缓） |
| [docs/10-gui-tech-choice.md](docs/10-gui-tech-choice.md) | GUI 选型结论（gpui-kit；候选含 egui / iced / Tauri / gpui） |
| [docs/11-gpui-build-env.md](docs/11-gpui-build-env.md) | GPUI 在 macOS 上的构建环境依赖与安装指导 |
| [docs/12-gui-ux.md](docs/12-gui-ux.md) | GUI 窗口、交互与设计稿（v0.17 已确认） |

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
│   └── gui/            # GUI：`common/` 无 UI 依赖；`provider/gpui/` / `provider/iced/` 各一底层。默认 gpui-kit，构建可选 iced；调用 muxdrome-core
├── third_party/
│   └── isideload/      # vendored：连接 Apple ID 账号 / 门户 / 重签 / 安装（可改源码）
├── docs/               # 背景与设计文档
└── README.md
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
make release-tag                # 推送当前分支、打 tag、创建 GitHub Release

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

# GUI：构建时选壳。默认 GUI_PROVIDER=gpui（gpui-kit；需完整 Xcode、Metal Toolchain、rustc 1.100+，见 docs/11-gpui-build-env.md）
make build-gui
make run-gui
make run-release-gui
make package-gui
# 或 iced（本机 Command Line Tools 即可）
make build-gui GUI_PROVIDER=iced
make run-gui GUI_PROVIDER=iced
make run-release-gui GUI_PROVIDER=iced
make package-gui GUI_PROVIDER=iced
```

关闭 GUI 窗口后进程退出。当前窗口仍是 doctor 摘要页，可 **Connect Apple ID**（选账号 / 新邮箱、Anisette URL、掩码密码、2FA）和 **Disconnect this account**（对齐 `quit` 单账号）。密码只进钥匙串。签装仍走 CLI。一次构建只启用一套壳。壳只负责窗口与控件；状态机、文案和 core 调用在 `crates/gui/src/common/`。

下一版窗口按已确认的 [docs/12-gui-ux.md](docs/12-gui-ux.md) v0.17 改，顺序见 [docs/09-phase3-plan.md](docs/09-phase3-plan.md)：先做迭代 6 紧凑壳与登录，再做设备下拉、签装和左上菜单。刷新守护暂缓。第一次启动默认 OFF 主屏；空态主屏 240×300；自定义标题栏左上汉堡、右上关闭；OFF / ON 只连接 / 断开账号，点 ON 先确认并清掉当前包；LOGIN 沉底；恰好一台设备时自动选定；多设备未选时仍可 Sign，Install 必须先选定一台；Sign 带上当前设备 UDID；不能直接装到当前设备时显示 Sign，否则显示 Install；签名显示阶段文案和进行中动画，安装进度用百分比；进行中禁用开关、下拉和换包；Cancel 中止任务并回到当前包预览；钥匙串密码被拒时先提示再登录。Anisette 页可点备选地址一键填入。当前仍不改窗口代码。

### 本机连接设备 vs 团队已登记设备

| 命令 | 数据来源 | 内容 |
|------|----------|------|
| `muxdrome devices` | 本机 `usbmuxd` | 当前通过 USB 或 Wi‑Fi 连着这台 Mac 的设备（不查 Apple 门户） |
| `muxdrome team-devices` | Apple 开发者门户 | 当前 Apple ID 开发团队下登记过的所有设备（无论当前是否连接） |

- 设备登记属于**开发团队级别**，不是按证书登记的；`certs --revoke` 撤销证书不会把设备从团队移除。
- `sign` 下载的团队描述文件会自动包含团队下所有已登记设备，因此不传 `--udid` 时仍会沿用已有设备列表；只有首次登记新设备时才需要传 `--udid`。

### Wi‑Fi 安装

`install` / `refresh` 也能装到 usbmuxd 列为 `network` 的设备。前置条件：设备曾用 USB 连过并「信任此电脑」，且在 Finder 里打开了「通过 Wi‑Fi 显示此设备」；手机解锁、与 Mac 同一局域网，`muxdrome devices` 能看到它。选择规则：带 `--udid` 时优先该设备的 USB 连接，没有就走网络；不带时，恰好一台 USB 设备就用它（忽略网络设备），没有 USB 设备时恰好一台网络设备就用它，否则提示用 `--udid` 选一台。签名包的描述文件必须包含目标 UDID（新设备先 `sign --udid`）。规则与失败文案见 [docs/09-phase3-plan.md](docs/09-phase3-plan.md) 迭代 1。

版本号取自 `Cargo.toml` 的 `workspace.package.version`。打 release 前先提交改动；要发新版本就改这个号再执行 `make release-tag`。

## 日志与排障

- 默认日志级别为 `info`，不输出密码、Apple 会话 token、cookie、Anisette 机器材料或 p12 私钥。
- 排障时可用 `RUST_LOG=debug` 查看更多阶段与底层错误分类；默认仍对敏感请求头、GrandSlam 请求体和敏感 plist 做 `<redacted>` 脱敏。
- `DEBUG_SENSITIVE` 仅用于本机短时排障，开启后允许底层库输出未脱敏的请求正文与敏感字段。**不要默认打开**，也不要写入脚本、CI 或分享到公开日志中。

## 相关上游

- [isideload](https://github.com/nab138/isideload) — Apple ID 侧载库  
- [idevice](https://github.com/jkcoxson/idevice) — 设备协议  
- [Impactor](https://github.com/claration/Impactor) — 完整侧载应用参考  
- [sideport](https://github.com/van1dalgrr-arch/sideport) — 终端侧载参考  

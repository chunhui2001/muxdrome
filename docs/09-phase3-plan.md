# Phase 3 开发计划 — 体验（Wi‑Fi → GUI）

总验收（来自 [05-roadmap.md](05-roadmap.md)）：先支持 **Wi‑Fi 安装**（在已配对前提下）；再在 macOS 上用紧凑窗口 **GUI** 完成与 CLI 等价的「连接 Apple ID 账号 → 选包 → 签/装」，同一套核心库驱动。可选 **定时刷新守护**（launchd）暂缓，不挡 GUI。

路径约定：

- **先选型、再拆库、再挂壳**：GUI 栈已在迭代 3 拍板，见 [`10-gui-tech-choice.md`](10-gui-tech-choice.md)——**默认壳为 gpui-kit**；构建可用 `GUI_PROVIDER=gpui` 或 `GUI_PROVIDER=iced` 选壳。正式 GUI 不得复制一套门户 / 签名逻辑；CLI 与 GUI 共用 `muxdrome-core`（名称可微调，职责不变）。
- **以 `10-gui-tech-choice.md` 为准**：迭代 5 起脚手架 / Makefile（`build-gui` / `run-gui`）按该文档约束实现；换壳不影响 core API。
- Phase 1 密钥与错误约定继续有效：密码 / Anisette / 证书私钥只进钥匙串；用户可见错误用固定文案（见 `errors`）；默认 `info` 不打 token、密码、cookie、p12。

每完成一个迭代就停下来，按该迭代的验收清单和验收指南核对，再进入下一步。

## 前置条件

| 条件 | 说明 |
|------|------|
| Phase 1 / Phase 2 | 已完成。`--udid`、安装进度、`refresh` 均已在 `muxdrome-core` 落地，本阶段 Wi‑Fi 安装、守护与 GUI 直接复用 |
| 当前进度 | 迭代 3–5（GUI 选型、拆库、脚手架）已完成；迭代 1（Wi‑Fi 安装）已完成（core + CLI，网络设备真实安装已验证）。迭代 6 紧凑壳与账号流程、迭代 7 设备下拉、迭代 8 签装流程已在两套 GUI 壳落地；迭代 9 的 Doctor / Certificates（含列证/撤销 2FA）已落地，Settings 待实现。迭代 10 设计稿 v0.19 已确认。迭代 11（汉堡页签、登录容错与 Logs 窗口）已完成（v0.1.1–v0.1.5）。真机签装、冷启动和网络设备验证已完成；真账号连接 / 2FA / 断开、长列表布局仍待本机补核。迭代 2（刷新守护）暂缓。 |

## 剩余顺序

已完成的迭代编号保持不变。后面按确认稿推进 GUI，不再先在旧 doctor 首页上叠功能：

1. 迭代 2 刷新守护：暂缓。
2. 迭代 6：紧凑壳与账号流程已落地；真账号连接 / 2FA / 断开补核见该迭代验收记录。
3. 迭代 7：设备下拉已落地；长列表、窗口扩宽与收起恢复宽度待验收。
4. 迭代 8：选包、Sign、Install、进度已落地；真机签装、网络设备与冷启动已完成验证。
5. 迭代 9：Doctor / Certificates（含列证/撤销 2FA）已落地；Settings 实现及相关验收待完成。
6. 迭代 10：设计稿 v0.19 已确认。实现验收并入迭代 6–9。
7. 迭代 11：汉堡页签、登录容错与 Logs 窗口已完成（v0.1.1–v0.1.5）。

## 本阶段不做

这些仍属 Phase 2 / 4、明确延后，或本轮暂缓：

- 完整复制 Sideloadly 全部长尾 UI
- Windows 优先；本阶段只保证 macOS（选型文档可记「日后 Windows」影响，但不作为 Phase 3 验收）
- dylib 注入、去 extension、Apple Silicon 装 iOS App
- GUI 内嵌公共 Anisette；地址仍须配置显式给出
- 自动撤销证书（满额仍询问；拒绝则失败）
- 刷新守护（迭代 2）本轮暂缓

## 建议测试环境

- macOS，本机 `usbmuxd` 可用。
- 一台已「信任此电脑」的 iPhone / iPad（USB；Wi‑Fi 迭代另需无线显示 / 配对仍有效）。
- 备用 Apple ID + 自有流水线 unsigned IPA（与 Phase 1 相同）。
- GUI 验收在本机窗口操作；守护验收用 `launchctl` 与日志文件，不依赖 GUI 常驻。
- 选型迭代：五份最小可运行 spike（可丢弃），不必接钥匙串或真机。`GUI_PROVIDER=gpui` 构建需要完整 Xcode、Metal Toolchain 与 rustc 1.100+（见 [`11-gpui-build-env.md`](11-gpui-build-env.md)）；`GUI_PROVIDER=iced` 用本机 Command Line Tools 即可。

## 目标仓库形态（本阶段结束时）

```text
muxdrome/
├── crates/
│   ├── core/          # 共享库：config / devices / auth / sign / install / errors …
│   ├── cli/           # 薄封装：clap → core
│   ├── gui/           # common/ 无 UI 依赖；provider/ 下默认 iced，构建可选 gpui-kit → core（见 10-gui-tech-choice.md）
│   └── daemon/        # 可选：定时 refresh 入口（本轮暂缓）
├── docs/
│   ├── 10-gui-tech-choice.md   # 迭代 3 产出：选型结论
│   └── 12-gui-ux.md            # 迭代 10 产出：GUI 交互与设计稿
└── …
```

CLI 对外命令与退出码保持兼容；GUI 是平行入口，不是替换 CLI。

---

## 迭代 1 — Wi‑Fi 安装

在 **已配对且 usbmuxd 仍能看见该设备（connection = network）** 的前提下，允许安装与刷新目标为网络设备（core + CLI 先落地，后续 GUI 迭代 8 直接复用同一开关）。

须写清限制（文档 + UI 提示）：

- 首次仍通常要 USB 信任 / 配对；无线显示关闭后设备可能消失。
- 多设备时的选择规则（沿用 Phase 2 `--udid`，或「恰好一台可用安装目标」）。

状态：已完成（2026-12-19，本机核对）。core + CLI 已落地；网络路径已在真机上通过 `refresh --list` 与网络设备真实 `install` 验证。

### 前置条件

1. 设备至少用 USB 连过一次，并在手机上点了「信任此电脑」（配对记录在 usbmuxd 里）。
2. Finder 选中该设备 → 勾选「在 Wi‑Fi 网络上显示此设备」（即 Wi‑Fi 同步 / 无线显示）。
3. 设备解锁、与 Mac 在同一局域网；`muxdrome devices` 能看到 `connection = network` 的那一行。
4. 签名包的描述文件含目标 UDID（新设备先 `muxdrome sign <ipa> --udid <UDID>`）。

usbmuxd 通过 `device_id` 透明转发网络连接，所以安装 / 刷新与 USB 共用同一条 `install_app` / InstallationProxy 路径，不另开协议。

### 目标选择规则（写死）

core 的 `select_install_target`，`install` 与 `refresh` 共用：

| 情况 | 结果 |
|------|------|
| `--udid X`，X 有 USB 连接 | 走 USB |
| `--udid X`，X 只有网络连接 | 走网络 |
| `--udid X`，X 不在列表 | `device X was not found; run muxdrome devices and check the UDID` |
| 无 `--udid`，恰好 1 台 USB | 走该 USB（忽略网络设备，与 Phase 1 兼容） |
| 无 `--udid`，≥2 台 USB | `MANY_USB`：提示 `--udid` 或拔掉多余设备 |
| 无 `--udid`，0 台 USB，恰好 1 个网络 UDID（同一 UDID 多行算 1 台） | 走网络 |
| 无 `--udid`，0 台 USB，≥2 个网络 UDID | `MANY_NETWORK`：提示 `--udid` 或改连 USB |
| 无 `--udid`，列表为空 | `NO_DEVICE`：提示连 USB 或给已配对设备打开 Wi‑Fi 显示（不再出现「no USB」） |

### 失败文案

| 场景 | 用户可见文案（固定） |
|------|------------|
| 列表为空 / 无线显示关闭后设备消失 | `no install target; connect an iPhone or iPad over USB, or turn on Wi-Fi sync for a device already paired with this Mac so it shows in muxdrome devices` |
| 网络设备仍在列表但 20 秒内无响应（`NETWORK_RESPONSE_TIMEOUT`，只作用于首次 lockdown 往返） | `device <UDID> did not respond over Wi-Fi; unlock it, keep it on the same network with Wi-Fi sync on, or connect it over USB` |
| 配对失效 / 未信任 | 沿用 `NOT_PAIRED_OR_TRUSTED`（错误分类与 USB 相同） |
| usbmuxd 不可达 | 沿用 `UNREACHABLE` |
| 描述文件缺该 UDID | 沿用本地检查：`run muxdrome sign <ipa> --udid <UDID> first` |

### 验收清单

- [x] 文档说明 Wi‑Fi 安装前置条件与失败文案。*见上文与 README「Wi‑Fi 安装」。*
- [x] CLI：在仅网络可见的一台已配对设备上，`install` / `refresh` 能装上（或明确的跳过/失败文案，若系统拒绝）。*`refresh --list --udid <仅 network 的 iPad>` 已通过网络列出 App；网络设备真实 `install` 已验证通过（2026-12-19，本机）。*
- [x] USB 拔掉但网络仍列出时，不再误报「no USB」而不尝试网络路径（以本迭代设计为准，并在验收记录里写死规则）。*规则见上表；单测 `no_udid_falls_back_to_single_network_device`、`requested_network_udid_is_installable`、`no_targets_is_not_reported_as_no_usb`。*
- [x] GUI（迭代 8 补勾）：可选网络设备作为安装目标，行为与 CLI 一致。*GUI 网络设备安装已在真机验证完成（2026-12-20）。*

### 验收记录（2026-12-19，本机）

- `devices`：iPad `00008120-00066CE114380032` 仅 network；iPhone `00008150-000969E03C47401C` USB + network 各一行。
- 通过。`refresh --list --udid 00008120-00066CE114380032`：经网络列出 iPad 上的用户 App（Phase 2 时这里会拒绝，提示 `installs over USB only`）。
- 通过。iPad 随后掉出 Wi‑Fi 列表：`install … --udid 00008120-00066CE114380032` 立刻返回 `device … was not found; run muxdrome devices…`，不悬挂。
- 通过。`USBMUXD_SOCKET_ADDRESS` 指向不存在的 socket：`usbmuxd is not reachable…`。
- `cargo test -p muxdrome-core -p muxdrome-cli` 通过（98 个测试）；`make build-gui` 通过。
- 通过。网络设备真实 `install` 已在本机验证（2026-12-19）。

### 验收指南

1. USB 安装并信任一次 → 打开无线显示 → 拔掉线 → `devices` 见 network。
2. `muxdrome install <signed.ipa>`（及后续 GUI）对应该设备，确认主屏更新 / 重装成功。
3. 关闭无线显示后再装：应得到清晰「无可用设备」类文案，而不是悬挂。
4. 对照错误表：配对失效时仍指向信任 / 配对，而不是原始协议错误。

---

## 迭代 2 — 后台 / 定时刷新守护（可选 launchd）

提供可安装的用户级 launchd agent（或等价）：按间隔调用 core 的 `refresh`（重签已装 / 已知 bundle）。CLI（及后续 GUI）能 **安装 / 卸载** agent，并显示最近一次运行结果（成功 / 固定错误文案）。

Phase 2 的 `muxdrome refresh` 与 core API 已就绪，可直接对接真实重签重装。

状态：暂缓（2026-12-19）。不挡迭代 6–9 的 GUI 主线。恢复时仍按下列清单验收。

### 验收清单

- [ ] 不自动提升权限；用户显式安装 agent。
- [ ] `status` 能区分：未安装 / 已安装未跑 / 最近成功 / 最近失败（失败为固定文案）。
- [ ] agent 日志与 GUI/CLI 默认级别均无密钥。
- [ ] 卸载后 `launchctl` 不再加载该 job。
- [ ] 到期或手动触发一次：App 被重签重装或给出明确跳过原因。

### 验收指南

1. `daemon install` → `launchctl print`（或 `list`）能看到 job。
2. 等待一轮或手动 start → 日志有心跳或 refresh 结果。
3. `daemon uninstall` → job 消失；再 status 为未安装。
4. 负向：未连接 Apple ID 账号时失败文案指向连接 Apple ID 账号（`connect`），不刷 token。

---

## 迭代 3 — GUI 技术方案选型（egui / iced / Tauri / gpui / gpui-kit）

在写正式 `crates/gui` 之前，对候选做**同一套对比维度**的调研，并落到书面结论。本迭代 **不** 把业务上的连接 Apple ID 账号/签名接进任一框架；允许（鼓励）仓库外或 `spikes/` 下的可删除原型。

状态：已完成（2026-12-18，本机核对）。

### 候选

| 候选 | 一句话 |
|------|--------|
| [egui](https://github.com/emilk/egui)（+ eframe） | 即时模式纯 Rust UI；与现有 Cargo workspace 同构 |
| [iced](https://github.com/iced-rs/iced) | Elm 架构纯 Rust UI；`Task` + tokio 集成顺手 |
| [Tauri](https://tauri.app/) 2.x | 系统 WebView + Rust 后端；UI 可用 HTML/CSS/JS 或前端框架 |
| [gpui](https://github.com/zed-industries/zed/tree/main/crates/gpui)（Zed） | GPU 加速的 Rust UI；原生感强，生态与文档相对年轻 |
| [gpui-kit](https://gpui-kit.com/)（Longbridge） | gpui 之上的组件 / 应用框架；默认后端即官方 gpui 0.3 |

### 必须对比的维度

用同一张表给候选打分或写「通过 / 有条件 / 否」：

1. **与 `muxdrome-core` 集成**：从 UI 线程调 async Rust（连接 Apple ID 账号 / 装包）是否顺手；是否易注入 2FA / 满证询问回调。
2. **macOS 打包与分发**：本地 `make run-gui`、签名/公证难度（本阶段可只要求本地可跑）。
3. **密钥边界**：密码输入控件是否容易误记入日志 / WebView 持久化；是否便于「只走钥匙串」。
4. **文件选择与长任务**：选 `.ipa`、后台签名时 UI 不卡死的惯用写法。
5. **系统能力**：若 Phase 3 后期要托盘 / 通知，成本如何（可不做，但记一笔）。
6. **学习与维护成本**：文档、示例、破坏性变更频率；一人维护是否吃力。
7. **许可与依赖体积**：license、冷启动体感、依赖树大小（量级即可）。
8. **风险**：gpui 是否适合「非 Zed 应用」独立使用；Tauri 是否引入不必要的前端栈；egui 观感是否可接受。

### 产出物

- 新文档 [`docs/10-gui-tech-choice.md`](10-gui-tech-choice.md)（本迭代创建），至少包含：
  - 对比表（上列维度）；
  - 每个候选 1 个最小 spike 的结论（能开窗 + 一按钮触发 `async` 延时任务即可）；
  - **唯一推荐**与否决理由；
  - 「若推荐方案半年后翻车」的次选。
- 可选：`spikes/gui-egui`、`spikes/gui-iced`、`spikes/gui-tauri`、`spikes/gui-gpui`、`spikes/gui-gpui-kit`（gitignore 或日后删除）；**不要**在正式 `crates/gui` 里多套壳并存。

### 验收清单

- [x] `docs/10-gui-tech-choice.md` 存在且各候选均有对比，不是只写赢家。
- [x] 每个候选至少有一次本机可运行的最小验证（开窗；记录命令与耗时量级）。*注：五套 spike 均已出窗并 `SPIKE_OK`。gpui 在 2026-12-17 因缺 Metal 失败，2026-12-18 复评通过；同日补评 gpui-kit 通过。2026-12-18 因硬约束改为「原生感 + 成品控件」，正式壳改选 gpui-kit，见 `10-gui-tech-choice.md`。*
- [x] 文档给出**唯一** Phase 3 GUI 选型，并写明对迭代 5（脚手架）的约束（crate 布局、`Makefile` 目标名）。
- [x] 明确：正式业务只进 core + 单一 GUI 壳；spike 不承接连接 Apple ID 账号。
- [x] 选型结论同步改本文件「路径约定」与 [05-roadmap.md](05-roadmap.md) Phase 3 GUI 那一行的括号说明（若需要）。

### 验收指南

1. 打开 `10-gui-tech-choice.md`，核对八个维度是否都有 egui / iced / Tauri / gpui / gpui-kit 的条目。
2. 按文档里的命令分别跑各 spike（或附截图 / 终端记录）：能出窗的记通过。gpui 与 gpui-kit 需完整 Xcode、Metal Toolchain 与 rustc 1.100+（见 `11-gpui-build-env.md`）。
3. 确认推荐理由能回答：「为什么另外几个现在不做？」
4. 确认下一步（迭代 5）不会再出现「先写一套再改主意」的模糊表述——以 `10-gui-tech-choice.md` 为准。

---

## 迭代 4 — 抽出 `muxdrome-core`

把 `crates/cli` 里可复用的逻辑（至少：`config`、`credentials`/`vault`、`devices`、`errors`、`connect`/`quit`、`sign`、`certs`、`install` 编排）迁到 library crate。`cli` 只保留参数解析、终端 I/O（密码 / 2FA / 满证询问）和日志初始化，业务调用 core。

本迭代 **不改** 用户可见 CLI 行为，不新增正式 GUI。可与迭代 3 部分并行，但正式 `crates/gui` 须等迭代 3 结论 + 本迭代 core API 稳定后再开。

状态：已完成（2026-12-18，本机核对）。

### 验收清单

- [x] `make build-cli` / `cargo test -p muxdrome-cli`（及 core 单测）通过。
- [x] 现有 CLI 子命令（`doctor` / `devices` / `connect` / `quit` / `certs` / `sign` / `install`）行为与迁库前一致（抽查：无 USB 时 `install` 仍签名后黄字跳过）。
- [x] GUI / 其它 crate 尚未出现第二套连接 Apple ID 账号或签名实现。
- [x] 仓库仍无真实密钥材料。

### 验收指南

1. `git diff` 确认业务逻辑主要在 `crates/core`，`cli` 变薄。
2. `make run-release-cli ARGS="doctor"` 与迁库前字段一致（配置路径、会话、usbmuxd、设备数）。
3. 跑一遍 `cargo test`；重点看 `errors` / `config` 单测仍绿。
4. 可选：对同一 unsigned IPA 再 `sign` 一次，产物仍进 `$MUXDROME_HOME/work/`。

---

## 迭代 5 — GUI 脚手架与状态页

按 [`10-gui-tech-choice.md`](10-gui-tech-choice.md) 的结论新增 `crates/gui`（默认 **gpui-kit**）。窗口能打开；首页只做 **只读状态**（等价 `doctor` 摘要 + 库版本），不连接 Apple ID 账号、不选包。`GUI_PROVIDER=gpui` 构建需要完整 Xcode、Metal Toolchain 与 rustc 1.100+；`GUI_PROVIDER=iced` 用本机 Command Line Tools 即可。

`Makefile` 增加例如 `make run-gui` / `make build-gui`（名称以选型文档为准）。构建可用 `GUI_PROVIDER=gpui`（默认）或 `GUI_PROVIDER=iced` 选壳。

状态：已完成（2026-12-18，本机核对）。同日补上构建时选壳：`GUI_PROVIDER=gpui`（默认，gpui-kit）或 `GUI_PROVIDER=iced`。

### 验收清单

- [x] `make build-gui`（或等价）通过；能启动窗口。
- [x] 实现栈与 `10-gui-tech-choice.md` 推荐一致（不是 spike 残留的另一套）。
- [x] 首页展示：配置路径是否存在、当前 `apple_id`（可脱敏显示邮箱）、钥匙串会话有/无、`usbmuxd` 可达性、USB / 总设备数、isideload / idevice 版本。
- [x] 关闭窗口进程干净退出；不写密码文件。
- [x] 文档写明如何启动 GUI。

### 验收指南

1. 通过。`make run-gui` 出窗；状态与同机 `muxdrome doctor` 一致（配置 present、会话 present、usbmuxd reachable、`devices total 0 usb 0`、isideload 0.6.4 / idevice 0.1.68）。邮箱在 GUI 脱敏。
2. 通过。空 `MUXDROME_HOME`：提示缺配置并引导终端连接 Apple ID 账号（`connect`），会话 none；真实配置：会话 present 与设备摘要。
3. 通过。UI 与默认 `info` 日志无密码、token、p12；GUI 不写配置目录。
4. 通过。`make run-gui GUI_PROVIDER=iced` 出同一套字段；`GUI_PROVIDER=gpui` 仍走 gpui-kit。同时打开 `gpui` 与 `iced` 会在编译期失败。

---

## 迭代 6 — 紧凑壳与连接 Apple ID 账号（GUI）

按 [`12-gui-ux.md`](12-gui-ux.md) 改窗口壳，并在 GUI 内完成连接 Apple ID 账号路径：点击登录直接显示登录界面，预填当前配置账号并允许编辑 Apple ID、密码框（不明文落盘）、2FA 输入、Anisette URL（缺则应用内填写并写回 `config.toml` 非秘密字段）。保存的多账号选择仅由 CLI 提供。成功后钥匙串行为与 `connect` 相同。提供退出当前账号（对齐 `quit` 单账号）。

本迭代落地：自定义标题栏、第一次启动 OFF 主屏、OFF / ON 开关、断开确认并清掉当前包、登录向导、Anisette、2FA、底栏账号入口。设备行可先显示占位；完整下拉留到迭代 7。选包、Sign、Install 留到迭代 8。左上菜单里的 doctor / 证书 / 设置留到迭代 9。已落地的 `Interact` 路径保持。

状态：紧凑壳与登录向导已按确认稿落地（2026-12-19）。空会话 OFF、已连接 ON、自定义标题栏已在本机窗口核对。设备行已接入迭代 7 的实时下拉；真账号窗口内成功连接 / 2FA / 点 ON 断开仍待补核。

### 验收清单

- [x] 第一次启动、以及会话缺失时，默认显示 OFF 主屏，不先打开登录页。会话存在时显示 ON 主屏。*2026-12-19：空 `MUXDROME_HOME` 为 OFF；本机钥匙串会话 present 时为 ON。*
- [x] 自定义标题栏：左上汉堡、中间 `muxdrome`、右上关闭。不显示系统标题栏和红绿灯。*gpui-kit 与 iced 窗口截图均无红绿灯。汉堡菜单内容留到迭代 9。*
- [x] 点 OFF 直接进入登录界面，不显示多账号选择页。LOGIN、Back 按确认稿沉底。
- [ ] GUI 连接成功后，主屏变为 ON；`doctor` 显示 keychain session present。*真账号成功连接未在本轮窗口内完成。*
- [ ] 点 ON 先确认再断开，并清掉当前包，回到 OFF 空态。*确认页已实现；窗口内 Disconnect 待点一次。*
- [x] 错密、Anisette 不可用、2FA 失败：用户看到与 CLI 同类的固定文案，无底层堆栈刷屏。*同一套 GUI `Interact`：dummy 错密含 password/rejected；不可达 Anisette 含 anisette/unreachable；窗口只显示首行。*
- [x] 2FA 默认页不展开换方式。Resend 后仍收不到码时出现 `Need another way`，点开后才展开。*实现按此状态机；真账号 Resend 待窗口补核。*
- [x] 密码不进 `config.toml`、不进 `info` 级日志、不进仓库。
- [ ] GUI 退出账号后，再装/再签会要求重新连接 Apple ID 账号。*CLI `quit` 路径此前已核；窗口内断开待点一次。*

### 验收记录（2026-12-19，本机）

- 空 `MUXDROME_HOME` 启动 gpui-kit：240×300 OFF 主屏，圆点靠左，底栏 `Not connected`，无系统标题栏 / 红绿灯。
- 本机真实配置、`doctor` 为 keychain session present：同一壳显示 ON 主屏，圆点靠右，底栏脱敏邮箱。
- `GUI_PROVIDER=iced` 空会话同样出 240×300 OFF 主屏，无系统装饰。
- 登录页（早先误触 OFF 后截到）：`Connect Apple ID`、Apple ID / Password、LOGIN 与 Back 沉底。
- `cargo test -p muxdrome-gui --no-default-features --features gpui` 与 `iced` 均通过。
- 默认 `info` 日志只有脱敏状态行，无密码。隔离 home 未写出 `password`。
- 未在本轮窗口内完成：真账号 LOGIN 成功、2FA、错密重试、点 ON 确认断开。

### 验收指南

1. 空会话启动：OFF 主屏，圆点靠左。点 OFF → 登录。*2026-12-19：空 home 为 OFF；点 OFF 直接进入登录界面。*
2. 故意错密一次：固定拒绝文案；配置文件无密码字段。*同一套 GUI `Interact` 对 dummy 账号错密：拒绝文案含 password/rejected，临时 `config.toml` 无密码字段。窗口内错密待再点一次。*
3. 需要 2FA 时窗口可输入验证码并完成连接（与 CLI 同账号）。默认页无换方式列表。*2FA 页已按确认稿实现，默认不展开换方式；真账号 2FA 未在本轮完成。*
4. 连接成功后主屏为 ON。点 ON → 确认断开 → OFF。*本机已有会话时启动即为 ON。窗口内 Disconnect 待按确认稿点一次。*

---

## 迭代 7 — 设备下拉（GUI）

在迭代 6 的紧凑主屏上，把当前设备做成一行，点开后是两行下拉。同一 UDID 的 USB 与 network 合成一行。打开下拉时刷新。每项有设备类型图标，两行都不换行。有超长项时窗口加宽，收起后回到 240。下拉最多显示 10 项；10 项及以下不显示纵向滚动条。下拉可以超出窗口高度。UDID、型号、连接类型仍与 `devices` 一致。展开下拉不改变空态主屏高度。

恰好一台设备时自动选定，对齐 CLI。多设备时该行显示 `Select a device`，须由用户选定一台。

状态：设备下拉、同一 UDID 合并、USB 优先、实时刷新与基础选择已在两套 GUI 壳落地（2026-12-20）。超长项窗口扩宽、收起恢复 240 和 10 项滚动边界仍需窗口验收。

### 验收清单

- [x] 下拉每一项的名字、型号、UDID、连接类型读取 `muxdrome devices` 同一 core 数据；同一 UDID 合并并优先 USB。
- [x] 恰好一台设备时自动选定。多设备时不静默挑一台。
- [x] 下拉打开时每 2 秒刷新设备列表，拔线 / 插线后列表跟随变化。
- [x] `usbmuxd` 不可达时设备行显示 `usbmuxd unreachable`，不崩溃。
- [ ] 下拉两行不换行；有超长项时窗口加宽；收起后宽度回到 240；超过 10 项才出现纵向滚动条。

### 验收指南

1. 无设备、一台 USB、（若有）网络设备：GUI 与 CLI 对照。恰好一台时主屏直接显示该设备。
2. 人为造成 usbmuxd 不可达（或模拟错误路径）：设备行显示不可达，不崩溃。
3. 两台设备（若可得）：主屏显示 `Select a device`，须用户选定一台。

---

## 迭代 8 — 签名与安装主流程（GUI）

主界面按 [`12-gui-ux.md`](12-gui-ux.md)：拖入或选择 `.ipa` 后显示大小与预览状态。不能直接装到当前设备时只出 **Sign**，已签名且描述文件含当前设备时出 **Install**。Sign 在已选定设备时传入该 UDID。调用 core，与 CLI 同规则：

- 签名产物进 `$MUXDROME_HOME/work/`。成功后预览改为可安装包；已选定设备且可装时，按钮换成 **Install**。
- 不能直接装到当前设备的包不出现 Install。多设备未选时仍可 Sign，Install 必须先选定一台。
- 安装支持选定 UDID（含迭代 1 已支持的网络设备）或恰好一台可用目标。
- 无可用设备时：签名可完成，安装不出现 Install，预览提示先连接设备。
- 满证：GUI 内询问是否撤销；拒绝则固定「未撤销 / 会使已签 App 失效」文案。
- 用户可见错误继续走 `errors` 固定文案；细节仅 debug。

进度：直接复用 Phase 2 core 进度回调。签名显示 `SignStage` 文案和进行中动画，不写数字百分比；安装显示 `InstallStage` 与百分比。进行中禁用开关、设备下拉和换包。Cancel 中止当前任务，并回到当前包预览。Sign 时钥匙串密码被拒则先提示再登录。

状态：两套 GUI 壳已接入选包、预览、Sign / Install、进度和结果页（2026-12-20）。真机签名 / 安装、冷启动和网络设备验证已完成。

### 验收清单

- [ ] GUI Sign：产物路径可见，可用 `codesign -dv` 抽查。
- [x] 一台已信任 USB + unsigned IPA：先 GUI Sign，再 GUI Install，手机主屏出现图标。*真机验证已完成（2026-12-20）。*
- [x] 冷启动能进启动页（与 Phase 1 完成线同标准）。*真机验证已完成（2026-12-20）。*
- [ ] 无可用设备时：Sign 可完成，work/ 有签名包；不出现 Install，预览提示先连接设备。
- [ ] 多设备未选时仍可 Sign；已签名包不出现 Install。
- [ ] 损坏 IPA / 未配对：固定文案，无密钥泄漏。
- [x] 网络设备可作为安装目标，行为与 CLI 一致。*真机网络设备验证已完成（2026-12-20）。*

### 验收指南

1. 对照 CLI：同一 unsigned IPA、同一账号，GUI Sign 与 `muxdrome sign` 产物均可 `codesign -dv`。
2. 插一台信任机，GUI Sign 后再 Install → 主屏图标 → 冷启动启动页。
3. 拔掉手机再打开已签名包：不出现 Install，预览提示先连接设备，work/ 仍有签名包。
4. 负向：坏 IPA、（可选）取消信任后安装，文案落在「包无效」或「未配对/未信任」。
5. 仅网络可见的已配对设备：GUI Install 与 CLI 一样能装上，或给出与 CLI 同类的失败文案。

---

## 迭代 9 — 左上菜单：doctor、证书与设置（GUI）

标题栏左上汉堡打开窗口内菜单。默认展示 **Doctor** 摘要，字段与迭代 5 的 doctor 集合相同。同一菜单进入 **Certificates**、**Settings**。证书和设置窗口用 360×420。

- **证书页**：等价 `muxdrome certs`（team / name / machine / serial / local 匹配），只读表格。未连接账号时提示先连接。列证书或撤销若 Apple 要验证码，走和登录相同的 2FA 页，填完回到证书列表。
- **设置页**：只编辑非秘密项（当前账号切换、`anisette_url`、打开配置目录）；密码仍只在连接 Apple ID 账号的流程里出现。改 Anisette URL 时列出与 CLI 相同的备选项，点一项填入。Save 写回 `config.toml`。
- 菜单里不出现密码、token、p12。

状态：Doctor 与 Certificates 已在两套 GUI 壳落地（2026-12-20）；列证/撤销 2FA 随 v0.1.5 接入同一套 GUI 2FA 页。Settings 尚未实现，因此本迭代尚未完成。

### 验收清单

- [ ] 点汉堡显示 doctor 摘要，字段与 `muxdrome doctor` 一致。
- [ ] 证书表与 CLI `certs` 一致（含 local 匹配列语义）。
- [ ] 设置里改 `anisette_url` 会写回 `config.toml`；不含密码键。
- [ ] 菜单、证书页、设置页无 DER / 私钥 / 密码。

### 验收指南

1. 点汉堡，doctor 字段与 CLI `doctor` 对照。
2. CLI `certs` 与 GUI 证书页并排核对行数与 serial。
3. 改 Anisette URL → Save → 重启 GUI → 配置文件为新值。
4. 搜索 GUI 日志与配置：无 `password =`、无 p12 正文。

---

## 迭代 10 — GUI 交互与紧凑窗口设计

按用户参考图重做 GUI 体验。本迭代只出设计稿和交互说明，**不改** `crates/gui` 窗口代码。规格写在 [`12-gui-ux.md`](12-gui-ux.md)。

已确认：

- 空态主屏 240×300；预览、进度、结果和登录相关页 240×340；Anisette 240×400；证书和设置 360×420。关闭系统标题栏，自定义标题栏左上汉堡、右上关闭。
- **ON / OFF** 只控制 Apple ID 账号连接 / 断开。点 ON 先确认再断开，并清掉当前包。ON 圆点靠右贴边，OFF 圆点靠左贴边。恰好一台设备时自动选定。
- 第一次启动默认显示 OFF 主屏，不先打开登录页。会话缺失或断开后也显示 OFF 主屏；点 OFF 直接进入登录界面，预填当前配置账号，Apple ID 可编辑。保存的多账号选择仅由 CLI 提供。LOGIN 按钮沉底。Anisette 页和设置页提供备选地址，点一项填入 URL。
- 拖入或选择 `.ipa` 后显示大小和预览状态。不能直接装到当前设备时显示 **Sign**，否则显示 **Install**。多设备未选时仍可 Sign；Install 必须先选定一台。已选定设备时 Sign 带上当前 UDID。
- 签名显示 `SignStage` 文案和进行中动画，不写数字百分比；安装进度用百分比。进行中禁用开关、设备下拉和换包。Cancel 中止当前任务，并回到当前包预览。Sign 时钥匙串密码被拒则先提示再登录。Sign 时缺少 Anisette URL 则先进入 Anisette 页。
- 满证页的 Revoke selected / Refuse 沉底显示在窗口底部。
- 2FA 页不放 Back，点 Cancel 即返回。Submit / Resend / Cancel 沉底显示在窗口底部同一行。Resend 后仍收不到码时出现 `Need another way`，点开后才展开换方式。
- 登录、Anisette 页的 Back 与主按钮同一行沉底，Back 在左。
- 标题栏左上菜单展示 `doctor` 信息。
- 设备列表是下拉；同一 UDID 合成一行；每项有设备类型图标；两行都不换行；有超长项时窗口加宽；收起下拉后宽度回到 240；最多显示 10 项；10 项及以下不显示纵向滚动条；下拉可超出窗口；展开后空态主屏高度不变。
- 下拉每一项两行：第一行小字 `名字：型号 · 连接类型`，第二行完整 UDID。
- 补齐登录中 / 登录失败、Anisette 不可用、2FA 输错与换方式、无设备、多设备未选、非 IPA、usbmuxd 不可达、已签名但不能安装、签名失败、证书未连接、设置保存与切换账号。

状态：设计稿 v0.19 已确认（2026-12-19）。本迭代只完成设计，不改 `crates/gui`。窗口实现按确认稿拆进迭代 6–9。

### 验收清单

- [x] 单独文档记录 UI 设计与用户体验：[`12-gui-ux.md`](12-gui-ux.md)。
- [x] 设计稿覆盖第一次启动、登录、多账号、Anisette、2FA、Need another way、OFF / ON、断开确认、设备下拉（含超长项和超过 10 项）、Sign / Install、进度、成功、失败、满证、doctor、证书、设置，以及登录失败、2FA 换方式、无设备、多设备未选、未选时 Sign / 不能 Install、usbmuxd 不可达、签名时密码被拒和签名失败。图在 [`docs/assets/gui-ux/`](assets/gui-ux/)。
- [x] 设计稿已经确认。

### 验收指南

1. 打开 `12-gui-ux.md` 与 `docs/assets/gui-ux/overview.png`，核对第一次启动默认 OFF 主屏、OFF / ON、断开确认、LOGIN 沉底、恰好一台自动选定、未选设备仍可 Sign、Sign 传 UDID、Needs Sign、签名进行中动画、安装百分比、Need another way、菜单、下拉。
2. 打开 `docs/assets/gui-ux/mockups.html`，确认 OFF 圆点靠左贴边，下拉两行不换行，有设备类型图标，超长项时窗口加宽，超过 10 项出现纵向滚动条，下拉可以超出窗口，同一设备不重复成两行。
3. 确认本迭代没有改 GUI 业务代码。窗口实现分别在迭代 6–9 验收。

---

## 迭代 11 — 汉堡页签、登录容错与 Logs 窗口

把标题栏汉堡做成展开页签，让 Apple ID 登录在 GSA 身份拒绝后继续换 Anisette，并加独立 Logs 窗口方便对照现场失败。随 v0.1.1–v0.1.5 落地，本迭代已完成。

- **汉堡页签**（v0.1.1）：打开菜单时汉堡与下拉面板融成同一块标题栏页签（iced / gpui）。
- **登录容错**（v0.1.2–v0.1.5）：GSA -29004 后按备选 Anisette 轮换；`X-Xcode-Version` 对齐 `client_info`；按 URL 隔离 `ani_state`；GSA 前探测；本轮已出现身份拒绝时，后续「账号信息不对」继续 hop，不立刻当密码错误。GSA HTTP 503 当瞬时失败重试，不当身份拒绝；2FA 开始后不再 hop Anisette。Suggested 含 `ani2.iloader.app`。
- **Logs 窗口**（v0.1.3–v0.1.5）：独立窗口实时日志；四边缩放、换行、仅贴底跟随、行号对齐、多选复制、右键 Copy/Clear、仓库内 JetBrains Maple Mono（剥 ANSI、汉字约两格 ASCII）；拖动缩放时不换行。

状态：已完成（2026-12-27），随 v0.1.5 发布。Settings 仍属迭代 9，不在本迭代。

### 验收清单

- [x] 汉堡打开时与下拉面板融成标题栏页签（iced / gpui）。
- [x] 登录在 GSA 身份拒绝后按备选 Anisette 轮换；探测失败先 hop；按 URL 隔离 Anisette 状态。
- [x] 本轮已出现身份拒绝后，后续密码形态错误继续 hop，不立刻提示改密码。
- [x] Logs 独立窗口：缩放、换行、贴底、行号对齐、多选复制、等宽中文字体（JetBrains Maple Mono）。

### 验收指南

1. 打开汉堡：页签与面板连成一块，不是悬空下拉。
2. Connect 遇到 -29004：日志里换 URL / 换身份，而不是立刻要密码。
3. 同一轮先身份拒绝、后「账号信息不对」：继续下一台 Anisette。
4. 菜单打开 Logs：独立窗口可拖、可贴底、可选中复制，正文为 JetBrains Maple Mono（含中文）。

---

## Phase 3 完成线

全部满足才算 Phase 3 完成：

| # | 条件 | 说明 |
|---|------|------|
| 0 | Wi‑Fi | 在文档所述前置下，网络设备可安装；失败文案可读。core + CLI 和 GUI 网络设备安装已完成验证 |
| 1 | 守护（可选，暂缓） | 本轮不做。若日后宣称支持 refresh 守护：launchd 可装可卸，且至少一次真实 refresh 成功或明确跳过 |
| 2 | 选型落地 | `10-gui-tech-choice.md` 有唯一推荐；正式 GUI 与之一致 |
| 3 | 同一 core | CLI 与 GUI 无第二套门户 / 签名实现 |
| 4 | GUI 签装 | 紧凑窗口按 [`12-gui-ux.md`](12-gui-ux.md) 完成连接账号、选包、签名、安装。GUI 真机 Sign / Install、主屏图标和冷启动已验证；真账号连接 / 2FA / 断开仍待补核 |
| 5 | 密钥边界 | GUI / 仓库 / 默认日志均无密码、token、cookie、p12 |

迭代 1 的 Wi‑Fi 与迭代 3–5 的选型、拆库、脚手架已完成。迭代 6 的紧凑壳与账号流程、迭代 7 的设备下拉、迭代 8 的签装流程已在两套 GUI 壳落地；迭代 9 的 Doctor / Certificates（含列证 2FA）已落地，Settings 仍待实现。迭代 11（汉堡页签、登录容错与 Logs 窗口）已完成。真机签装、冷启动和网络设备验证已完成；真账号连接 / 2FA / 断开、长列表布局及 Settings 验收仍待补核。迭代 10 设计稿 v0.19 已确认。迭代 2 刷新守护暂缓，Phase 3 尚未达到完成线。

---

## 与 Phase 2 的衔接（避免返工）

| Phase 2 项 | 对 Phase 3 的影响 |
|------------|-------------------|
| `--udid` | 迭代 1（Wi‑Fi）与迭代 8（GUI 设备选择）直接复用 |
| 安装进度 | 迭代 8 GUI 进度条有数据源 |
| `refresh` | 迭代 2 守护的实质重签。本轮暂缓，CLI `refresh` 仍可用 |
| 脱敏 debug | GUI 同样受益；守护恢复后一并遵守 |
| 证书撤销命令 | 满额询问可复用；GUI 不必另做管理台 |

建议：Phase 2 与 Phase 3 迭代 3（选型）/ 迭代 4（拆 core）可并行；**不要**在未拆 core、未完成选型前在正式 `gui` 里复制 `sign`/`install`。

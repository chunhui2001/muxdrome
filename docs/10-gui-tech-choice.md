# GUI 技术方案选型（Phase 3 迭代 1）

日期：2026-12-17（修订：同日补入 **iced**；同日补 **观感 / 主题取向**）  
复评：2026-12-18（本机补齐 Xcode Metal Toolchain 与 rustc 1.100 后重跑 gpui spike）  
补评：2026-12-18（加入 **gpui-kit** 对照；spike 见 `spikes/gui-gpui-kit`）  
改选：2026-12-18（硬约束定为 **原生感 + 成品控件**；正式壳改为 **gpui-kit**）  
范围：仅选型与最小 spike；**不**接连接 Apple ID 账号 / 门户 / 签名。正式业务只进 `muxdrome-core` + GUI 壳。默认壳 **gpui-kit**；构建可选 **iced**。一次构建只启用一套壳。

## 结论（唯一推荐）

**推荐：gpui-kit**（gpui 之上的组件 / 应用框架；默认后端即官方 gpui 0.3）。这是默认壳（`GUI_PROVIDER=gpui`）。构建也可用 `GUI_PROVIDER=iced` 换成 iced 壳。

| 角色 | 方案 | 一句话 |
|------|------|--------|
| **Phase 3 正式 GUI** | **gpui-kit** | 系统标题栏 / 系统字体 + Kit 成品控件；密码留在 Rust；spike 已出窗 |
| **次选（Kit 层翻车）** | **gpui** | 同一渲染栈与窗口壳；控件需自绘，观感上限低于 Kit |
| **再次（放弃原生感硬约束）** | **iced** | 纯 Rust；布局更「应用一点」，仍非系统原生壳 |
| **再次（要 Web 观感）** | **Tauri 2.x** | CSS/HTML 与系统 WebView；代价是双栈 |
| **本阶段不用** | **egui + eframe** | 工具面板观感；不满足「原生感 + 成品控件」 |

硬约束（2026-12-18 确认）：

- GUI 要有 **原生感**：系统窗口壳、系统字体，而不是调试面板。
- GUI 要有 **成品控件**：按钮、输入框、对话框、主题走现成组件层，不从裸 gpui 自绘起步。

这里的「原生感」指 **macOS 窗口壳 + 系统字体 + GPU 自绘应用控件**。它不是 AppKit / SwiftUI 系统控件。

原先推荐 egui 的前提是：侧载工具「工具感」可以接受。该前提已撤销。

### 为何选 gpui-kit

- **gpui-kit** 同时满足原生窗口壳与成品控件。本机 spike 已出窗（`SPIKE_OK gpui-kit`）。Kit 提供 `Button` / 主题 / `Input`（含掩码）/ `Dialog`，连接 Apple ID 账号与满证询问可走现成控件。
- 默认后端是官方 **gpui 0.3.0**，再叠 `gpui-base` / `gpui-component`。正式壳直接用 Kit，不从裸 gpui 自绘按钮起步。
- 密码仍只在 Rust 输入控件里，不经过 WebView。

### 已接受的代价

| 项 | 结论 |
|----|------|
| 构建环境 | 完整 Xcode + Metal Toolchain；CLT 不够。本阶段接受。安装见 [11-gpui-build-env.md](11-gpui-build-env.md) |
| rustc | **1.100+**（spike 钉 `1.100.1`）。仓库未把 MSRV 钉在 1.99；2026-12-18 已在 1.100.1 上跑通 `cargo test --workspace` 与 `muxdrome doctor`。迭代 3 起根目录工具链与文档最低版本对齐 1.100.1 |
| Entity / Context | gpui 0.3 底层模型。Kit 1.x 稳住自身 API；GPUI 升级仍会进 minor。已接受 |
| 依赖体积 | lock 约 804 包；debug 约 119 MB。已接受 |
| 发版节奏 | 同时跟 Longbridge 的 Kit 与 Zed 的 gpui。已接受 |

### 其它方案本阶段不做

- **不做 egui**：spike 已通过，CLT 即可编，心智最轻；默认观感是系统工具 / 调试面板，主题定制改变不了栈的上限。不满足当前硬约束。
- **不做 iced**：spike 已通过；观感通常好于 egui，仍不是系统原生壳，也没有 Kit 这一层成品控件。若日后放弃原生感硬约束，再评估。
- **不做 Tauri**：成品网页观感上限高；引入 npm / HTML / WebView 双栈，密码要额外守 WebView 边界。本阶段要的是原生壳，不是 Web 成品感。
- **不做裸 gpui**：系统标题栏与默认字体已接近原生；spike 里按钮仍是自绘。正式壳用 Kit。若 Kit 层翻车而 GPUI 仍可用，再退回裸 gpui。

### 观感与主题取向

| 取向 | 更合适的栈 | 说明 |
|------|------------|------|
| 接受「系统工具」感 | **egui** | 工具面板；当前硬约束下不用 |
| 仍要纯 Rust，布局想更「应用一点」 | **iced** | 观感通常好一点，不等于系统原生 |
| 要明显更像成品网页 App | **Tauri** | CSS 自由度最高；代价是双栈与密钥边界纪律 |
| **原生感 + 成品控件**（当前硬约束） | **gpui-kit** | 系统壳 + Kit 控件与主题；本阶段正式推荐 |
| 只要 GPUI 壳、控件可自绘 | **gpui** | 次选；正式实现仍优先 Kit |

换壳不得迫使 core 为某一 UI 特化。

---

## 对比表（八个维度）

评分：✅ 通过 · ⚠️ 有条件 · ❌ 否（相对本仓库约束）

维度 2 / 6 / 7 / 8 里，构建链、MSRV、Entity、体积、Kit 发版节奏，按 2026-12-18 已接受的代价记录。观感与成品控件按当前硬约束看。

| # | 维度 | egui + eframe | iced | Tauri 2.x | gpui | gpui-kit |
|---|------|---------------|------|-----------|------|----------|
| 1 | 与 `muxdrome-core` 集成（UI 调 async；注入 2FA / 满证回调） | ✅ tokio 另线程 + channel / `request_repaint`；回调即 Rust 闭包 / trait | ✅ `Task::perform` + `tokio` feature；2FA 用 `Message` 驱动对话框最干净 | ✅ `#[tauri::command] async` 天然；回调经 invoke / 事件回前端再弹 HTML | ⚠️ `BackgroundExecutor` / `cx.spawn` 顺手；实体模型学习成本高；与 CLI trait 需多一层适配 | ⚠️ 同 gpui 的 executor / Entity；`Dialog` 可承接 2FA / 满证询问，仍要旁路 tokio |
| 2 | macOS 打包与分发（本阶段：本地可跑） | ✅ `cargo run`；日后 `.app` 可用 cargo-bundle 等 | ✅ 同 egui：纯 `cargo run`；CLT 足够 | ⚠️ `tauri dev` / `tauri build` 成熟；签名公证文档全，但多前端资源 | ⚠️ 本机已 `cargo run` 出窗；构建要完整 Xcode + Metal Toolchain，且需 rustc 1.100+（已接受） | ⚠️ 同 gpui：本机已出窗；环境要求相同（已接受） |
| 3 | 密钥边界（密码控件、日志、持久化） | ✅ 密码只在 Rust `TextEdit::password` | ✅ 密码只在 Rust `text_input`（password）；无 WebView 持久化面 | ⚠️ 密码经 WebView；须禁本地存储 / 勿打进前端日志 | ✅ 纯 Rust 输入；同 egui 级可控 | ✅ 纯 Rust；`Input` + `masked(true)`，掩码时可关复制 |
| 4 | 文件选择与长任务（选 `.ipa`、签名不卡 UI） | ✅ `rfd` 或自绘；`tokio::spawn` + 通道 | ✅ `rfd` + `Task` 是惯用写法；长任务不堵 UI | ✅ `<input type=file>` / 对话框插件；async command 不堵 UI | ✅ 平台文件对话框 + executor；文档相对少 | ✅ 同 gpui executor；长任务不堵 UI；文件对话框仍走平台层 |
| 5 | 系统能力（托盘 / 通知，本阶段可不做） | ⚠️ 需额外 crate（`tray-icon` / `notify-rust`） | ⚠️ 同样靠外部 crate / 社区；无 Tauri 插件级现成度 | ✅ 插件生态（tray、notification）现成 | ⚠️ Zed 有托盘能力，对外应用要自己摸平台层 | ⚠️ 有窗口内 notification / dialog；系统托盘仍要自己接平台层 |
| 6 | 学习与维护成本（一人） | ✅ 即时模式心智简单；示例多；0.38 `App::ui` 迁移可跟 | ⚠️ Elm 架构清晰但仪式多；0.14 刚发、changelog 大，跟版要留心 | ⚠️ 需同时懂 Rust 命令与前端 | ❌ Entity / Context 陡；0.x 与 Zed 同步演进 | ⚠️ 控件与文档好于裸 gpui；底层仍是 Entity / Context（已接受）；Kit 1.x 承诺自身 API，GPUI 升级进 minor |
| 7 | 许可与依赖体积（量级） | ✅ MIT/Apache；lock ~424 pkg；debug ≈ 71 MB | ✅ MIT；lock ~384 pkg；debug ≈ 54 MB | ✅ MIT/Apache + 系统 WebView；lock ~378 pkg + npm CLI；debug ≈ 29 MB | ⚠️ Apache-2.0；lock ~581 pkg；debug ≈ 51 MB | ⚠️ Apache-2.0；lock ~804 pkg；debug ≈ 119 MB（已接受） |
| 8 | 风险 / 观感 | ❌ 观感偏「系统工具 / 工具面板」；不满足当前硬约束 | ❌ 观感好于 egui，仍非原生壳，也无 Kit 成品控件 | ⚠️ 引入前端栈；WebView 与密钥边界要纪律；观感是 Web 成品，不是原生壳 | ⚠️ 原生壳可接受；控件需自绘；0.3 相对旧示例已有破坏性 API 变动 | ⚠️ 继承 gpui 0.x；另绑 Longbridge 的 Kit 发版节奏（已接受）；观感与控件满足当前硬约束 |

---

## Spike 结论（最小：开窗 + 按钮触发 async 延时）

五份 spike 均在仓库 `spikes/`（**不**加入 workspace members；可日后删除）。`SPIKE_AUTO_QUIT=1` 时自动跑 1 s 延时任务并退出，便于记录。

### 1. egui — **通过**

| 项 | 值 |
|----|----|
| 目录 | `spikes/gui-egui` |
| 命令 | `cd spikes/gui-egui && SPIKE_AUTO_QUIT=1 cargo run` |
| 结果 | 窗口打开；`SPIKE_OK egui async_done_ms≈1002` |
| 耗时量级 | 冷编译约 2 min；已编译后再跑 wall ≈ 2.5 s（含 1 s sleep） |
| 要点 | 主线程 eframe；tokio runtime 在旁路线程；`mpsc` + `request_repaint` |

### 2. iced — **通过**

| 项 | 值 |
|----|----|
| 目录 | `spikes/gui-iced` |
| 命令 | `cd spikes/gui-iced && SPIKE_AUTO_QUIT=1 cargo run` |
| 结果 | 窗口打开；`SPIKE_OK iced async_done_ms≈1006` |
| 耗时量级 | 冷编译约 45 s（本机已有部分 wgpu 缓存）；已编译后再跑含 1 s sleep ≈ 数秒 |
| 要点 | iced 0.14 + `features = ["tokio"]`；`Task::perform` 跑 `tokio::time::sleep`；CLT 即可编 |

### 3. Tauri 2 — **通过**

| 项 | 值 |
|----|----|
| 目录 | `spikes/gui-tauri` |
| 命令 | `cd spikes/gui-tauri && npm install && SPIKE_AUTO_QUIT=1 npm run dev` |
| 结果 | 窗口打开；`SPIKE_OK tauri async_done_ms≈1003` |
| 耗时量级 | 首次 `tauri dev` 编译约 1 min；已编译后再跑 wall ≈ 3 s |
| 要点 | `#[tauri::command] async fn` + `tokio::time::sleep`；前端 vanilla HTML/JS |

### 4. gpui — **通过（2026-12-18 复评）**

2026-12-17 首次记录仍保留：当时只有 Command Line Tools，Metal 编不过。

| 项 | 2026-12-17 | 2026-12-18 复评 |
|----|------------|-----------------|
| 目录 | `spikes/gui-gpui` | 同左 |
| 命令 | `cd spikes/gui-gpui && SPIKE_AUTO_QUIT=1 cargo run` | 同左（目录内 `rust-toolchain.toml` 钉 1.100.1） |
| 结果 | **编译失败**：`xcrun: unable to find utility "metal"` | 窗口打开；`SPIKE_OK gpui async_done_ms≈1141` |
| 环境 | `xcode-select -p` → `/Library/Developer/CommandLineTools` | Xcode 27.2；Metal Toolchain 27B47；`rustc 1.100.1` |
| 耗时量级 | 依赖拉取 + 编译至 Metal 失败约数分钟 | `cargo clean` 后复编 wall ≈ 22 s；已编译后再跑 wall ≈ 2.5 s（含约 1 s timer） |
| 要点 | 当时环境不足 | 出窗前还踩到：Metal Toolchain 未装、当时默认 rustc 1.99 编不过 `trim_prefix`、0.3 API 与旧 spike 不合。安装见 [11-gpui-build-env.md](11-gpui-build-env.md) |

复评中 gpui 库本身已能过 Metal；spike 源码按当前 0.3 API 改了三处后才开窗：`prelude::*`（`when`）、`WeakEntity::update(cx, …)`、`AsyncApp::update` 不再返回 `Result`。观感上系统红绿灯与默认字体更接近原生，按钮仍是自绘。

### 5. gpui-kit — **通过（2026-12-18；正式推荐）**

| 项 | 值 |
|----|----|
| 目录 | `spikes/gui-gpui-kit` |
| 命令 | `cd spikes/gui-gpui-kit && SPIKE_AUTO_QUIT=1 cargo run` |
| 结果 | 窗口打开；`SPIKE_OK gpui-kit async_done_ms≈1140` |
| 环境 | 与 gpui 复评相同：Xcode 27.2、Metal Toolchain、目录内 rustc 1.100.1 |
| 耗时量级 | 首次依赖拉取 + 编译约 50 s；已编译后再跑 wall ≈ 3.5 s（含约 1 s timer） |
| 要点 | `gpui-kit = "1.0.0"` 默认组件 + assets；`gpui_kit::open_window` 会包一层 `Root`；按钮用 Kit `Button`，延时仍走 gpui `BackgroundExecutor::timer` |

观感上系统标题栏 + Kit 主按钮 / 默认主题，比裸 gpui 自绘按钮更接近应用面板。这是当前正式壳的对照原型。

终端摘录：

```text
# egui
SPIKE_OK egui async_done_ms=1002

# iced
SPIKE_OK iced async_done_ms=1006

# Tauri
SPIKE_OK tauri async_done_ms=1003

# gpui 2026-12-17
cargo::error=metal shader compilation failed:
xcrun: error: unable to find utility "metal", not a developer tool or in PATH

# gpui 2026-12-18
SPIKE_OK gpui async_done_ms=1141

# gpui-kit 2026-12-18
SPIKE_OK gpui-kit async_done_ms=1140
```

---

## 对迭代 3（GUI 脚手架）的约束

以本文为准，**不再**出现「先写一套再改主意」的模糊表述。

| 约束 | 说明 |
|------|------|
| 实现栈 | 默认 **gpui-kit**（版本随 crates.io 锁定；迭代 3 起钉在 `crates/gui`）。默认组件层 + assets；底层 gpui 0.3。构建可选 **iced 0.14** |
| 构建环境 | `GUI_PROVIDER=gpui`：完整 Xcode + Metal Toolchain；rustc **1.100+**。见 [11-gpui-build-env.md](11-gpui-build-env.md)。`GUI_PROVIDER=iced`：本机 Command Line Tools 即可 |
| 工具链 | 迭代 3 起根目录 `rust-toolchain.toml` 与文档最低版本钉 **1.100.1**，CLI 与 GUI 共用 |
| Crate 布局 | 新增 `crates/gui`（包名建议 `muxdrome-gui`）；**只**依赖已抽出的 `muxdrome-core` + UI；禁止第二套连接 Apple ID 账号/签名。`src/common/` 不依赖 UI 工具包；`src/provider/gpui/` 与 `src/provider/iced/` 各自只依赖 common + 对应工具包 |
| Workspace | `Cargo.toml` members 增加 `crates/gui`；**不**把 `spikes/*` 收进 workspace |
| Makefile | `make build-gui` → `cargo build -p muxdrome-gui --no-default-features --features $(GUI_PROVIDER)`；`make run-gui` 同理。`make run-release-gui` 先 `cargo build --release` 再运行 `target/release/muxdrome-gui`。`make package-gui` 把 release 二进制打成 `dist/muxdrome-gui-$(GUI_PROVIDER)-$(VERSION)-$(HOST).tar.gz`。`GUI_PROVIDER=gpui`（默认，gpui-kit）或 `GUI_PROVIDER=iced` |
| Spike | `spikes/gui-*` 仅作对照；正式功能不从 spike 拷业务代码 |
| 业务边界 | Spike **不**接连接 Apple ID 账号。迭代 3 脚手架只读状态；迭代 4 起 GUI 连接 / 退出只调 core |
| 若换壳 | 构建时 `GUI_PROVIDER=gpui`（默认）或 `GUI_PROVIDER=iced`。Kit 层翻车而 GPUI 仍可用时，退回 **裸 gpui**。若放弃原生感硬约束，用已落地的 **iced** 壳，再评估 **Tauri**。换壳不得迫使 core 为某一 UI 特化 |

目标形态（与 [09-phase3-plan.md](09-phase3-plan.md) 对齐）：

```text
crates/
  core/    # 迭代 2
  cli/     # 薄封装
  gui/     # common/ 无 UI 依赖；provider/gpui/ 或 provider/iced/ 选底层 → core（迭代 3+）
```

---

## 明确边界（验收用）

- 正式业务只进 **core + GUI 壳**。默认壳是 **gpui-kit**（`GUI_PROVIDER=gpui`）；构建可选 **iced**（`GUI_PROVIDER=iced`）。一次构建只启用一套壳。
- 紧凑工具窗按 [12-gui-ux.md](12-gui-ux.md) 使用自定义标题栏：隐藏系统标题栏和红绿灯，左上汉堡，右上关闭。控件与系统字体仍用当前壳。
- Spike **不**承接连接 Apple ID 账号、钥匙串写入、真机安装。
- 换壳（若将来改走裸 gpui / iced / Tauri）不得迫使 core 为某一 UI 框架特化；交互用可注入 trait（CLI stdin / GUI 对话框）。

---

## 参考链接

- [gpui-kit](https://gpui-kit.com/) / [crates.io gpui-kit](https://crates.io/crates/gpui-kit)  
- [gpui](https://gpui.rs/) / [crates.io gpui](https://crates.io/crates/gpui)  
- [egui](https://github.com/emilk/egui) / eframe  
- [iced](https://github.com/iced-rs/iced)  
- [Tauri 2](https://tauri.app/)  
- Spike 说明：[`spikes/README.md`](../spikes/README.md)
- 构建环境：[`11-gpui-build-env.md`](11-gpui-build-env.md)

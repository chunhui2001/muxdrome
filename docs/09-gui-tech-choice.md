# GUI 技术方案选型（Phase 3 迭代 1）

日期：2026-12-17（修订：同日补入 **iced**；同日补 **观感 / 主题取向**）  
范围：仅选型与最小 spike；**不**接 Apple 登录 / 门户 / 签名。正式业务只进 `muxdrome-core` + **单一** GUI 壳。

## 结论（唯一推荐）

**推荐：egui + eframe**（即时模式纯 Rust UI）。

| 角色 | 方案 | 一句话 |
|------|------|--------|
| **Phase 3 正式 GUI** | **egui + eframe** | 与现有 Cargo / tokio 同构；CLT 即可编；密钥全程留在 Rust；心智最轻 |
| **次选（半年后翻车）** | **iced** | 同为纯 Rust；`Task`/`tokio` 集成更「正统」；Elm 架构适合变复杂后重构 |
| **再次（要 Web 观感）** | **Tauri 2.x** | CSS/HTML 布局与系统 WebView；代价是双栈 |
| **否决（本阶段）** | **gpui** | 原生感强，但构建依赖完整 Xcode Metal；API 仍在 0.x 快变 |

否决 / 搁置理由摘要：

- **不做 iced（现在）**：spike 已通过，技术上合格；相对 egui 多一层 Elm（`Message` / `update` → `Task`）仪式，对本阶段「登录 → 选包 → 签装」工具面板偏重。若 egui 交互态变难维护，或**观感被定为硬约束**且纯 Rust 仍优先，再改走 iced，**不必先上 Tauri**。
- **不做 Tauri（现在）**：muxdrome 已是纯 Rust CLI；再引入 npm / HTML / WebView 双栈，对一人维护与「密码只走钥匙串」都是额外面。托盘 / 通知，或**要明显更像成品 App**时，再评估。
- **不做 gpui（现在）**：本机 spike 在仅安装 Command Line Tools 时无法通过 `gpui_platform_apple` 的 Metal 着色器编译（见下方记录）；再叠加 pre-1.0 破坏性变更与更大依赖树，不适合作为第一版工具壳。

### 观感与主题取向（已知取舍）

egui 默认观感更偏 **系统工具 / 调试面板**，不是 macOS 原生控件，也不是产品级 Web UI。选型时已接受这一点：侧载工具「工具感」通常可接受；换主题色、间距、字体只能缓和，**改变不了栈的上限**。

| 取向 | 更合适的栈 | 说明 |
|------|------------|------|
| 接受「系统工具」感，先把签装跑通 | **继续 egui** | 当前正式推荐；可在 `Visuals` / 字体上做轻量定制 |
| 仍要纯 Rust，布局想更「应用一点」 | **iced** | 观感通常好一点，但也不等于系统原生 |
| 要明显更像成品 App | **Tauri** | CSS 自由度最高；代价是双栈与密钥边界纪律 |
| 要偏原生感 | **gpui** | 本阶段否决（Metal / Xcode）；以后若环境具备可再评 |

若第一眼「像产品而不是调试器」变成硬约束，应**提前换壳**，不要拖到 Phase 3 末再推翻 egui 脚手架。换壳顺序仍是：iced → Tauri；不得迫使 core 为某一 UI 特化。

---

## 对比表（八个维度）

评分：✅ 通过 · ⚠️ 有条件 · ❌ 否（相对本仓库约束）

| # | 维度 | egui + eframe | iced | Tauri 2.x | gpui |
|---|------|---------------|------|-----------|------|
| 1 | 与 `muxdrome-core` 集成（UI 调 async；注入 2FA / 满证回调） | ✅ tokio 另线程 + channel / `request_repaint`；回调即 Rust 闭包 / trait | ✅ `Task::perform` + `tokio` feature；2FA 用 `Message` 驱动对话框最干净 | ✅ `#[tauri::command] async` 天然；回调经 invoke / 事件回前端再弹 HTML | ⚠️ `BackgroundExecutor` / `cx.spawn` 顺手；实体模型学习成本高；与 CLI trait 需多一层适配 |
| 2 | macOS 打包与分发（本阶段：本地可跑） | ✅ `cargo run`；日后 `.app` 可用 cargo-bundle 等 | ✅ 同 egui：纯 `cargo run`；CLT 足够 | ⚠️ `tauri dev` / `tauri build` 成熟；签名公证文档全，但多前端资源 | ⚠️ 本地 run 需 Metal 工具链；分发无 Tauri 级脚手架 |
| 3 | 密钥边界（密码控件、日志、持久化） | ✅ 密码只在 Rust `TextEdit::password` | ✅ 密码只在 Rust `text_input`（password）；无 WebView 持久化面 | ⚠️ 密码经 WebView；须禁本地存储 / 勿打进前端日志 | ✅ 纯 Rust 输入；同 egui 级可控 |
| 4 | 文件选择与长任务（选 `.ipa`、签名不卡 UI） | ✅ `rfd` 或自绘；`tokio::spawn` + 通道 | ✅ `rfd` + `Task` 是惯用写法；长任务不堵 UI | ✅ `<input type=file>` / 对话框插件；async command 不堵 UI | ✅ 平台文件对话框 + executor；文档相对少 |
| 5 | 系统能力（托盘 / 通知，本阶段可不做） | ⚠️ 需额外 crate（`tray-icon` / `notify-rust`） | ⚠️ 同样靠外部 crate / 社区；无 Tauri 插件级现成度 | ✅ 插件生态（tray、notification）现成 | ⚠️ Zed 有托盘能力，对外应用要自己摸平台层 |
| 6 | 学习与维护成本（一人） | ✅ 即时模式心智简单；示例多；0.38 `App::ui` 迁移可跟 | ⚠️ Elm 架构清晰但仪式多；0.14 刚发、changelog 大，跟版要留心 | ⚠️ 需同时懂 Rust 命令与前端 | ❌ Entity / Context 陡；0.x 与 Zed 同步演进 |
| 7 | 许可与依赖体积（量级） | ✅ MIT/Apache；lock ~424 pkg；debug ≈ 71 MB | ✅ MIT；lock ~384 pkg；debug ≈ 53 MB | ✅ MIT/Apache + 系统 WebView；lock ~378 pkg + npm CLI；debug ≈ 29 MB | ⚠️ Apache-2.0；lock ~581 pkg；本机未能链出二进制 |
| 8 | 风险 | ⚠️ 观感偏「系统工具 / 工具面板」（见上节）；侧载场景默认可接受，主题定制有上限 | ⚠️ 官方仍称 experimental；大版本 API 变动历史存在；观感好于 egui 但仍非原生 | ⚠️ 引入前端栈；WebView 与密钥边界要纪律；观感上限最高 | ❌ 构建强依赖完整 Xcode Metal；生态/文档仍偏年轻 |

---

## Spike 结论（最小：开窗 + 按钮触发 async 延时）

四个 spike 均在仓库 `spikes/`（**不**加入 workspace members；可日后删除）。`SPIKE_AUTO_QUIT=1` 时自动跑 1 s 延时任务并退出，便于记录。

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

### 4. gpui — **源码就绪；本机未出窗（Metal）**

| 项 | 值 |
|----|----|
| 目录 | `spikes/gui-gpui` |
| 命令 | `cd spikes/gui-gpui && SPIKE_AUTO_QUIT=1 cargo run` |
| 结果 | **编译失败**：`gpui_platform_apple` → `xcrun: unable to find utility "metal"` |
| 环境 | `xcode-select -p` → `/Library/Developer/CommandLineTools`；无 `/Applications/Xcode.app` |
| 耗时量级 | 依赖拉取 + 编译至 Metal 失败约数分钟；复编失败 wall ≈ 1 s |
| 要点 | 源码按官方 0.3 模式写好；**安装完整 Xcode（含 Metal）后应可开窗**；「CLT 不够」记为硬风险 |

终端摘录：

```text
# egui
SPIKE_OK egui async_done_ms=1002

# iced
SPIKE_OK iced async_done_ms=1006

# Tauri
SPIKE_OK tauri async_done_ms=1003

# gpui
cargo::error=metal shader compilation failed:
xcrun: error: unable to find utility "metal", not a developer tool or in PATH
```

---

## 对迭代 3（GUI 脚手架）的约束

以本文为准，**不再**出现「先写 egui 再改主意」的模糊表述。

| 约束 | 说明 |
|------|------|
| 实现栈 | **egui + eframe**（版本随 crates.io 锁定；迭代 3 起钉在 `crates/gui`） |
| Crate 布局 | 新增 `crates/gui`（包名建议 `muxdrome-gui`）；**只**依赖即将抽出的 `muxdrome-core` + UI；禁止第二套登录/签名 |
| Workspace | `Cargo.toml` members 增加 `crates/gui`；**不**把 `spikes/*` 收进 workspace |
| Makefile | `make build-gui` → `cargo build -p muxdrome-gui`；`make run-gui` → `cargo run -p muxdrome-gui`（可加 `ARGS`） |
| Spike | `spikes/gui-*` 仅作对照；正式功能不从 spike 拷业务代码 |
| 业务边界 | Spike / 迭代 3 脚手架均 **不**接 Apple 登录；登录起自迭代 4，且只调 core |
| 若换壳 | 交互难维护或观感变硬约束时：优先 **iced**（同纯 Rust）；要成品 App 观感再 **Tauri**。换壳不得迫使 core 为某一 UI 特化 |

目标形态（与 [08-phase3-plan.md](08-phase3-plan.md) 对齐）：

```text
crates/
  core/    # 迭代 2
  cli/     # 薄封装
  gui/     # egui + eframe → core（迭代 3+）
```

---

## 明确边界（验收用）

- 正式业务只进 **core + 单一 GUI 壳（egui）**。
- Spike **不**承接 Apple 登录、钥匙串写入、真机安装。
- 换壳（若将来改走 iced / Tauri）不得迫使 core 为某一 UI 框架特化；交互用可注入 trait（CLI stdin / GUI 对话框）。

---

## 参考链接

- [egui](https://github.com/emilk/egui) / eframe  
- [iced](https://github.com/iced-rs/iced)  
- [Tauri 2](https://tauri.app/)  
- [gpui](https://gpui.rs/) / [crates.io gpui](https://crates.io/crates/gpui)  
- Spike 说明：[`spikes/README.md`](../spikes/README.md)

# GPUI 构建环境依赖与安装

日期：2026-12-18  
范围：在 macOS 上构建本仓库的 GPUI 代码（当前为 [`spikes/gui-gpui`](../spikes/gui-gpui) 与 [`spikes/gui-gpui-kit`](../spikes/gui-gpui-kit)；正式 `crates/gui` 在 `GUI_PROVIDER=gpui` 时）。`GUI_PROVIDER=iced` 不依赖本文的 Metal Toolchain。纯 CLI 构建不依赖本文环境。

GPUI 在 macOS 上用 Metal 画窗口。本仓库 spike 采用官方 crates.io 的 `gpui` / `gpui_platform` **0.3**，并且只开了 `font-kit`。这条默认路径会在 **`cargo build` 期间**调用 Xcode 的 `metal` 和 `metallib`，把 `shaders.metal` 编成 `shaders.metallib` 打进二进制。因此构建机需要完整 Xcode，以及（Xcode 26 起）单独安装的 Metal Toolchain。Command Line Tools 提供不了这两个编译工具。

运行时还需要 macOS 自带的 Metal 框架。那是系统能力；本文安装的是 **构建用** 的 Metal Toolchain。

## 本仓库实际依赖

| 依赖 | 用途 | 说明 |
|------|------|------|
| Rust / Cargo | 编译 GPUI、spike 与正式 GUI | `gpui 0.3.0` 使用了 `str::trim_prefix`，需要 **rustc 1.100+**。根目录与 spike 目录的 `rust-toolchain.toml` 钉 `1.100.1`。2026-12-18 已在 1.100.1 上跑通 workspace 测试与 `make build-gui` |
| 完整 Xcode | 提供 macOS SDK、`xcrun`、后续 Metal 组件入口 | Command Line Tools 不够 |
| `xcode-select` 指向 Xcode | 让 `xcrun metal` 找到 Xcode 而不是 `/Library/Developer/CommandLineTools` | 见下方切换命令 |
| Xcode 许可 | 首次使用完整 Xcode 时需要接受 | `sudo xcodebuild -license accept` |
| **Metal Toolchain** | 提供可执行的 `metal`、`metallib` | **Xcode 26 起改为可选组件**，默认不随 Xcode 安装 |
| `gpui_platform` 的 `font-kit` | 文字绘制 | spike 已打开；缺了会占位但不出字 |

官方 GPUI 对 macOS 的说明见 [gpui.rs / macOS](https://gpui.rs/docs/platforms/macos/)。Apple 对 Metal Toolchain 的说明见 [Downloading and installing additional Xcode components](https://developer.apple.com/documentation/xcode/downloading-and-installing-additional-xcode-components)。

### 为何默认路径要 Metal Toolchain

`spikes/gui-gpui/Cargo.toml`：

```toml
gpui = "0.3"
gpui_platform = { version = "0.3", features = ["font-kit"] }
```

`gpui_platform` 0.3 的默认 feature 只有 `multithreaded`。未打开 `runtime_shaders` 时，`gpui_platform_apple` 的 `build.rs` 会执行：

```text
xcrun -sdk macosx metal  ...  shaders.metal
xcrun -sdk macosx metallib ... shaders.metallib
```

因此本机构建必须能跑通这两个工具。分发出去的 `.app` 已经带上编好的 shader 库，最终用户只需系统自带的 Metal 框架。

### `runtime_shaders` 路径

若在 `gpui_platform` 上打开 `runtime_shaders`，构建脚本只拼接 shader 源码，程序启动时再用 Metal 运行时 API 编译。那种构建走 macOS SDK 和运行时 Metal，构建阶段不调用 `metal` / `metallib`。

本仓库当前 spike **没有**打开该 feature，所以应按下文把 Metal Toolchain 装齐。依赖声明里打开了 `runtime_shaders` 的 GPUI 应用（例如部分 `gpui-kit` 项目）可以在尚未安装 Metal Toolchain 的机器上先编过。差异来自 feature 开关，同一套 GPUI 渲染栈都可以这样选。

## 安装指导

以下命令在本机 Terminal 执行。Xcode 若装在其他路径，把 `/Applications/Xcode.app` 换成实际位置。

### 1. 安装 Rust

若尚未安装：

```bash
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
```

确认：

```bash
rustc --version
cargo --version
```

GPUI / gpui-kit（含 spike 与日后的正式 GUI）需要 rustc **1.100+**。若当前工具链低于 1.100，先安装：

```bash
rustup toolchain install 1.100.1
```

仓库根目录与这两个 spike 目录都有 `rust-toolchain.toml`，`cargo` 会选用 1.100.1。正式 GUI 默认用 `make build-gui` / `make run-gui`（`GUI_PROVIDER=gpui`）。release 窗口用 `make run-release-gui`。换 iced 壳用 `make run-gui GUI_PROVIDER=iced` 或 `make run-release-gui GUI_PROVIDER=iced`。

### 2. 安装完整 Xcode

从 App Store 或 [Apple Developer Downloads](https://developer.apple.com/download/all/) 安装 **完整 Xcode**。装好后至少打开一次，让它完成首次组件安装。Command Line Tools 仍可用于普通 C / Rust 链接，GPUI 的 Metal 编译还需要这份完整 Xcode。

Command Line Tools 若尚未安装，可再执行：

```bash
xcode-select --install
```

### 3. 把开发者目录切到完整 Xcode

```bash
sudo xcode-select --switch /Applications/Xcode.app/Contents/Developer
sudo xcodebuild -license accept
xcode-select -p
xcodebuild -version
```

`xcode-select -p` 应输出类似：

```text
/Applications/Xcode.app/Contents/Developer
```

若仍是 `/Library/Developer/CommandLineTools`，后面的 Metal 工具一定找不到。

### 4. 安装 Metal Toolchain（Xcode 26 及以后必做）

先看当前 Xcode 是否已经装上该组件：

```bash
xcodebuild -showComponent MetalToolchain
```

`Status: uninstalled` 表示还没装。任选一种方式安装。

**图形界面**

1. 打开 Xcode → **Settings**（或 **Preferences**）→ **Components**
2. 在 **Other Components** 里找到 **Metal Toolchain**
3. 点 **Get**，等下载安装完成

首次启动新 Xcode 时，组件选择页的 **Additional Components** 里也可以勾选 Metal Toolchain。

**命令行**（Apple 文档写法）：

```bash
xcodebuild -downloadComponent metalToolchain
```

本机 `xcodebuild -help` 列出的组件名是 `metaltoolchain`。当前环境里也可以用 `MetalToolchain`；以你这台机器 `xcodebuild -help` 的列表为准。下载体积大约 **800+ MB**，需要能访问 Apple 的组件源。

装到多台机器时，可以先导出再导入：

```bash
xcodebuild -downloadComponent metalToolchain -exportPath ~/Downloads
xcodebuild -importComponent metalToolchain -importPath ~/Downloads/metalToolchain.dmg
```

导出文件名以实际下载结果为准。

### 5. 验证 Metal 工具

两条命令都要成功：

```bash
xcrun --sdk macosx metal --version
xcrun --sdk macosx --find metallib
```

成功时，第一条会打印 Metal 编译器版本，第二条会给出 `metallib` 的绝对路径。然后再编正式壳对照 spike：

```bash
cd spikes/gui-gpui-kit
SPIKE_AUTO_QUIT=1 cargo run
```

窗口打开并打印 `SPIKE_OK gpui-kit ...` 即环境可用。也可在 `spikes/` 下执行 `make gpui-kit-auto`。裸 gpui spike 用同一套环境，命令换成 `make gpui-auto`，成功时打印 `SPIKE_OK gpui ...`。

## 自检清单

按顺序勾：

- [ ] 在 `spikes/gui-gpui` 或 `spikes/gui-gpui-kit` 下 `rustc --version` 为 1.100 或更新（目录内有 `rust-toolchain.toml`）
- [ ] 存在 `/Applications/Xcode.app`（或你实际使用的完整 Xcode）
- [ ] `xcode-select -p` 指向该 Xcode 的 `Contents/Developer`
- [ ] `xcodebuild -version` 能跑
- [ ] `xcodebuild -showComponent MetalToolchain` 为已安装（Xcode 26+）
- [ ] `xcrun --sdk macosx metal --version` 成功
- [ ] `xcrun --sdk macosx --find metallib` 成功
- [ ] `spikes/gui-gpui` 能 `cargo run` 出窗
- [ ] `spikes/gui-gpui-kit` 能 `cargo run` 出窗（正式壳对照）

## 常见失败

| 现象 | 原因 | 处理 |
|------|------|------|
| `xcrun: error: unable to find utility "metal"` | 仍指向 Command Line Tools，或没有完整 Xcode | 安装完整 Xcode，并 `xcode-select --switch` 到它 |
| `cannot execute tool 'metal' due to missing Metal Toolchain` | 完整 Xcode 已装，但 Metal Toolchain 未装（Xcode 26+ 常见） | 执行本文第 4 步 |
| `unable to find utility "metallib"` | 同上，缺 Metal Toolchain | 同上 |
| 刚装完工具链，`xcrun` 仍报缺 Metal Toolchain | `xcrun` 缓存了旧的 stub 路径 | `xcrun --kill-cache` 后再跑 `xcrun --sdk macosx metal --version` |
| 多份 Xcode，工具链装在另一份上 | `xcode-select` 指到未装组件的那份 | 先切到目标 Xcode，再安装并验证 |
| `error[E0658]: use of unstable library feature trim_prefix_suffix` | 默认 rustc 低于 1.100 | 在 `spikes/gui-gpui` 使用目录内 toolchain，或 `rustup toolchain install 1.100.1` |
| 文字占位但看不见 | 未开 `font-kit` | 保持 spike 里的 `features = ["font-kit"]` |
| `metal shader compilation failed` 且 stderr 是 shader 语法/SDK 错误 | 工具链已在，编译本身失败 | 看完整 stderr；确认 macOS SDK 可用 |

本仓库 2026-12-17 的 spike 记录发生在「只有 Command Line Tools」时，报错是找不到 `metal`。2026-12-18 本机已切到 **Xcode 27.2** 并装上 Metal Toolchain 后，还需 rustc 1.100+；随后 `SPIKE_AUTO_QUIT=1 cargo run` 打印了 `SPIKE_OK gpui`。

## 可选：构建阶段跳过 Metal Toolchain

仅当你明确接受「启动时再编译 shader」时使用。在 `spikes/gui-gpui/Cargo.toml` 改为：

```toml
gpui_platform = { version = "0.3", features = ["font-kit", "runtime_shaders"] }
```

这样 `cargo build` 改为拼接 shader 源码。构建仍需完整 Xcode 提供的 macOS SDK，运行时仍依赖系统 Metal。官方说明：打开该 feature 后，shader 改在渲染器启动时编译。

当前 spike **没有**启用这一项。按仓库默认路径构建时，请安装 Metal Toolchain。

## 和仓库其他部分的关系

| 目标 | 要不要本文环境 |
|------|----------------|
| `make build-cli` / `muxdrome` CLI | 不要 |
| egui / iced spike | 不要（本机 CLT 即可） |
| Tauri spike | 按其自身 Node / WebView 要求 |
| `spikes/gui-gpui` / `spikes/gui-gpui-kit` | **要**：完整 Xcode +（Xcode 26+）Metal Toolchain；rustc 1.100+ |
| 正式 `crates/gui` 且 `GUI_PROVIDER=gpui`（默认，gpui-kit） | **要**：同上。启动：`make run-gui` |
| 正式 `crates/gui` 且 `GUI_PROVIDER=iced` | 不要本文的 Metal Toolchain。启动：`make run-gui GUI_PROVIDER=iced` |

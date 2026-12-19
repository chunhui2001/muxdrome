# GUI spikes（Phase 3 迭代 1）

可删除的最小原型，用于对比 **egui** / **iced** / **Tauri** / **gpui** / **gpui-kit**。  
正式业务逻辑不进这些目录；正式 GUI 见 [`docs/10-gui-tech-choice.md`](../docs/10-gui-tech-choice.md)（**gpui-kit**；次选裸 gpui）。

| 目录 | 栈 | 本机验证 | 快捷指令（在 `spikes/` 下） |
|------|----|----------|---------------------------|
| `gui-egui` | egui + eframe + tokio | 已通过 | `make egui` / `make egui-auto` |
| `gui-iced` | iced 0.14 + tokio | 已通过 | `make iced` / `make iced-auto` |
| `gui-tauri` | Tauri 2 + vanilla HTML | 已通过 | `make tauri-install` 后 `make tauri` / `make tauri-auto` |
| `gui-gpui` | gpui + gpui_platform | 已通过（需完整 Xcode、Metal Toolchain、rustc 1.100+），见 [`docs/11-gpui-build-env.md`](../docs/11-gpui-build-env.md) | `make gpui` / `make gpui-auto` |
| `gui-gpui-kit` | gpui-kit 1.0（默认 gpui 0.3 + 组件） | 已通过（环境同 gpui） | `make gpui-kit` / `make gpui-kit-auto` |

```bash
cd spikes
make help
make egui              # 开窗，可手动点按钮
make iced-auto         # SPIKE_AUTO_QUIT=1，跑完退出
make egui AUTO=1       # 任意目标加 AUTO=1 亦可
```

`*-auto` / `AUTO=1`：自动触发 1 s async 任务后退出。  
**勿**在 `gui-tauri/` 裸 `cargo run`（会冒泡到根 workspace 的 muxdrome）；用 `make tauri`。

这些目录**不是** Cargo workspace members（见根 `Cargo.toml` 的 `exclude`）。

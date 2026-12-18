# gui-tauri spike

不要在本目录直接 `cargo run`：Cargo 会冒泡到仓库根 workspace，跑出的是 **`muxdrome-cli` CLI**（`target/debug/muxdrome-cli`），不是本 spike。

推荐在 `spikes/` 用 Makefile：

```bash
cd spikes
make tauri-install    # 首次
make tauri            # 开窗
make tauri-auto       # SPIKE_AUTO_QUIT=1
```

或手写 npm：

```bash
cd spikes/gui-tauri
npm install
npm run dev
SPIKE_AUTO_QUIT=1 npm run dev
```

若坚持只用 cargo：

```bash
cd spikes/gui-tauri/src-tauri
SPIKE_AUTO_QUIT=1 cargo run
```

（`src-tauri` 已在根 `Cargo.toml` 的 `exclude` 里，不会进 workspace。）

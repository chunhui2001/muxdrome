# muxdrome

用 Rust 实现的 iOS / Apple Silicon 侧载工具（Sideloadly 类替代方案）。

目标：把本地未签名 `.ipa` 用免费或付费 Apple ID 重签后，经 USB / Wi‑Fi 安装到本机信任的设备上。

> 状态：Phase 1 迭代 1–8 已完成；**完成线未完成**（缺 USB 真机 + unsigned IPA；仓库无密钥已核对）。细节见 [docs/07-phase1-plan.md](docs/07-phase1-plan.md)。错误文案已收口；`doctor` 摘要含配置、钥匙串会话、`usbmuxd`、USB 数量。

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
| [docs/08-phase3-plan.md](docs/08-phase3-plan.md) | Phase 3 小步迭代与验收（选型 → GUI → Wi‑Fi → 守护） |
| [docs/09-gui-tech-choice.md](docs/09-gui-tech-choice.md) | GUI 选型结论（gpui-kit；候选含 egui / iced / Tauri / gpui） |
| [docs/10-gpui-build-env.md](docs/10-gpui-build-env.md) | GPUI 在 macOS 上的构建环境依赖与安装指导 |

## 快速原则

1. **优先复用开源**：签名 / 门户 / 设备通信不要从零协议堆砌（见 `03-open-source.md`）。
2. **先 CLI，后 GUI**：clap 打通「签 + 装」，正式壳为 gpui-kit（见 `09`）。
3. **不逆向 Sideloadly**：闭源兼容性差时，对照 Impactor / isideload / sideport 修协议更稳。
4. **密钥不进仓库**：Apple ID、p12、配对文件只放本机钥匙串或 gitignore 路径。

## 仓库结构（预期）

```text
muxdrome/
├── Cargo.toml          # workspace
├── crates/
│   ├── core/           # 共享库：config / devices / login / sign / install / errors
│   └── cli/            # 薄封装：clap → core；终端密码 / 2FA / 满证询问
├── third_party/
│   └── isideload/      # vendored：登录 / 门户 / 重签 / 安装（可改源码）
├── docs/               # 背景与设计文档
└── README.md
```

后续可再拆 GUI 壳与可选 daemon；业务仍只进 `muxdrome-core`。

## 开发

```bash
make help
make update              # 更新依赖
make build               # 调试构建
make package             # 发布构建并打包到 dist/
make run ARGS="doctor"          # 调试构建并运行（ARGS 原样传给 muxdrome）
make run-release ARGS="certs"   # 运行 release 可执行文件
make release                    # 推送当前分支、打 tag、创建 GitHub Release

# ARGS 示范
make run ARGS="--help"
make run ARGS="devices"
make run ARGS="login"
make run ARGS="logout"
make run ARGS="certs"
make run ARGS="sign ./app-unsigned.ipa"
make run ARGS="install ./app-unsigned.ipa"
```

版本号取自 `Cargo.toml` 的 `workspace.package.version`。打 release 前先提交改动；要发新版本就改这个号再执行 `make release`。

## 相关上游

- [isideload](https://github.com/nab138/isideload) — Apple ID 侧载库  
- [idevice](https://github.com/jkcoxson/idevice) — 设备协议  
- [Impactor](https://github.com/claration/Impactor) — 完整侧载应用参考  
- [sideport](https://github.com/van1dalgrr-arch/sideport) — 终端侧载参考  

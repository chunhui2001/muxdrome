# docs

按编号阅读：

1. [01-background.md](01-background.md) — 为什么做  
2. [02-architecture.md](02-architecture.md) — 怎么拆  
3. [03-open-source.md](03-open-source.md) — 用什么库  
4. [04-apple-limits.md](04-apple-limits.md) — 账号硬限制、entitlement 含义、签名账号与设备账号  
5. [05-roadmap.md](05-roadmap.md) — 做什么、按什么顺序  
6. [06-unsigned-ipa-pipeline.md](06-unsigned-ipa-pipeline.md) — 怎么接未签名 IPA 流水线  
7. [07-phase1-plan.md](07-phase1-plan.md) — Phase 1 的小步迭代、验收清单和功能测试点  
8. [08-phase3-plan.md](08-phase3-plan.md) — Phase 3 的小步迭代（选型 → GUI → Wi‑Fi → 守护）、验收清单和验收指南  
9. [09-gui-tech-choice.md](09-gui-tech-choice.md) — Phase 3 迭代 1 产出：GUI 选型结论（**gpui-kit**；候选含 egui / iced / Tauri / gpui）
10. [10-gpui-build-env.md](10-gpui-build-env.md) — 在 macOS 上构建 GPUI 所需的 Xcode / Metal Toolchain 与安装步骤。正式 GUI：`make run-gui`（默认 gpui）或 `make run-gui GUI_PROVIDER=iced`
11. [11-phase2-plan.md](11-phase2-plan.md) — Phase 2 的小步迭代（覆盖、`--udid`、进度、refresh、脱敏 debug、撤销判定）、验收清单和验收指南

实现过程中若选型变更，请同步改 `03` / `05` / `09`，并在 `05` 里程碑表补一行。

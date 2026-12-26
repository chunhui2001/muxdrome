# 路线图

## Phase 0 — 文档与仓库

- [x] 建立仓库与脚手架
- [x] 背景 / 架构 / 开源 / 限制 / 未签名 IPA 衔接文档
- [x] Cargo workspace + 空 CLI 脚手架

## Phase 1 — MVP CLI（签 + 装）（已完成）

验收标准：在一台已信任的 iPhone 上，用免费 Apple ID 安装自有流水线产出的 unsigned IPA，App 能打开到启动页。完成线核对表见 [07-phase1-plan.md](07-phase1-plan.md)。

迭代拆分、每步验收清单和功能测试点见 [07-phase1-plan.md](07-phase1-plan.md)。

- [x] 接入 `isideload::init` + minimal 示例等价流程
- [x] `muxdrome devices` 列出已连接设备
- [x] `muxdrome sign <ipa>`：已连接 Apple ID 账号 → 门户 → 重签 → `$MUXDROME_HOME/work/`（`.app` 与 `-signed.ipa`）
- [x] `muxdrome certs`：列出当前账号开发证书（本机是否匹配）
- [x] `muxdrome install <ipa>`：连接 Apple ID 账号 → 门户 → 重签 →（恰好一台 USB）安装
- [x] 2FA 交互输入（`connect`；多账号 + `quit`）
- [x] 可读错误（未配对、证书满、App ID 额度、安装拒绝、2FA/密码；`doctor` 摘要）
- [x] 密钥不写进仓库；本地配置目录约定落地（`accounts` + 钥匙串按邮箱存密码）

## Phase 2 — 实用增强

迭代拆分、每步验收清单和验收指南见 [08-phase2-plan.md](08-phase2-plan.md)。安装目标本阶段仍只认 USB；Wi‑Fi 安装留在 Phase 3。

- [x] `--bundle-id` / `--name` 覆盖
- [x] `--udid` 指定设备
- [x] 安装进度输出
- [x] `muxdrome refresh <bundle-id>` 或按已装列表刷新（`refresh --list` + `refresh <bundle-id> --ipa`，见 [08-phase2-plan.md](08-phase2-plan.md) 迭代 5）
- [x] 脱敏 debug 日志（见 [08-phase2-plan.md](08-phase2-plan.md) 迭代 4）
- [x] 证书撤销命令 → 不需要独立命令（满额询问已能按序号选证撤销；判定见 [08-phase2-plan.md](08-phase2-plan.md) 迭代 6）

## Phase 3 — 体验

迭代拆分、每步验收清单和验收指南见 [09-phase3-plan.md](09-phase3-plan.md)。Wi‑Fi 的 core 和 CLI 已完成。迭代 6–8 与迭代 11（汉堡页签、登录容错、Logs）已落地。刷新守护暂缓。迭代 9 的 Doctor / Certificates（含列证 2FA）已落地；Settings 与真账号补核仍待完成。

- [x] Wi‑Fi 安装（依赖配对与网络条件）。core + CLI 已完成；GUI 安装目标在迭代 8 补勾
- [ ] 后台 / 定时刷新守护（可选 launchd，暂缓）
- [x] GUI 技术方案选型 → **gpui-kit**（次选裸 gpui；放弃原生感硬约束后再评估 iced / Tauri）见 [10-gui-tech-choice.md](10-gui-tech-choice.md)
- [ ] 简单 GUI（默认 iced，构建可选 gpui-kit），复用同一库。交互与设计稿见 [12-gui-ux.md](12-gui-ux.md)

## Phase 4 — 高级（按需）

- [ ] dylib / framework 注入
- [ ] 去 app extension 以省 App ID 额度
- [ ] Apple Silicon Mac 安装 iOS App
- [ ] 与应用仓库 Makefile 集成：`make sideload-ios`

## 明确延后

- 完整复制 Sideloadly 全部长尾功能
- Windows 优先支持（可后做；先 macOS）
- 付费账号 App Store 上传（已有正式签名 / Transporter 路径）

## 里程碑记录

| 日期 | 里程碑 |
|------|--------|
| 2026-12-13 | 仓库与背景文档建立 |
| 2026-12-13 | 定名 muxdrome；文档去产品耦合 |
| 2026-12-17 | Phase 1 迭代 1：钉住 isideload 0.6.4 与 idevice 0.1.68，启动时 init，doctor 打出版本 |
| 2026-12-17 | Phase 1 迭代 2：本地配置目录 `$MUXDROME_HOME`，doctor 报告路径和邮箱 |
| 2026-12-17 | Phase 1 迭代 3：`devices` 经 usbmuxd 列出 UDID、连接类型和设备号 |
| 2026-12-17 | Phase 1 迭代 4：`connect` 终端密码与 2FA；Anisette 进钥匙串 `muxdrome`；无 `anisette_url` 拒绝连接 Apple ID 账号 |
| 2026-12-17 | 迭代 4 补丁：启动时安装 rustls ring；连接 Apple ID 账号的错误收成单行；负向 Anisette/账号路径本机核对 |
| 2026-12-17 | 配置支持多账号：`accounts` 列表 + `apple_id` 当前项；旧单字段配置仍可读 |
| 2026-12-17 | 迭代 4 完成：多账号 `connect` 切换 / 写回配置；`quit` 按账号或全部清钥匙串；成功连接 Apple ID 账号与钥匙串复用已核对 |
| 2026-12-17 | Phase 1 迭代 5：`sign` 调用 `sign_app`，产物进 `$MUXDROME_HOME/work/`；证书满默认拒绝撤销 |
| 2026-12-17 | 迭代 5 完成：`sign`、codesign ANSI 摘要、满证询问/撤销、钥匙串 vault 本机核对通过 |
| 2026-12-17 | Phase 1 迭代 6：`certs` 列出门户开发证书与本机匹配；多账号选择；ANSI 表格（含 team / 完整 serial） |
| 2026-12-17 | Phase 1 迭代 7：`install` 先签名再装；安装阶段要求恰好一台 USB；无设备时已签名包进 work/ |
| 2026-12-17 | Phase 1 迭代 8：错误文案收口；`doctor` 摘要（会话 / usbmuxd / USB 数） |
| 2026-12-17 | Phase 1 完成线核对：未完成——缺 USB 真机与 unsigned IPA；仓库无密钥通过 |
| 2026-12-17 | Phase 3 迭代 1：GUI 选型 → egui + eframe（次选 iced）；spike 见 `spikes/`；结论 `10-gui-tech-choice.md` |
| 2026-12-18 | Phase 3 迭代 1 改选：硬约束定为原生感 + 成品控件；正式 GUI → **gpui-kit**；见 `10-gui-tech-choice.md` |
| 2026-12-18 | Phase 3 迭代 2：抽出 `muxdrome-core`；CLI 变薄，连接 Apple ID 账号 / 签名仍只有一套实现 |
| 2026-12-18 | Phase 3 迭代 3：`crates/gui` 脚手架与只读 doctor 状态页；默认 `GUI_PROVIDER=gpui`（gpui-kit），可选 `GUI_PROVIDER=iced`；`make build-gui` / `make run-gui` |
| 2026-12-18 | Phase 3 迭代 4：GUI 连接 / 退出 Apple ID 账号；core `Interact` 改为结构化回调（CLI stdin / GUI 面板） |
| 2026-12-18 | GUI crate 拆成 `common/`（无 UI 依赖）与 `provider/gpui/` / `provider/iced/` 两套底层，便于后期换 UI |
| 2026-12-18 | `sign` 在 `$MUXDROME_HOME/work/` 同时写出已签名 `.app` 与 `-signed.ipa` |
| 2026-12-18 | Phase 1 迭代 7 真机完成：USB 安装自有 unsigned IPA，主屏有图标，冷启动进启动页 |
| 2026-12-18 | Phase 2 迭代计划落地：`docs/08-phase2-plan.md`（覆盖 / `--udid` / 进度 / refresh / 脱敏 debug / 撤销判定） |
| 2026-12-18 | Phase 2 迭代 1：`sign` / `install` 支持 `--bundle-id` 与 `--name`；非法参数在连接 Apple ID 账号前失败 |
| 2026-12-18 | Phase 2 迭代 2：`install --udid` 指定 USB 设备完成真机验收；`sign` 摘要新增 `bundle_id` / `name` |
| 2026-12-18 | 拆成两步流程：`sign` 负责 Apple ID 登录、可选 `--udid` 登记设备与重签；`install` 纯本地校验已签名包与 `ProvisionedDevices` 后经 USB 安装（不再登录 Apple ID） |
| 2026-12-19 | Phase 2 迭代 3：core 进度回调；`sign` 输出阶段，`install` 输出节流百分比（只在成功后到 100%）并以 `install complete` 收尾；重定向到文件仍可见 |
| 2026-12-19 | Phase 2 迭代 6：证书撤销判定为不需要独立命令；`certs` 保持只读，撤销仍只在 `sign` 满额时询问，无自动撤销 |
| 2026-12-19 | Phase 2 完成：迭代 1–6 与完成线验收全部通过 |
| 2026-12-19 | Phase 1 完成：完成线总场景全部通过（免费备用 Apple ID、unsigned IPA、USB 真机签装、主屏图标、冷启动、无密钥） |
| 2026-12-19 | Phase 3 迭代 10：GUI 紧凑窗口设计稿与交互说明，见 `12-gui-ux.md`；确认前不改窗口代码 |
| 2026-12-19 | GUI 设计稿同步到 v0.3：OFF / ON 贴边圆点、LOGIN 沉底、Sign / Install 分步与进度条、设备下拉两行与双向滚动 |
| 2026-12-19 | GUI 设计稿 v0.4 已确认：Sign 传当前 UDID、Needs Sign、断开确认、系统标题栏、补齐失败/成功/2FA/满证/Anisette；窗口改版尚未开工 |
| 2026-12-19 | GUI 设计稿 v0.5：关闭系统标题栏，自定义标题栏左上汉堡、右上关闭 |
| 2026-12-19 | GUI 设计稿 v0.6：补上第一次启动默认 OFF 主屏 |
| 2026-12-19 | GUI 设计稿 v0.7：Anisette 页和设置页提供备选地址，点一项填入 URL |
| 2026-12-19 | GUI 设计稿 v0.8：满证页 Revoke selected / Refuse 沉底 |
| 2026-12-19 | GUI 设计稿 v0.9：2FA 页去掉 Back，Cancel 即返回 |
| 2026-12-19 | GUI 设计稿 v0.10：选账号、登录、Anisette 的 Back 挪到底部一行左侧 |
| 2026-12-19 | GUI 设计稿 v0.11：2FA 页 Submit / Resend / Cancel 沉底 |
| 2026-12-19 | GUI 设计稿 v0.12：设备下拉最多显示 20 项；20 项及以下不显示纵向滚动条；下拉可超出窗口，主屏高度不变 |
| 2026-12-19 | GUI 设计稿 v0.13：下拉项加设备类型图标；两行不换行；超长项时窗口加宽；补上超过 20 项的滚动示例 |
| 2026-12-19 | GUI 设计稿 v0.14：补齐登录失败、2FA 换方式、无设备、多设备未选、usbmuxd 不可达、签名失败、设置保存与切换账号 |
| 2026-12-19 | GUI 设计稿 v0.15：设备下拉最多显示 10 项；超过 10 项才出现纵向滚动条 |
| 2026-12-19 | GUI 设计稿 v0.16：2FA 换方式只在需要时展开；签名加进行中动画；多设备未选仍可 Sign；收起下拉回到 240；密码被拒先提示；Cancel 回预览 |
| 2026-12-19 | GUI 设计稿 v0.17：Resend 后出现 Need another way；恰好一台自动选定；进行中禁用开关下拉和换包；Cancel 中止任务；断开清掉当前包；Sign 缺 Anisette 先填写 |
| 2026-12-19 | Phase 3 重排：刷新守护暂缓；GUI 按确认稿做迭代 6 壳与登录、7 设备下拉、8 签装、9 左上菜单 |
| 2026-12-19 | Phase 3 迭代 6：紧凑壳与登录向导落地（自定义标题栏、OFF / ON、Anisette、2FA）；真账号窗口内连接 / 断开仍待补核 |
| 2026-12-20 | Phase 3 迭代 8：GUI 真机 Sign / Install、主屏图标、冷启动和网络设备验证完成 |
| 2026-12-20 | 发布 v0.1.0：CLI/GUI 归档及 Apple Silicon / Intel GUI DMG（含 SHA-256）上传 GitHub Release；相关文档与路线图同步 |
| 2026-12-26 | 撤回 v0.1.0 并重发：GUI DMG 改为 ad-hoc 签名（去掉 hardened runtime），修复 macOS 安装时「文件已损坏」 |
| 2026-12-26 | 发布 v0.1.1：汉堡菜单与展开面板融成标题栏页签（iced / gpui）；CLI/GUI 归档及双架构 DMG 上传 GitHub Release |
| 2026-12-26 | 发布 v0.1.2：Apple ID 登录在 GSA 身份拒绝后按 Anisette 备选轮换重试；X-Xcode-Version 对齐 client_info；CLI/GUI 归档及双架构 DMG 上传 GitHub Release |
| 2026-12-26 | 发布 v0.1.3：独立 Logs 窗口（缩放、换行、贴底、多选复制）；Anisette 按 URL 隔离状态并在 GSA 前探测；CLI/GUI 归档及双架构 DMG 上传 GitHub Release |
| 2026-12-26 | Phase 3 迭代 11：汉堡页签、登录容错（身份拒绝后 hop，含身份后再出现的密码形态错误）与 Logs 窗口（含等宽字体）完成 |
| 2026-12-26 | 发布 v0.1.4：身份拒绝后的笼统「账号不对」继续换 Anisette；Logs 等宽字体；CLI/GUI 归档及双架构 DMG 上传 GitHub Release |
| 2026-12-27 | Phase 3 迭代 11 续：GSA 503 当瞬时失败重试、2FA 后不再 hop Anisette、Logs 用仓库内 JetBrains Maple Mono；证书列表/撤销走 GUI 2FA |
| 2026-12-27 | 发布 v0.1.5：登录容错与 Logs 中文等宽、Certificates 2FA；CLI/GUI 归档及双架构 DMG 上传 GitHub Release |

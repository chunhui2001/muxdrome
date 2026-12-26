# 架构

## 总览

侧载工具复刻的是 **Xcode 免费/付费开发者安装流程**，而不是「破解安装」：

```text
IPA (unsigned / foreign-signed)
        │
        ▼
┌───────────────┐
│ 1. Auth       │  Apple ID + 2FA + Anisette
└───────┬───────┘
        ▼
┌───────────────┐
│ 2. Portal     │  注册设备 / 证书 / App ID / 描述文件
└───────┬───────┘
        ▼
┌───────────────┐
│ 3. Transform  │  （可选）改名、Bundle ID、去插件、注入
└───────┬───────┘
        ▼
┌───────────────┐
│ 4. Resign     │  codesign + entitlements + embed profile
└───────┬───────┘
        ▼
┌───────────────┐
│ 5. Install    │  usbmuxd → lockdown → AFC → installation_proxy
└───────────────┘
```

## 模块建议（crate 边界）

| 模块 | 职责 | 建议依赖 |
|------|------|----------|
| `auth` | 连接 Apple ID 账号、会话、Anisette 数据源 | 参考 isideload |
| `portal` | Developer Services：证书、App ID、profile、设备 UDID | 同 isideload |
| `ipa` | 解压 / 改 Info.plist / 重打包 | zip、plist |
| `resign` | 代码签名、entitlements | apple-codesign 系 |
| `device` | 列设备、配对、上传、安装、日志 | idevice |
| `refresh` | 到期前重签重装（守护进程或 cron） | 组合上述模块 |
| `cli` | 用户入口 | clap |

第一阶段代码曾全部放在 `crates/cli`。Phase 3 迭代 2 起，可复用逻辑在 `crates/core`（`muxdrome-core`）；`cli` 只保留参数解析、终端 I/O 和日志初始化。迭代 3 起正式 GUI 在 `crates/gui`，只调用 core，不另写连接 Apple ID 账号或签名。迭代 4 起 GUI 通过同一 `Interact` trait 完成连接 / 退出 Apple ID 账号。窗口交互以 [12-gui-ux.md](12-gui-ux.md) 为准；迭代 6 已落地紧凑壳与登录。构建时用 `GUI_PROVIDER=gpui`（默认，gpui-kit）或 `GUI_PROVIDER=iced` 选壳。`crates/gui/src/common/` 放与工具包无关的状态、账号、Interact 和窗口状态机；`provider/gpui/` 与 `provider/iced/` 只保留各自的窗口、控件和事件。

## 关键数据流

```text
install(ipa_path, apple_id):
  session  = auth.login(apple_id)
  team     = portal.ensure_team(session)
  device   = device.pick_connected()
  portal.register_device(udid)
  cert     = portal.ensure_development_cert()   # 私钥本地保管
  app_id   = portal.ensure_app_id(bundle_id)
  profile  = portal.fetch_profile(app_id, cert, devices)
  bundle   = ipa.prepare(ipa_path, overrides?)
  signed   = resign.sign(bundle, cert, profile)
  device.install(signed)
```

## `sign` 与 `install` 流程图

下图区分了「第一步 `sign`（需要 Apple ID）」与「第二步 `install`（纯本地校验 + USB 传输）」的边界：

![sign 与 install 流程图](assets/sign-install-flow.png)

```mermaid
flowchart TD
    IPA["未签名 IPA<br/>可选 --bundle-id / --name / --udid"] --> AUTH

    subgraph STEP1["第一步：muxdrome sign（需要 Apple ID）"]
        AUTH["登录 Apple ID（钥匙串密码 / 2FA + Anisette）"]
        TEAM["获取开发团队 + 证书（私钥存钥匙串）"]
        REG["若传 --udid：在门户登记该设备 UDID"]
        APPID["确保 App ID 与描述文件（profile）"]
        RESIGN["本地重签（嵌入证书与 profile）"]
        OUT["输出到 $MUXDROME_HOME/work/<br/>.app 与 -signed.ipa"]
        AUTH --> TEAM --> REG --> APPID --> RESIGN --> OUT
    end

    OUT --> CHECK

    subgraph STEP2["第二步：muxdrome install（不依赖 Apple ID）"]
        CHECK{"本地校验签名<br/>_CodeSignature + embedded.mobileprovision"}
        CHECK -- "未签名" --> ERR_SIGN["报错退出：<br/>提示先运行 muxdrome sign"]
        CHECK -- "已签名" --> PICK{"选择 USB 设备<br/>（默认恰好 1 台，或 --udid）"}
        PICK -- "无 USB / 多 USB / 仅 network / 找不到 UDID" --> ERR_DEV["报错退出：<br/>提示调整 USB 或核对 devices"]
        PICK -- "命中 1 台 USB 设备" --> PROF{"校验 profile 的 ProvisionedDevices"}
        PROF -- "不含该 UDID" --> ERR_PROF["报错退出：<br/>提示先用 sign --udid 重新签名"]
        PROF -- "包含该 UDID" --> USB["通过 usbmuxd 传输并安装到设备"]
        TRUST["设备端：开启开发者模式（iOS 16+）<br/>设置 → 通用 → VPN 与设备管理 → 信任证书"]
        USB --> TRUST
    end
```

- **第一步 `sign`**：负责连接 Apple ID、门户（含可选 `--udid` 登记新设备）、重签，输出已签名的 `.app` 和 `-signed.ipa` 到 `$MUXDROME_HOME/work/`。
- **第二步 `install`**：纯本地操作，**不登录 Apple ID**。接收已签名的 `.ipa` 或 `.app`，先校验签名和设备 UDID，未签名则提示先运行 `muxdrome sign`，通过后直接经 `usbmuxd` 装到 USB 设备。
- **7 天续签**：免费账号的 profile 约 7 天过期，过期后需重新签名安装（Phase 2 `refresh`）。

## Anisette

连接免费开发者 Apple ID 账号通常需要 **Anisette**（类 Xcode 的设备证明数据）。常见做法：

- 本机提供（依赖本机 Apple 相关组件 / 服务）
- 自建或第三方 Anisette 服务器（可控性与隐私需自行权衡）

实现时把 Anisette 做成可插拔后端，避免写死单一来源。

## 配置与密钥存放

| 数据 | 建议位置 |
|------|----------|
| 当前 / 已知 Apple ID | `config.toml` 的 `apple_id` + `accounts`（可多账号；不含密码） |
| Apple ID 密码 | macOS Keychain，服务 `muxdrome`，按邮箱 `password:<email>`；`quit` 可按账号清除 |
| Anisette 状态 | 同上钥匙串账号 `ani_state:<url>`（每台 Anisette 服务器一份；旧键 `ani_state` 会迁到当前 URL；`quit` 全部时清除） |
| 开发证书私钥 / p12 | 钥匙串 / 本机专用目录 + gitignore；可导出给 SideStore 类工具 |
| 设备配对文件 | 系统已有配对；AltStore 风格配对文件按需生成 |
| CLI 配置 | `$MUXDROME_HOME` 或 `~/.config/muxdrome/config.toml` |

## 错误模型

对用户暴露可行动的错误，而不是原始 HTTP：

- 2FA 需要验证码
- 证书数量达上限（是否撤销旧证书需确认）
- 本周 App ID 额度用尽
- 设备未信任 / 未配对
- 安装被 iOS 版本或 entitlements 拒绝

日志分级：`user`（默认）/ `debug`（协议细节，可脱敏）。

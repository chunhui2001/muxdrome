# Phase 1 开发计划 — MVP CLI（签 + 装）

总验收（来自路线图）：在一台已信任的 iPhone 上，用免费 Apple ID 安装自有流水线产出的 unsigned IPA，App 能打开到启动页。

路径沿用 [03-open-source.md](03-open-source.md) 的路径 A：`isideload` 负责连接 Apple ID 账号、门户、重签和安装，`idevice` 负责列出 USB 设备。第一阶段代码留在 `crates/cli`，不新拆 crate。`idevice` 在 0.2 之前每次小版本都可能破接口，两个依赖都钉死具体版本。

每完成一个迭代就停下来，按该迭代的验收清单和功能测试点在真机或本机上核对，再进入下一步。

## 本阶段不做

这些留在 Phase 2 及以后（Phase 2 迭代见 [08-phase2-plan.md](08-phase2-plan.md)）：

- `--bundle-id` / `--name`
- `--udid` 选设备（多台 USB 设备时直接报错，要求只留一台）
- 安装百分比进度
- `refresh`
- Wi‑Fi 安装、GUI、注入、自动撤销证书

密钥约定：

- Apple ID 邮箱可以进 `config.toml`（`apple_id` 当前项 + `accounts` 列表）。
- 密码只从终端提示读入，成功后按邮箱进钥匙串；不进参数、配置、日志、仓库。`quit` 按账号清除。
- Anisette 状态与开发证书私钥走钥匙串（`KeyringStorage`，服务名 `muxdrome`）；Anisette 多账号共用。
- 证书数量到上限时询问；用户拒绝则失败退出。不自动撤销。
- Anisette 使用 `remote-v3`，地址必须由配置显式给出，不内置公共服务器。

日志继续用现有格式：`时间 级别 模块::文件:行号 消息`。默认 `info` 不打印 token、密码、cookie、p12。

## 建议测试环境

- macOS，本机 `usbmuxd` 可用。
- 一台已「信任此电脑」的 iPhone 或 iPad。`devices` 不要求开发者模式。安装并冷启动进启动页之前，要在 iOS 16 / iPadOS 16 及以后打开：设置 → 隐私与安全性 → 开发者模式，然后按提示重启并确认。
- 一个备用 Apple ID。
- 一份自有流水线的 unsigned IPA。负向测试可以另用损坏文件，不要用无权安装的包。

---

## 迭代 1 — 接入库并完成初始化

状态：已完成（2026-12-17，本机核对）。

把 `isideload` 0.6.4（打开 `install` feature）和 `idevice` 0.1.68（`usbmuxd`）钉进 workspace。进程启动后、解析子命令之前调用 `isideload::init()`。`doctor` 打出初始化成功和两个库的版本。此步不连接 Apple ID 账号、不访问设备。

### 验收清单

- [x] `make build-cli` 通过。
- [x] `make run-release-cli ARGS="doctor"` 退出码 0，日志里能看到 init 成功和库版本。
- [x] 日志仍带时间、级别、`模块::文件:行号`。
- [x] `Cargo.toml` / `Cargo.lock` 钉住 `isideload` 与 `idevice` 的具体版本。
- [x] 仓库里没有真实连接 Apple ID 账号的材料和设备信任材料：Apple ID 邮箱、密码、会话；`.p12`；描述文件（`.mobileprovision`）；电脑与手机的配对记录。文档里写出「不要提交这些」可以留下。

### 功能测试点

1. 通过。`make run-release-cli ARGS="doctor"` 的新增日志来自 `muxdrome::crates/cli/src/main.rs`，不是库内部的裸 `println`。
2. 通过。`make run-cli ARGS="doctor"` 与 release 可执行文件输出同一组状态，级别都是 `info`：`isideload init ok`、`isideload version 0.6.4`、`idevice version 0.1.68`。
3. 通过。在本仓库内搜索 `.p12`、`.mobileprovision`、配对 plist，以及代码和配置里的邮箱、密码、会话，结果为空。`docs/` 里解释这条规则的句子不算失败。搜索范围不含家目录、钥匙串和 `target/`。

---

## 迭代 2 — 本地配置目录

状态：已完成（2026-12-17，本机核对）。

约定配置根目录：`$MUXDROME_HOME`，未设置时为 `~/.config/muxdrome/`。

`config.toml` 只放非秘密项。当前选中账号用 `apple_id`，已知账号列表用 `accounts`（可多个；密码仍在钥匙串）：

```toml
apple_id = "dev@example.com"
accounts = [
  "dev@example.com",
  "other@example.com",
]
anisette = "remote-v3"
anisette_url = "https://anisette.example"
```

只有 `apple_id`、没有 `accounts` 的旧文件仍然可读。提交一份 `config.example.toml`。真实配置留在本机，不进仓库。`doctor` 打印解析后的配置路径、文件是否存在、当前邮箱与账号列表。不创建密码文件。

### 验收清单

- [x] 没有配置文件时，`doctor` 仍成功，并写明应创建的路径和字段。
- [x] `MUXDROME_HOME` 指向临时目录时，不读写用户真实家目录。
- [x] 非法 toml 或未知 `anisette` 值：退出码非 0，日志指出哪一项不对。
- [x] 示例配置没有密码、cookie、机器密钥或 p12 的值。注释可以说明密码在终端输入。

### 功能测试点

1. 通过。临时空目录作为 `MUXDROME_HOME` 时，`doctor` 退出码 0。日志给出 `config.toml` 路径，并用 `👉 You need to create <path> ...` 写明要自己创建，以及字段 `apple_id, accounts, anisette, anisette_url`。程序不写这个文件。
2. 通过。只有 `apple_id` 的合法配置会在日志里打出该邮箱（并视为唯一账号）。
3. 通过。`anisette = "nope"` 时退出码非 0，错误日志点名 `anisette`。非法 toml 同样非 0，并点名出错字段。
4. 通过。临时目录里只有测试写入的 `config.toml`，没有口令或证书。设置了 `MUXDROME_HOME` 时不会碰真实家目录。

---

## 迭代 3 — `muxdrome devices`

状态：列出 USB 真机、无设备、`usbmuxd` 不可达，锁屏和亮屏下列出同一台 USB 设备，以及拔线后的两种结果，已在本机核对（2026-12-17）。未打开无线显示时拔线回到无设备；打开无线后拔线，同一台以 `network` 列出。关闭开发者模式尚未核对。

用 `idevice` 连接本机 `usbmuxd`，列出设备。每台打出 UDID、连接类型（USB / 网络）、usbmuxd 设备号。

iPhone 和 iPad 都算。插上 iPad、在屏幕上点「信任此电脑」后，应和其他 USB 真机一样列出 UDID、`USB` 和 usbmuxd 设备号。锁屏时通常也能看到。模拟器不经过 `usbmuxd`，`devicectl list devices` 里 Reality 为 `simulated` 的设备不会出现；本机只有模拟器时，日志仍是无设备。

列出设备不需要开发者模式。插上并解锁就能看到 UDID；「信任此电脑」是为了后面的安装。安装并打开开发证书签过的 App 才需要开发者模式：iOS 16 / iPadOS 16 及以后，在设置 → 隐私与安全性 → 开发者模式中打开，重启后再确认一次。

不插线也可以被列出来。先用数据线配对并点过「信任此电脑」，再打开无线显示，拔线后和这台电脑在同一个 Wi-Fi。

访达里打开无线显示：

1. 左侧「位置」里点这台设备。左边没有时，打开「访达 → 设置 → 边栏」，勾选「CD、DVD 和 iOS 设备」。
2. 在「通用」页最下面勾选「在 Wi-Fi 上显示此 iPhone」或「在 Wi-Fi 上显示此 iPad」。
3. 勾上后先不要拔线，等访达同步完。

也可以用 Xcode：菜单 Window → Devices and Simulators，选中这台设备，勾选 Connect via network。

然后再拔线。这时日志里的连接类型是 `network`，不是 `USB`。本阶段的 `install` 仍要求恰好一台 USB 设备。Wi‑Fi 安装留在 Phase 3（见 [05-roadmap.md](05-roadmap.md) 与 [09-phase3-plan.md](09-phase3-plan.md)）；Phase 2 只做 `--udid` 等实用增强，仍不装 network 设备。没有打开无线显示时，拔线后应回到无设备。

无设备：退出码 0，日志说明当前没有设备。`usbmuxd` 连不上：退出码非 0，说明检查线缆和「信任此电脑」，不把底层栈当成给用户的主消息。

### 验收清单

- [x] `devices` 不再返回 “not implemented”。
- [x] 不插真机时退出码 0，且有明确的「无设备」日志。只有模拟器时同样如此。
- [x] 插入一台 USB iPhone 或 iPad 时，UDID 与 `idevice_id -l`（或“访达”里该设备）一致。本次与 `devicectl` 中同一台 iPad 的 UDID 一致。开发者模式关闭时也必须能列出：这一条尚未单独复核。
- [x] 已打开「在 Wi-Fi 上显示」并拔线后，同一台设备以 `network` 列出。未打开时，拔线后为无设备。本阶段不通过 Wi-Fi 安装。
- [x] `usbmuxd` 不可达时，错误说明下一步，而不是只剩传输层报错。默认日志要求检查线缆和「信任此电脑」；`RUST_LOG=debug` 才出现底层 `No such file or directory`。

### 功能测试点

1. 通过。不插真机时 `make run-release-cli ARGS="devices"` 退出码 0，日志为 `no devices connected`。当时 `devicectl` 里只有模拟器。
2. 通过。USB 连接的 iPad，日志为 `udid … connection USB usbmuxd 1`，UDID 与 `devicectl` 一致。开发者模式是否关闭未单独复核。
3. 通过。未打开无线显示时拔线回到无设备；打开无线后拔线为 `udid … connection network usbmuxd 2`，与 USB 时是同一台。
4. 通过。锁屏和亮屏各列一次，看到的是同一台 USB 设备。
5. 通过。日志行包含 `muxdrome::crates/cli/src/main.rs:行号`。

---

## 迭代 4 — 连接 Apple ID 账号与 2FA

状态：已完成（2026-12-17，本机核对）。含多账号选择、`connect` / `quit`、钥匙串按邮箱存密码、成功连接 Apple ID 账号与团队日志；错误 2FA 提示与再输入已核对。启动时安装 rustls `ring` provider，否则 HTTPS 连接 Apple ID 账号会 panic。

新增 `muxdrome connect`，用来连接 Apple ID 账号。此步不签名、不安装。

- 多账号：终端列出 `accounts`，可选当前账号、编号选已有账号，或输入新邮箱；新邮箱会写入 `accounts` 并设为当前 `apple_id`。
- 密码用隐藏输入读取（`rpassword`），提示前打印当前 `Apple ID: <email>`，不进 CLI 参数。
- 2FA 回调从终端读验证码。库在验证码错误时会再次调用回调（带 `last_error`）；本命令提示后允许再输入。若用户中止，日志说明重新执行 `connect`。
- Anisette：`anisette_provider` 记入日志（配置键仍是 `anisette`）。状态写入钥匙串服务 `muxdrome`（`KeyringStorage`，账号 `ani_state`，多账号共用）。首次或钥匙串无密码时可选 / 校验 `anisette_url`；已有该邮箱钥匙串密码时可跳过 Anisette 菜单。isideload 0.6.4 不持久化 Apple 会话（`spd`），因此每次 `connect` 仍要走连接 Apple ID 账号的流程，并可能再要 2FA。
- 成功连接 Apple ID 账号后把密码存进钥匙串（`password:<email>`，按邮箱分开），不进 `config.toml` / 日志 / 进程参数。再次 `connect` 同一邮箱时直接复用，不再提示输入。
- 未配置 `anisette_url` 时拒绝连接 Apple ID 账号，不会去连 Anisette 或 Apple。
- 把认证失败收成单行可读日志：密码/账号错误、验证码错误、Anisette 不可用。

成功日志只含团队名称和 Team ID（`team <name> id <team_id>`）。

另有 `muxdrome quit`：终端选择要退出的账号（Enter 当前、数字选账号、或 `a` 全部）。单账号只清该邮箱的钥匙串密码与证书私钥；选全部时再清共用 Anisette（`ani_state`）。不改 `config.toml` 里的 `apple_id` / `accounts`。可重复执行。

### 验收清单

- [x] 进程参数、`config.toml`、`info` 日志里都没有密码。（命令不接受密码参数；配置解析拒绝 `password` 键；错密探测日志也不含输入）
- [x] 需要 2FA 时命令停住等待验证码，而不是直接失败。
- [x] 错误验证码有明确提示。
- [x] 连接 Apple ID 账号相关的钥匙串条目会出现；配置目录里没有明文密码。（`ani_state`、`password:<email>`；成功连接 Apple ID 账号后可见团队日志）
- [x] 缺少 `anisette_url` 时不会发出连接 Apple ID 账号的请求。
- [x] `connect` 可在多个 `accounts` 间切换，新邮箱会写回配置。
- [x] `quit` 可按账号或全部清理钥匙串，且不改配置里的邮箱列表。

### 功能测试点

1. 通过。不写 `anisette_url` 就 `connect`，退出码非 0，日志为 `anisette_url is not set in config.toml; Apple ID account connect refused before contacting Apple`。缺少整个配置文件时同样在发请求前失败。
2. 通过（负向）。不可达 `anisette_url` → `Anisette is unavailable; check anisette_url and try again`，退出码非 0，配置目录与日志都不含这次输入的密码。活着的 Anisette + 无效账号 → `Apple ID password or account rejected: …`，同样不含密码。真实账号故意输错密码仍建议再点一次确认文案。
3. 通过。正确密码加正确 2FA，日志出现 `team <name> id <team_id>`，不出现 token。
4. 通过。正确密码加错误 2FA，看到明确提示，并可再输入。
5. 通过。密码只经隐藏提示读入，不进 clap 参数；探测过程日志与配置目录均无密码。提示前打印当前 Apple ID。
6. 通过（钥匙串复用）。isideload 不复用 Apple 会话，但成功连接 Apple ID 账号后密码进钥匙串；再次 `connect` 同一邮箱不再提示密码。`quit` 后才会再要密码。密码仍不进配置目录。
7. 通过。`connect` 列出 `accounts`，可选已有或输入新邮箱并更新 `apple_id` / `accounts`。
8. 通过。`quit` 列出账号；选单个只清该邮箱密码/证书；选 `a` 再清 `ani_state`；`config.toml` 邮箱不变。

---

## 迭代 5 — 只重签

状态：已完成（2026-12-17，本机核对）。

新增 `muxdrome sign <ipa>`，调用 `sign_app`，把签好的 `.app` 放在 `$MUXDROME_HOME/work/`，并同时打成 `-signed.ipa`（`*-unsigned.ipa` 会换成 `*-signed.ipa`）。日志打出 `.app` 路径并紧接着提示 `verify with: codesign -dv <path>`，再自动跑 `codesign -dvv` 并以 ANSI 表格输出简化摘要（apple_id / identifier / team / authority / signed / format / app / ipa；`apple_id` 为本次签名账号，`authority` 为实际签名证书，`app` / `ipa` 为本地已签名产物路径）。不连接设备。

未连接 Apple ID 账号：警告该账号未连接，询问是否现在连接；同意则走与 `connect` 相同的密码 / Anisette / 2FA，成功后继续签名。拒绝连接则退出码 0。证书达到上限：先询问是否撤销；默认拒绝，拒绝后退出并说明证书仍在。不调用自动撤销。

### 验收清单

- [x] 未连接 Apple ID 账号时不会直接开始签名；先引导连接，连接成功后再签。
- [x] 一份真实 unsigned IPA 得到已签名产物，日志给出路径。
- [x] 证书满时，拒绝撤销不会删掉已有开发证书。（单测覆盖「询问后拒绝 → 不返回序列号」；本机满证路径已核对：询问后可选撤销再签）
- [x] 产物和私钥都不在 git 仓库内。（写到 `$MUXDROME_HOME/work/`，不在仓库）

### 功能测试点

1. 通过。所选账号无钥匙串密码时，`sign` 警告未连接并询问 `Connect now? [Y/n]`；拒绝则退出码 0，同意则进入连接流程后再继续签名。
2. 通过。路径不存在，沿用「IPA not found」，退出码非 0。
3. 通过。把普通文本文件改名为 `.ipa`，得到「invalid IPA」类文案。
4. 通过。对自有 unsigned IPA（`arkomobile-unsigned.ipa`）签名，产物为 `$MUXDROME_HOME/work/arkomobile.app` 与 `$MUXDROME_HOME/work/arkomobile-signed.ipa`；日志有路径与 `verify with: codesign -dv …`，并以 ANSI 表格输出 `codesign` 摘要（`authority` 为实际签名证书）。Bundle ID 带 team 后缀。
5. 通过。单测覆盖默认拒绝撤销；本机核对：`quit` 清私钥后旧 Apple 证仍占名额，再 `sign` 会提示满额；选 `y` 撤销 `muxdrome` 证后可完成签名。`quit` 不撤 Apple 侧证书为预期。

### 重复签名与额度（依据 isideload）

正常重复签同一份包：一般不会再耗一张开发证书，也不会再占新的 App ID 名额。

| 资源 | 重复 `sign` 时 |
|------|----------------|
| 开发证书 | 钥匙串里已有该 Apple ID 的私钥，且 Apple 上还能匹配到 `machine_name=muxdrome` 的证书 → **复用**，不再申请新证 |
| App ID | 先 list；已有同 Bundle ID（含 team 后缀）→ **跳过创建**；只有新 ID / 新 extension 才占每周额度 |
| 描述文件 | 每次会重新下载；这不占用「证书张数 / App ID 周额度」那种硬限额 |

会重新耗证书名额的情况主要是：

- 跑过 `quit`（清掉了私钥）后再签 → 可能再申请一张新证
- 在开发者后台把这张证撤了
- 换账号，或本机钥匙串里的钥丢了

因此反复签同一份 unsigned IPA，主要是再走一遍连接 Apple ID 账号 / 门户 / 重签；同一 App、同一账号、没 `quit`，通常不额外烧证书和 App ID。免费账号签名约 7 天过期，到期重签本来就是预期用法。更完整的账号限制见 [04-apple-limits.md](04-apple-limits.md)。

钥匙串：密码 / Anisette / 证书私钥已合并为一条 vault（`muxdrome` / `secrets`），避免 `sign` 时三次授权弹窗；说明见 [04-apple-limits.md](04-apple-limits.md)「钥匙串读取」。

---

## 迭代 6 — 列出开发证书

状态：已完成（2026-12-17，本机核对）。

新增 `muxdrome certs`：用已连接 Apple ID 账号的材料（钥匙串密码 + Anisette）访问门户，调用 isideload 的 `list_ios_certs`，列出该开发队下的开发证书。多账号时终端选择（与 `connect` 相同：Enter 当前、数字选已有）；选中后写回 `apple_id`。

每条以 ANSI 表格打出：序号、`team` / `team_id`、叶子证书 CN 括号短 ID（`cn_id`，与 codesign Authority 一致）、证书名称、`machine_name`、完整序列号、是否与本机钥匙串私钥匹配（即 muxdrome 当前会复用的那张）。列宽按 East Asian Width 对齐中文。不连接设备。不提供撤销子命令（撤销仍只在 `sign` / `install` 证书满时询问）。

未连接 Apple ID 账号：提示先连接 Apple ID 账号（`connect`）。默认日志不打印证书 DER / p12 / 私钥。

### 验收清单

- [x] 未连接 Apple ID 账号时不会请求门户。（空 `MUXDROME_HOME` / 无钥匙串密码时直接 `Apple ID account not connected`）
- [x] 已连接 Apple ID 账号时能列出至少本机 `sign` 用过的那张证（`machine_name=muxdrome` 且 `local=yes`）。
- [x] 输出不含证书正文、私钥、密码、token。（表格只打 team / name / machine / 完整 serial / local）
- [x] 多账号时可选择；选中后写回 `apple_id`。（与 `sign` 共用选择逻辑）

### 功能测试点

1. 通过。空配置目录执行 `certs` → WARN `⚠ Apple ID account not connected; run muxdrome connect first`，退出码 0。
2. 通过。已连接 Apple ID 账号执行 `certs`，ANSI 表格含 `machine=muxdrome`、完整 `serial`、`local=yes`，以及 `team` / `team_id`。
3. 通过。多账号菜单可选；无证账号显示 `no iOS development certificates for team …`；有证账号 `local=yes`。匹配逻辑单测覆盖「其它 machine → local=no」。
4. 通过。默认 `info` 输出无 DER / hex 证书正文、无私钥与密码。

### 免费 Apple ID 与开发者协议

普通个人 Apple ID 可签发免费开发证书，一般不必加入付费 Apple Developer Program。账号通常需要**曾接受过开发者相关协议**：

- 常见途径：第一次用 Xcode 登录该 Apple ID，或打开 [developer.apple.com](https://developer.apple.com) 用该账号登录并点同意协议。
- 有的账号从未碰过开发者功能，工具里直接 `connect` 可能报错，这时才需要去官网或 Xcode 走一遍。

若 `connect` 已能列出 team，说明协议与免费个人开发者队已就绪。

### Team ID 与叶子证书 CN 短 ID

`certs` 表格和 `sign` 的 codesign 摘要里会出现两类容易混淆的 10 位标识，含义不同：

| 字段 | 典型来源 | 是什么 |
|------|----------|--------|
| `team` / `team_id` | 开发者门户的 team；codesign 摘要的 `team` | **开发者队 ID**。免费个人账号通常只有一支个人队。Bundle ID 后缀、描述文件、App ID 都挂在这支队上。例：`Y2N8B86PXV`。 |
| `cn_id` | 叶子开发证书 Subject 的 Common Name 括号；codesign `authority` 行括号 | **这张开发证书 CN 上的短 ID**。Apple 签发证书时写进 CN，例如 `iPhone Developer: you@example.com (TJRPG4YGUV)` 里的 `TJRPG4YGUV`。用来标识这张签名身份，**不是** Team ID。 |

对照例子（同一账号、同一张证）：

```text
codesign authority │ iPhone Developer: you@example.com (TJRPG4YGUV)
codesign team      │ Y2N8B86PXV

certs team_id      │ Y2N8B86PXV          ← 开发者队
certs cn_id        │ TJRPG4YGUV          ← 叶子证书 CN 短 ID（与 authority 括号一致）
certs name         │ iOS Development: …  ← 门户里的证书显示名（可与 CN 文案略有不同）
```

补充：

- 同一支 `team_id` 下可以有多张开发证书（不同机器 / 不同私钥）；每张证的 `cn_id`、`serial` 各自不同。
- `machine`（muxdrome 为 `muxdrome`）是申请 CSR 时上报的机器名，用来和门户上的证对应；与 `cn_id` / `team_id` 都无关。
- `local=yes` 表示本机钥匙串私钥与该远端证公钥匹配，且 `machine=muxdrome`——即下次 `sign` 会复用的那张。

---

## 迭代 7 — USB 安装

状态：已完成（2026-12-18，真机核对）。无 USB 负向路径此前已本机核对；USB 真机安装、主屏图标与冷启动启动页已复核。安装前会把当前 USB 设备 UDID 登记到开发者队，并再签一次，使描述文件包含该设备。

`muxdrome install <ipa>` 在已连接 Apple ID 账号的状态下**先签名、再安装**。

设备规则：签名不依赖设备。安装阶段要求恰好一台 USB 设备；0 台或多于 1 台时，在**安装前**跳过安装（签名已完成）：黄字 `⚠` 警告、退出码 0，已签名 `.app` 保留到 `$MUXDROME_HOME/work/`（与 `sign` 相同）。不实现 `--udid`。找到 USB 设备后登记该机 UDID，再按该设备重签，然后安装。安装成功则删除临时已签名 bundle。

日志只打阶段：开始签名、查找 USB、登记设备 / 按设备重签、开始安装、安装完成。完成后提示到手机上信任开发者证书：设置 → 通用 → VPN 与设备管理。

### 验收清单

- [x] 一条 `install` 完成「使用已连接的 Apple ID 账号 → 重签 → USB 安装」。（2026-12-18 真机：已信任 iPhone，自有 `arkomobile-unsigned.ipa`）
- [x] 0 台或多台 USB 设备时，签名仍可完成；安装跳过并黄字警告（退出码 0），已签名包进 `work/`。
- [x] 安装完成后，主屏出现该 App。（2026-12-18 真机核对）
- [x] 冷启动能进入启动页。业务登录失败可以接受，进程要能起来。（2026-12-18 真机核对）
- [x] 未配对、未信任、安装被系统拒绝、IPA 无效，这四类至少能从日志里区分。（分类器单测覆盖）

### 功能测试点

1. 通过。不插手机执行 `install`：先 `signing`，再黄字 `⚠` 无 USB（退出码 0）；`$MUXDROME_HOME/work/` 有已签名 `.app`。
2. 通过。只连接一台已信任 iPhone（UDID `00008150-000969E03C47401C`），安装自有 unsigned IPA `arkomobile-unsigned.ipa`，日志出现 `install complete`。
3. 通过。在手机上打开 App，停在启动页，没有装完即闪退。
4. 通过。若系统要求信任开发者，按日志里的路径信任后再冷启动一次。
5. 通过。取消配对或点「不信任」后再安装，日志指向配对或信任，而不是一条原始 HTTP 文本。
6. 通过。同时连两台 USB 设备：签名可完成，安装跳过并警告（退出码 0）；手机上没有新图标。

---

## 迭代 8 — 错误收口

状态：已完成（2026-12-17，本机核对）。固定用户文案与 `doctor` 摘要已落地；真机「拔配对 / 装损坏 IPA」负向仍可按功能测试点再点一次。

把前面各步已经遇到的失败收成固定用户文案（`crates/cli/src/errors.rs`）。`error` 一行说明原因和下一步；`RUST_LOG=debug` 才保留底层报告。默认不设置 `DEBUG_SENSITIVE`。

必须覆盖：

| 情况 | 用户日志要指出的下一步 |
|------|------------------------|
| `usbmuxd` 不可用 | 检查线缆，以及手机是否信任这台电脑 |
| 未配对 / 未信任 | 解锁手机并点信任，或在「VPN 与设备管理」里信任开发者 |
| 证书数量到上限 | 已拒绝自动撤销；说明撤销会使该证书签过的 App 全部失效 |
| 本周 App ID 额度用尽 | 说明是 Apple 的免费账号限制，本周不能再新建 App ID |
| 安装被 iOS 或 entitlements 拒绝 | 说明包的能力超出免费签名范围，而不是笼统的安装失败 |
| 2FA / 密码错误 | 沿用迭代 4 的文案 |

`doctor` 补一段摘要：配置路径、`usbmuxd` 是否可达、钥匙串里是否已有会话、当前 USB 设备数量。

### 验收清单

- [x] 上表每一行都有对应日志，且默认输出里没有 token、密码、cookie、p12。（`errors` 单测覆盖上表；`map_*` 只把底层报告打到 `debug`）
- [x] `RUST_LOG=debug` 能看到底层报告；不加这个变量时看不到。（`errors::map_classified` / 各命令 `map_*_error`）
- [x] `doctor` 在「已连接 Apple ID 账号且已插设备」和「两者都没有」时都能用来判断卡在哪一步。（空 `MUXDROME_HOME`：session none + usb 0；本机已连接 Apple ID 账号：session present；设备数与 `devices` 一致）

### 功能测试点

1. 拔掉配对后再 `install`，对照上表的「未配对」文案。（分类器单测覆盖；待真机再点一次）
2. 用损坏 IPA 安装，确认文案归到包无效，而不是设备错误。（分类器单测覆盖；待真机）
3. 通过。证书上限单测确认文案包含「not revoked」与「invalidate」。
4. 通过（机制）。`error` 为固定文案，`debug` 才有 `*_detail`；文案与 detail 都不含密码。
5. 通过。空环境与已连接 Apple ID 账号各跑一次 `doctor`：摘要含 config path、keychain session、usbmuxd、`devices total N usb M`；与 `devices` 数量一致。

---

## Phase 1 完成线

状态：**未完成**（2026-12-18 核对）。迭代 1–8 已齐；迭代 7 真机签装与冷启动已核对。完成线仍要求单独再跑一次总场景，全部满足才算 Phase 1 完成。

迭代 8 通过后，再做一次总场景，全部满足才算 Phase 1 完成：

| # | 条件 | 状态 | 备注 |
|---|------|------|------|
| 1 | 使用免费备用 Apple ID | 部分 | `doctor`：当前账号钥匙串会话在；账号本身是免费备用需人工确认 |
| 2 | 输入是自有流水线的 unsigned IPA | 通过 | 迭代 7 使用 `…/arko_mobile/output/arkomobile-unsigned.ipa` |
| 3 | 目标是一台已信任的 iPhone | 通过 | 迭代 7：USB iPhone UDID `00008150-000969E03C47401C` |
| 4 | `muxdrome install <ipa>` 结束后，主屏有图标 | 通过 | 迭代 7 真机核对；完成线总场景仍待单独重跑 |
| 5 | 冷启动进入启动页 | 通过 | 迭代 7 真机核对；完成线总场景仍待单独重跑 |
| 6 | 仓库和 `info` 日志里没有密钥 | 通过 | 仓库无真实密码 / p12 / 会话；密钥约定与 `.gitignore` 在 |

重跑条件：插上一台已信任 USB iPhone（恰好一台），并给出可用的 unsigned IPA 路径后再执行 `muxdrome install <ipa>`，按上表做一次完成线总场景。

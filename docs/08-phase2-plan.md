# Phase 2 开发计划 — 实用增强

总验收（来自 [05-roadmap.md](05-roadmap.md)）：在 Phase 1 已能「签 + USB 装」的前提下，补齐日常侧载会用到的覆盖项、设备选择、进度、续签刷新、安全 debug 日志，以及（若满额询问仍不够）显式证书撤销。本阶段结束时，CLI 能在多台 USB 设备并存时指定目标、改 Bundle ID / 显示名、看到安装进度，并对已装 App 做一次 `refresh`。

路径约定：

- 业务只进 `muxdrome-core`；`cli` 只加参数解析和终端输出。GUI 本阶段不改功能，但 core API 要能被 Phase 3 直接复用（`--udid`、进度回调、`refresh`）。
- Phase 1 密钥与错误约定继续有效：密码 / Anisette / 证书私钥只进钥匙串；用户可见错误用固定文案；默认 `info` 不打 token、密码、cookie、p12。
- 安装目标仍只认 **USB**。`devices` 可以列出 `network`，但本阶段 `install` / `refresh` 不走 Wi‑Fi。Wi‑Fi 安装留在 Phase 3 迭代 8。
- [07-phase1-plan.md](07-phase1-plan.md) 写过「Wi‑Fi 安装留在 Phase 2」，以路线图和 [09-phase3-plan.md](09-phase3-plan.md) 为准：Wi‑Fi 不在本阶段。

每完成一个迭代就停下来，按该迭代的验收清单和验收指南核对，再进入下一步。

## 前置条件

| 条件 | 说明 |
|------|------|
| Phase 1 命令可用 | `sign` / `install` / `devices` / `certs` 已能跑通。完成线总场景可并行补跑，不阻塞本阶段文档与编码 |
| 真机验收 | 迭代 2 起需要至少一台已信任 USB iPhone 或 iPad。两台 USB 设备能做满 `--udid` 正向/负向则更好 |
| 共享库 | 签装逻辑已在 `crates/core`。不要在 GUI 里另写一套覆盖 / 选设备 / 刷新 |
| Phase 3 | GUI 签装可继续按「恰好一台 USB」推进；本阶段的 `--udid` / 进度落地后，GUI 再复用 |

## 本阶段不做

这些仍属 Phase 3 / 4 或明确延后：

- Wi‑Fi 安装（connection = `network` 的设备仍不能作为 `install` / `refresh` 目标）
- GUI 功能扩展（可选在文档里记「core 已提供的接口」，不在本阶段改窗口）
- dylib / framework 注入、去 extension、Apple Silicon 装 iOS App
- 自动撤销证书（满额仍询问；拒绝则失败）
- 后台 / 定时 refresh 守护（Phase 3 迭代 9；本阶段只做 CLI `refresh`）
- 把密码、token、GrandSlam 正文打进默认日志

## 建议测试环境

- macOS，本机 `usbmuxd` 可用。
- 一台已「信任此电脑」并打开开发者模式的 iPhone 或 iPad；`--udid` 双机用例需要第二台 USB 设备。
- 备用 Apple ID + 自有流水线 unsigned IPA（与 Phase 1 相同，例如 `arkomobile-unsigned.ipa`）。
- 负向测试用损坏 IPA、不存在的 UDID、非法 Bundle ID；不要用无权安装的包。
- `RUST_LOG=debug` 验收在本机终端完成；不要把 `DEBUG_SENSITIVE=1` 写进脚本或文档默认命令。

## 建议命令形态（实现时可微调拼写，语义保持）

```text
muxdrome sign    <ipa> [--bundle-id ID] [--name NAME] [--udid UDID]
muxdrome install <signed.ipa|signed.app> [--udid UDID]
muxdrome refresh [bundle-id] [--udid UDID]
muxdrome certs revoke <serial>          # 仅当迭代 6 判定需要独立命令
```

注：迭代 2 完成后已将签名与安装拆成独立两步——`sign` 负责连接 Apple ID、可选 `--udid` 登记设备并重签输出到 `work/`；`install` 纯本地校验已签名的 `.ipa`/`.app` 与 `ProvisionedDevices` 后经 USB 安装，未签名则提示先运行 `muxdrome sign`。

---

## 迭代 1 — `--bundle-id` / `--name` 覆盖

状态：已完成（2026-12-18，本机核对）。`sign` / `install` 接受 `--bundle-id` 与 `--name`；覆盖写进临时 IPA 副本后再交给现有签名路径。不传参数时 identifier 仍为 `com.anonymous.arko-mobile.Y2N8B86PXV`。`--name 'Muxdrome Test'` 只改显示名；`--bundle-id com.example.muxdrome.phase2` 后 identifier 为 `com.example.muxdrome.phase2.Y2N8B86PXV`。非法参数在连接 Apple ID 账号之前失败。无 USB 的 `install --name` 跳过安装，`work/` 里 `.app` 显示名已是覆盖值。

给 `sign` 和 `install` 增加可选覆盖。签名不依赖设备，本迭代可以在没有 USB 的情况下先做 `sign` 验收。

- `--bundle-id`：改主 App 的 `CFBundleIdentifier`（以及按现有规则跟主 ID 走的 extension）。随后仍按 Phase 1 规则追加 team 后缀（`{id}.{team_id}`）。非法 ID（空、含空格、明显不是反向 DNS）在请求 Apple 之前失败。
- `--name`：改主屏幕显示名。优先写 `CFBundleDisplayName`；若包里只有 `CFBundleName`，一并更新，保证图标下的名字与参数一致。空名字拒绝。
- 两个参数可单独或同时使用。不传则完全沿用 IPA 内原值。
- 改 Bundle ID 会按**新** ID 走门户（可能占用免费账号每周 App ID 额度）；只改 `--name` 不占新 App ID。日志要打出覆盖前后的 ID / 名字。
- `install` 若因无 USB 跳过安装，`work/` 里留下的已签名包必须已经带上本次覆盖。

### 验收清单

- [x] `sign --help` / `install --help` 能看到 `--bundle-id` 与 `--name`。
- [x] 不传新参数时，`sign` 产物的 Bundle ID / 显示名与 Phase 1 相同。
- [x] `sign --name` 后，`work/` 里 `.app` 的显示名与参数一致；Bundle ID 不变。
- [x] `sign --bundle-id` 后，`codesign -dv` 的 identifier 为 `{新ID}.{team_id}`（或与现有 team 后缀规则一致），且与未覆盖时的 identifier 不同。
- [x] 非法 `--bundle-id` / 空 `--name`：退出码非 0，日志指出是哪一项，不创建半成品覆盖包冒充成功。
- [x] 默认 `info` 日志与仓库仍无密码、token、p12。

### 验收指南

1. 通过。不带参数 `sign` 自有 `arkomobile-unsigned.ipa`：identifier `com.anonymous.arko-mobile.Y2N8B86PXV`，`CFBundleDisplayName` 为 `arko_mobile`。
2. 通过。`sign --name 'Muxdrome Test'` 后 `CFBundleDisplayName` / `CFBundleName` 均为 `Muxdrome Test`，identifier 不变。日志有 `name override: arko_mobile → Muxdrome Test`。
3. 通过。`sign --bundle-id com.example.muxdrome.phase2` 后 identifier 为 `com.example.muxdrome.phase2.Y2N8B86PXV`。日志有 `bundle_id override: com.anonymous.arko-mobile → com.example.muxdrome.phase2`。
4. 通过。`--bundle-id 'not a bundle id'` 与空 / 空白 `--name` 退出码 1，文案分别点名 `--bundle-id` / `--name`；未再写 `work/`。
5. 通过。当时仅有 network iPad、无 USB：`install --name 'Muxdrome Test'` 签名完成并黄字跳过安装；`work/arkomobile.app` 显示名为 `Muxdrome Test`。

---

## 迭代 2 — `--udid` 指定 USB 设备

状态：已完成（2026-12-18，本机与真机核对）。`install --udid` 已接入。不传 `--udid` 且只插一台 USB 时安装成功；两台 USB 并存且不传 `--udid` 时仍跳过安装；两台设备同时可见时 `install --udid <其中一台 USB>` 只装到目标机。`--udid` 指向仅 `network` 的设备不安装并提示改插 USB；不存在的 UDID 提示核对 `devices`；非法 UDID 在请求设备之前失败。选设备失败时签名已完成，`work/` 保留已签名包。

Phase 1 的 `install` 在 0 台或多于 1 台 USB 时跳过安装。本迭代允许用 `--udid` 点名一台 **USB** 设备。

规则写死如下：

| 调用 | 行为 |
|------|------|
| 不传 `--udid` | 与 Phase 1 相同：恰好一台 USB 才安装；0 台或多台则签名后黄字跳过（退出码 0），已签名包进 `work/` |
| `--udid` 对应一台当前为 USB 的设备 | 登记该 UDID、按该设备重签、安装。旁边可以同时有其他 USB / network 设备 |
| `--udid` 只以 `network` 出现 | 不安装。日志说明本阶段只装 USB，并提示改插数据线。已签名包进 `work/` |
| `--udid` 当前看不见 | 不安装。日志说明找不到该 UDID，并提示先跑 `devices` |
| `--udid` 格式明显非法 | 请求设备之前失败 |

不传 `--udid` 时不得静默改成「自动选第一台」。`devices` 表格继续列出 USB 与 network，本迭代不改列表语义。

### 验收清单

- [x] 不传 `--udid`、只插一台 USB：安装成功，与 Phase 1 相同。
- [x] 不传 `--udid`、两台 USB：仍跳过安装，文案仍要求只留一台（或提示改用 `--udid`，但不得偷偷装其中一台）。
- [x] 两台设备同时可见时，`install --udid <其中一台 USB>` 只装到该机；另一台主屏无新图标。
- [x] `--udid` 指向仅 `network` 的设备：不安装，文案提到 USB，不出现「no USB」这种让人以为完全没设备的歧义（可同时说明当前是 network）。
- [x] `--udid` 不存在：不安装，提示核对 `devices`。
- [x] 签名仍先于选设备；选设备失败时 `work/` 保留已签名包。

### 验收指南

1. 通过。只留一台 USB，不传 `--udid` 跑 `install`，安装成功，与 Phase 1 相同。
2. 通过。两台 USB 并存，不传 `--udid` 跑 `install`，跳过安装并提示只留一台或改用 `--udid`，未偷偷装其中一台。
3. 通过。两台设备同时可见时，`install --udid <其中一台 USB>` 只装到目标机，另一台主屏无新图标。
4. 通过。`install --udid 00008120-00066CE114380032` 与 `install --udid 00008150-000969E03C47401C` 均签名后跳过；文案为 `connected over network; this phase installs over USB only`，未出现 `no USB`。
5. 通过。`install --udid not-a-device` 退出码 1，主消息点名 `--udid`；`install --udid 00000000-0000000000000000` 签名后跳过，提示 `run muxdrome devices`。

---

## 迭代 3 — 安装进度输出

状态：已完成（2026-12-19，本机与真机核对）。core 新增 `progress` 模块：`ProgressCallback` 回调、`SignStage` / `InstallStage` 阶段和 `PercentThrottle`（单调不减、每涨约 10% 一行、只在 `install_app` 成功后补到 100%）。CLI 每个事件写一行 `info` 日志，GUI 后续可直接复用同一回调。`sign` 依次输出 `sign: connecting Apple ID account` → 可选 `registering device` → `development certificate ready` → `App IDs configured` → `provisioning profiles acquired` → `app bundle prepared` → `code signing` → `packing signed IPA` → `signed`。`install` 输出 `install: checking signed package` → `install: selecting USB device` → `install progress N% (uploading|installing)`（0–70 上传，70–100 安装）→ `install complete`。两步拆分后 `install` 不再签名，所以「无 USB 跳过」变成选设备失败退出 1，停在 `selecting USB device`，不打任何百分比；未签名包停在 `checking signed package`。

`isideload` 的 `sign_app` / `install_app` 已有进度回调，迭代前 CLI 传入 `None` / 空闭包。本迭代把进度接到 core，再打到 CLI。

- 签名阶段至少有阶段进度（开始、门户、codesign 一类可区分的节点即可；不必假装每个节点都有精确百分比）。
- 安装阶段输出 0–100 的百分比。间隔要可读：例如每增加约 10% 或阶段变化才打一行，避免刷屏。
- core 提供回调（或等价进度流），CLI 写日志；GUI 本阶段不接，但不要把进度只写死在 `cli` 的 `println`。
- 非 TTY / 重定向时仍输出阶段与百分比，不依赖动画进度条。
- 失败时停在当时进度，随后仍走 Phase 1 固定错误文案。

### 验收清单

- [x] 成功 `install` 的默认 `info` 日志里能看到安装百分比，且最终有完成语义（`install complete` 或同等句子）。
- [x] 进度行不含 token、密码、cookie、p12。
- [x] 无 USB 跳过安装时，可以有签名阶段日志，但不得打出虚假的安装 100%。
- [x] 把 stdout/stderr 重定向到文件后，仍能看到阶段或百分比，命令不挂起。
- [x] `cargo test` 覆盖「百分比单调不减 / 完成时到 100」一类纯函数或回调记录（真机进度允许抖动，单测用假回调即可）。

### 验收指南

1. 通过。两步流程下先 `sign` 输出签名阶段，再 `install --udid <USB iPhone>` 依次出现检查包、选设备、`0%`…`100%`，最后 `install complete`。
2. 通过。`sign` / `install` 输出重定向到临时文件，进度行齐全，无 token、密码、cookie、p12；命令正常退出。
3. 通过。目标设备仅 `network`（无 USB）时 `install` 停在 `selecting USB device` 并退出 1，没有任何安装百分比。
4. 可选：安装中途拔线，确认失败文案仍是 Phase 1 分类，而不是卡在某个百分比不再退出。

---

## 迭代 4 — 脱敏 debug 日志

状态：已完成（2026-12-19，本机核对）。`third_party/isideload/src/auth/grandslam.rs` 的 `format_as_curl` 在未显式开启 `DEBUG_SENSITIVE=1` 时同时对敏感 HTTP header（`authorization`、`cookie`、`x-apple-i-md*`、`*token*` 等）和请求体做 `<redacted>` 脱敏，并补充单元测试；移除 `Makefile` `help` 中的 `DEBUG_SENSITIVE=1` 示例；在 `README.md` 补充日志级别与 `DEBUG_SENSITIVE`「不要默认打开」说明。

默认 `info` 已要求不打密钥。本迭代收口 `RUST_LOG=debug`：排障时可以多看阶段和底层分类，但默认仍脱敏。

- `debug` 可以出现：HTTP 状态、plist 键名、设备 UDID、错误分类、重试次数。
- `debug` 默认仍打码：密码、Apple 会话 token、cookie、Anisette 机器材料、p12 / 私钥、GrandSlam / SRP 请求体。沿用 isideload 的 `<redacted>`；muxdrome 自己的 `debug` 行不得把这些重新打印出来。
- 只有显式 `DEBUG_SENSITIVE=1` 才允许库输出敏感正文。该开关只用于本机短时排障；文档、Makefile、默认 `make run-cli` 都不得打开它。
- GUI / 将来的守护若复用同一 logger 约定，本迭代至少保证 CLI 默认与 `RUST_LOG=debug` 两条路径。

### 验收清单

- [x] 默认 `info`：`connect` / `sign` / `install` 日志无密码、token、cookie、p12 正文。
- [x] `RUST_LOG=debug` 且不设 `DEBUG_SENSITIVE`：能看到比 `info` 更多的阶段或底层分类，但仍无上述秘密；GrandSlam 体保持 redacted。
- [x] 文档写明 `DEBUG_SENSITIVE` 的用途与「不要默认打开」。
- [x] 仓库、示例配置、Makefile 默认目标都不设置 `DEBUG_SENSITIVE`。

### 验收指南

1. 通过。默认 `info` 级别跑坏 IPA `sign`（复用钥匙串会话）：`AppleAccount::login` 中 `password=<redacted>`，无密码、`<xml` 请求体或 PEM 头。
2. 通过。`RUST_LOG=debug` 且不设 `DEBUG_SENSITIVE` 跑坏 IPA `sign`：出现 `DEBUG` 阶段日志，GrandSlam 请求体为 `<redacted; set DEBUG_SENSITIVE=1 to include body>`，无敏感正文；`cargo test -p isideload grandslam::tests` 覆盖敏感 header 与请求体脱敏。
3. 通过。`make help` 与 `README.md` 示例均不含 `DEBUG_SENSITIVE=1`；`README.md` 已说明用途与「不要默认打开」。
4. 通过。全仓检索 `crates/` 下所有 `log::` 调用，无将 password / token / cookie / p12 打进日志的代码。

---

## 迭代 5 — `muxdrome refresh`

状态：已完成（2026-12-19，本机与 USB 真机核对）。core 新增 `refresh` 模块，CLI 新增 `refresh --list [--udid <UDID>]` 与 `refresh <bundle-id> --ipa <path> [--udid <UDID>]`。由于 iOS 无法经 USB 可靠导回已安装 App 的完整 `.app` 包，`refresh <bundle-id> --ipa <path>` 校验目标 App 已安装在选定 USB 设备且与 `--ipa` 的 `CFBundleIdentifier` 一致后，重新签名并覆盖安装；`isideload` 同步修复了已带 `.{team_id}` 后缀时重复追加后缀的问题。

免费签名大约 7 天过期，见 [04-apple-limits.md](04-apple-limits.md) 与 [06-unsigned-ipa-pipeline.md](06-unsigned-ipa-pipeline.md)。本迭代提供 CLI 刷新，不做到期自动守护。

- `muxdrome refresh`：在选定 USB 设备上列出用户 App（至少 bundle id、显示名；能读到版本更好）。只列设备，不重签。
- `muxdrome refresh <bundle-id>`：重签并重装该 App，使描述文件 / 证书重新起算。
- 选设备规则与迭代 2 相同：不传 `--udid` 时恰好一台 USB；传了则点名该 USB 设备。network-only 不刷新。
- 重签材料优先从设备上已装的 App 取回再签；若当前库做不到可靠取回，允许退化为 `refresh <bundle-id> --ipa <path>`，但必须在本迭代文档和 `--help` 写明，且 bundle id 仍要和包一致。
- 未连接 Apple ID 账号、证书满额、App ID / 安装拒绝：复用 Phase 1 文案与询问，不新发明一套。
- 刷新成功后提示与 `install` 相同的信任路径（若系统仍要求）。

### 验收清单

- [x] 一台 USB 上 `refresh` 能列出至少刚装上的那个 App 的 bundle id。
- [x] `refresh <bundle-id>` 成功后，该 App 仍能冷启动进启动页。
- [x] 设备上没有该 bundle id：失败文案指出未安装，不误装成另一个 App。
- [x] 无 USB / 多 USB 且未传 `--udid`：不刷新，提示与 `install` 选设备规则一致。
- [x] `--udid` 可在两台 USB 中只刷新点名的那一台。
- [x] 默认日志无密钥。

### 验收指南

1. 通过。`refresh --help` 与列表输出均标明使用列表中的 `BUNDLE ID`（带 team 后缀，如 `com.anonymous.arko-mobile.ZA4H8Z97BV`）。
2. 通过。USB iPhone 上 `muxdrome refresh --list` 列出 35 个用户 App，含 `com.anonymous.arko-mobile.ZA4H8Z97BV  Arko Mobile4  1.0.0`。
3. 通过。真机执行 `refresh <bundle-id> --ipa <path>` 重签覆盖安装后，App 冷启动正常进入启动页。
4. 通过。`muxdrome refresh com.example.does.not.exist` 失败并提示 `app com.example.does.not.exist is not installed on device ...`。
5. 通过。`muxdrome refresh --udid 00008120-00066CE114380032`（仅 network iPad）拒绝刷新并提示 `connected over network; this phase installs over USB only`。

#### 流程与签名说明

- **列出已安装 App**：必须显式传入 `--list`（如 `muxdrome refresh --list [--udid <UDID>]`），仅查询设备，不重签；不传 `--list` 且不传 `<bundle-id>` 会直接报参数错误。
- **执行流程**（`muxdrome refresh <bundle-id> --ipa <path> [--udid <UDID>]`）：
  1. 按 `--udid`（或唯一 USB 设备）查询设备上已安装的用户 App，校验目标 `<bundle-id>` 已安装，防止误装成其他 App。
  2. 校验必传的 `--ipa <path>` 存在且其 `CFBundleIdentifier` 与目标 Bundle ID 匹配（不再默认扫描 `$MUXDROME_HOME/work/`）。
  3. **重新签名**：连接 Apple ID、登记设备 UDID、获取最新开发证书与描述文件（7 天有效期重新起算），重签并输出到 `work/`。
  4. **USB 覆盖安装**：将新签好的 IPA 安装回该设备（覆盖原 App，保留数据）。
- **未签名与已签名 IPA 的处理**：
  - 传入**未签名 IPA** 时会自动签名并安装（`CFBundleIdentifier` 校验兼容不含 `.TEAM_ID` 后缀的基础 ID）。
  - 传入**已签名 IPA** 时仍会重新签名（不会重复追加 `.TEAM_ID` 后缀），以确保描述文件与有效期真正刷新。
  - 若不想重签、只需直接覆盖安装已有签名包，改用 `muxdrome install <signed.ipa> --udid <UDID>`。

---

## 迭代 6 — 证书撤销命令（先判定，再决定做不做）

状态：已完成（2026-12-19，本机核对）。判定为**不需要独立撤销命令**，不新增 `certs revoke`；`certs` 保持只读，证书撤销仍只出现在 `sign` 满额询问里。判定记录见下方「判定记录」。

路线图把本项标成「若需要」。Phase 1 已在 `sign` / `install` 证书满额时询问，拒绝则失败；`certs` 只读。本迭代先做书面判定，再决定是否加命令。

判定要回答：

1. 日常是否必须在**未满额**时主动撤掉某张证（例如 `quit` 后旧证仍占坑）？
2. 满额询问是否已经能选 serial 并撤销？
3. 若加命令，误撤的代价是否已有足够确认步骤？

若判定「满额询问已够用」：本迭代交付判定记录（写在本文件状态行或短附录），不新增子命令，路线图该项勾成「不需要独立命令」。

若判定「需要」：新增显式撤销，建议 `muxdrome certs revoke <serial>`。

- 先 `certs` 能看到的 serial 才能撤；未知 serial 失败。
- 撤销前必须确认，并说明：用该证签过的 App 会立即无法打开。
- 默认拒绝；空输入 / `n` 不调用 Apple 撤销接口。
- 不自动撤销，不提供 `--yes` 作为默认文档路径（若实现静默开关，默认关闭且验收不依赖它）。
- 撤销后再次 `certs`：该 serial 消失或明确标为已撤销；本机 `local=yes` 那张若被撤，下次 `sign` 应重新申请或给出可读失败，而不是继续拿已撤证书去签。

### 判定记录

1. **日常是否必须在未满额时主动撤证？不需要。** 名额只在申请新证时才有意义，而 isideload 只在门户返回 7460（证书满额）时才进入撤销路径。`quit` 清掉本机私钥后旧证仍占名额，这种情况 Phase 1 已核对过：下次 `sign` 按 `machine_name` + 公钥找不到可复用证书，申请新证时触发满额询问，选中旧的 `muxdrome` 证撤销后签名成功。未满额时提前撤证，只会让用该证签过的 App 更早失效，没有收益。
2. **满额询问是否已能选 serial 撤销？能。** `sign` 使用 `MaxCertsBehavior::Prompt`。`max_certs_prompt` 列出每张证书的序号、名称与 `machine_name`，说明撤销会使已签 App 失效；先问 `Revoke a certificate? [y/N]`，再按逗号分隔的序号选证，由 `serials_for_selection` 映射到 serial 后才调用 `revoke_development_cert`。需要核对 serial / `local` 时，先跑只读的 `certs` 看完整表格。撤掉本机 `local=yes` 那张后，下次 `sign` 的 `find_matching` 匹配不到，会重新申请新证，不会继续用已撤证书签名。
3. **独立命令的误撤代价是否可控？不加更安全。** 撤证会让所有用该证签过的 App 立即打不开（[04-apple-limits.md](04-apple-limits.md)）。满额询问有两道确认（默认 `N`，回车取消），并且只在确实需要名额时出现。独立 `certs revoke` 会多出一条随时可触发的破坏性路径，却解决不了满额询问之外的实际问题。Phase 3 GUI 也只需复用满额询问（[09-phase3-plan.md](09-phase3-plan.md)），不依赖撤销管理台。

结论：不新增撤销子命令；路线图该项勾为「不需要独立命令」。如果将来出现「未满额也要清理」的真实场景（例如多台 Mac 共用一个 Apple ID 想主动腾名额），再按本节上文的 `certs revoke <serial>` 约束重新评估。

### 验收清单

- [x] 本文件或附录有判定结论：做独立命令，或不做及理由。
- [x] 若不做：`certs` / 满额询问行为与 Phase 1 一致，无新的撤销子命令。
- [x] 若做：未确认不会发撤销请求；确认后 `certs` 列表变化符合上文。（不做，不适用）
- [x] 若做：默认日志无证书 DER / 私钥 / 密码。（不做，不适用；满额询问只打序号、名称、`machine_name` 与撤销数量）
- [x] 无论做不做：仍然禁止自动撤销。

### 验收指南

1. 通过。判定三段答案见上方「判定记录」。
2. 通过。`muxdrome certs --help` 只有 `-h`；`muxdrome certs revoke 123` 报 `unexpected argument 'revoke'`。`crates/` 只使用 `MaxCertsBehavior::Prompt`，无 `MaxCertsBehavior::Revoke`；`cargo test -p muxdrome-core` 中默认拒绝撤销 / 序号映射 serial 相关单测通过。满额真机路径沿用 Phase 1 迭代 5 的核对（`quit` 后再 `sign` → 询问 → `y` 撤销 → 签名成功）。
3. 不适用（未做独立命令）。
4. 不适用（未做独立命令）。
5. 通过。满额询问与 `certs` 输出不含证书 DER、p12 或私钥块。

#### 证书使用额度说明

- **额度含义**：证书使用额度指同一个 team 下可同时存在的开发证书**签发张数**上限，不是设备安装次数上限。
  - 重复 `sign` 时，只要本机钥匙串私钥与门户上的证书匹配就会复用，不再占用新名额。
  - `install` 往同一台设备安装多少次都不耗证书额度；免费账号在设备上受限的是**同时侧载的 App 数**（约 3 个）。
  - 其他分开计算的额度：已注册设备数（`sign --udid` 登记新设备时占用）、App ID 周额度（新 Bundle ID / extension 时占用，见 [04-apple-limits.md](04-apple-limits.md)）、以及免费签名约 7 天的有效期。
- **如何查看**：muxdrome 无直接显示「已用 / 上限」的命令（当前接口不返回上限值），可按以下方式间接查看：
  - 运行只读的 `muxdrome certs`，列表行数即当前已占用的开发证书张数，`local=yes` 表示本机正在复用的那张。
  - 同一个 team 下可同时存在的开发证书签发张数上限查不到：isideload 的开发者接口没有返回配额字段，只有 `sign` 申请新证书且门户返回 7460 时，才能得知已经满额（此时进入满额询问）。

#### 按编号撤销已签发证书（`muxdrome certs --revoke`）与验收指导

后续按实际使用需要补充了 `muxdrome certs --revoke`，先列出当前账号下的所有 iOS 开发证书，再让用户按编号选择要撤销的证书（仍遵守「默认拒绝、无自动撤销、不打私钥/DER」约束）：

- **怎么用**：运行 `muxdrome certs --revoke`，先展示完整带编号（`#`）的证书表格，再提示输入要撤销的编号（逗号分隔如 `1,2`，或输入 `all`，直接回车取消）；选定后再二次确认 `Revoke <N> selected development certificate(s) for <apple_id>? [y/N]`（默认拒绝），确认后逐张调用 `revokeDevelopmentCert`；仅当被撤销的证书包含本机 `local=yes` 那张时，同步清理钥匙串中对应的失效私钥。
- **撤销的后果**：
  - 用被撤证书签过的所有 App 会**立即无法启动**（含手机上已安装的 App）；撤销不可逆。
  - 不影响 Apple 账号本身，也不影响其他未撤销的证书。
- **撤销后能否重新签发**：
  - **可以**。撤销会释放证书名额；下次运行 `muxdrome sign` 时，门户里找不到可匹配的旧证，会自动申请新证并完成签名（旧包不会自动恢复，需重新 `sign` 并 `install`）。
- **撤销后 `codesign summary` 里的 `devices` 还会显示吗**：
  - **会**。`devices` 读取的是签名包本地的 `embedded.mobileprovision`，不查 Apple 门户，因此旧包仍会显示原 UDID，但包本身已失效；判断包是否仍可用要看 `authority` 对应的证书是否有效，而不是看 `devices`。
  - 设备登记属于**开发团队级别**，不是按证书登记的；撤销证书不会把设备从团队里移除，重新 `sign` 后新描述文件里仍会包含原已登记的 UDID。
- **验收要点**：
  1. `muxdrome certs --revoke` → 选编号时直接回车，或二次确认时输入 `n`/回车 → 打印 cancelled，不调用 Apple 撤销接口，再跑 `muxdrome certs` 证书仍在。
  2. 选中指定编号（如 `1`）并确认 `y` → 仅撤销对应证书（日志仅含序号与 serial，无 DER / 私钥 / 密码），未选中的证书保留；再跑 `muxdrome certs` 核对列表变化。
  3. 撤销本机 `local=yes` 证书后重新 `muxdrome sign <ipa>` → 自动申请新证书并签名成功，`codesign summary` 中 `devices` 仍包含团队已登记的 UDID。

---

## Phase 2 完成线

全部满足才算 Phase 2 完成：

| # | 条件 | 说明 |
|---|------|------|
| 1 | 覆盖 | `sign` / `install` 支持 `--bundle-id` 与 `--name`；不传参时与 Phase 1 相同 |
| 2 | 选设备 | 不传 `--udid` 时仍要求恰好一台 USB；传入后可在多台并存时只装点名的 USB 设备 |
| 3 | 进度 | 成功安装的默认日志能看到安装进度，且无密钥 |
| 4 | 刷新 | `refresh` 能列出目标 App，并对已装 bundle id 完成一次重签重装，冷启动进启动页 |
| 5 | debug 脱敏 | `RUST_LOG=debug` 默认仍不泄漏密码 / token / 请求体 |
| 6 | 撤销 | 迭代 6 有判定；若做了命令，则确认后可撤可查，且无自动撤销 |
| 7 | 边界 | Wi‑Fi 设备仍不能被 `install` / `refresh` 装上；仓库与默认日志无密钥 |

状态：已完成（2026-12-19，全部验收通过）。

### 完成线验收指南

1. 准备免费备用 Apple ID、自有 unsigned IPA、至少一台已信任 USB 设备。
2. `devices` 记下 USB UDID。执行一次不带新参数的 `install`，确认仍能装上（回归 Phase 1）。
3. `sign --name` 与 `sign --bundle-id` 各一次，按迭代 1 核对产物。
4. 若有第二台设备：不传 `--udid` 应跳过；`--udid` 只装一台。
5. 再 `install` 一次，确认进度日志。然后 `refresh` 列表 + `refresh <bundle-id>`，冷启动。
6. `RUST_LOG=debug` 跑一次 `sign`，按迭代 4 搜索秘密。
7. 按迭代 6 结论核撤销项。
8. 设备仅 `network` 可见时再 `install`：仍不安装。
9. 仓库搜索无真实密码 / p12 / 会话。

---

## 与 Phase 3 的衔接

| 本阶段产出 | Phase 3 怎么用 |
|------------|----------------|
| `--udid` / 选设备 API | GUI 安装目标下拉框；Wi‑Fi 迭代沿用「点名 UDID」，只是把可选连接类型扩到 `network` |
| 进度回调 | GUI 进度条 |
| `refresh` | 迭代 9 守护的真正重签入口 |
| 脱敏 debug | GUI / 守护共用同一套 logger 约定 |
| 证书撤销判定 | 满额询问可继续复用；独立命令不是 GUI 管理台的前置 |

建议顺序：先做迭代 1（不依赖 USB），再做 2–3（真机），4 可与 2–3 交错，5 依赖 2，6 放最后以免过早做破坏性撤销。

# GUI 设计与用户体验

日期：2026-12-19  
状态：设计稿 v0.19，已确认。输入框与上方说明文字的间距为 2px，标签相对输入框左边框内缩 2px。Suggested 与下方列表使用同一间距。代码已同步。
范围：正式 GUI 的窗口、信息架构和点击路径。不改 CLI。  
选型仍以 [10-gui-tech-choice.md](10-gui-tech-choice.md) 为准：默认 **gpui-kit**，构建可选 iced。业务仍只走 `muxdrome-core`。

本文件是 GUI 观感与操作的单一记录处。Phase 3 计划见 [09-phase3-plan.md](09-phase3-plan.md) 迭代 10。可交互对照稿：[assets/gui-ux/mockups.html](assets/gui-ux/mockups.html)。

用户提供的参考图是紧凑工具窗，不是要复刻 VPN 产品：

![参考：紧凑工具窗与登录页](assets/gui-ux/reference-astrill.png)

设备下拉取这张的两行信息：第一行小字写 `名字：型号 · 连接类型`，第二行写 UDID。正式下拉两行都不换行；有超长项时窗口加宽。

![参考：设备列表两行排版](assets/gui-ux/reference-device-list.png)

## 已确认的交互

| # | 决定 | 含义 |
|---|------|------|
| 1 | ON / OFF 开关只控制账号 | ON = 当前 Apple ID 钥匙串会话存在。点 OFF 进入登录。点 ON 先确认再断开。开关不表示 App 是否已装上设备 |
| 2 | 先选包，再按能否装到当前设备操作 | 拖入或点选 `.ipa` 后显示大小和状态。不能直接装到当前设备时显示 **Sign**；已签名且描述文件含当前设备时显示 **Install**。多设备未选时仍可 Sign；Install 必须先选定一台 |
| 3 | Sign 带上当前设备 | 已选定设备时，Sign 传入该 UDID，对齐 CLI `sign --udid`。未选定时 Sign 不传 UDID |
| 4 | 自定义标题栏 | 关闭系统标题栏和红绿灯。左上汉堡打开 `muxdrome doctor` 摘要，中间是 `muxdrome`，右上 `×` 关闭窗口 |
| 5 | 设备列表是下拉 | 同一 UDID 合成一行。最多显示 10 项；10 项及以下不显示纵向滚动条。超过 10 项时显示 10 项并纵向滚动。下拉可以超出窗口高度。窗口高度保持 300。有超长项时窗口加宽。收起下拉后宽度回到 240 |
| 6 | 列表项两行且不换行 | 每项左侧有设备类型图标。第一行 `名字：型号 · 连接类型`，第二行完整 UDID。两行都不换行 |
| 7 | LOGIN 沉底 | 登录页的 LOGIN 按钮固定在窗口底部 |
| 8 | 签名 / 安装各有进度 | 签名显示 `SignStage` 文案和进行中动画，不写数字百分比。安装跟 `InstallStage` 与百分比。进行中禁用开关、设备下拉和换包。Cancel 中止当前任务，并回到当前包预览 |
| 9 | 空态主屏默认 240×300，内容页可增高 | 预览默认 240×305；签名失败时按完整错误文案的换行高度增高。进度、成功、失败、登录、2FA、2FA Need another way、满证、密码被拒提示用 240×340。Anisette 和 2FA 换方式展开用 240×400。证书和设置用 360×420。下拉可以超出窗口高度。有超长下拉项时窗口加宽，收起后回到 240。菜单仍不撑大空态主屏 |
| 10 | 密码只进钥匙串 | 登录页不放 Remember password。Start automatically 留给后续 launchd 守护 |
| 11 | 满证按钮沉底 | 满证页的 Revoke selected / Refuse 固定在窗口底部 |
| 12 | 登录向导 Back 沉底 | 登录、Anisette 页的 Back 与主按钮同一行，Back 在左 |
| 13 | 2FA 三按钮沉底 | 2FA 页的 Submit / Resend / Cancel 固定在窗口底部同一行 |
| 14 | 补齐缺口状态 | 登录失败、2FA 换方式、无设备、多设备未选、usbmuxd 不可达、签名失败、设置保存与切换账号都有对照图 |
| 15 | 2FA 换方式只在需要时展开 | 默认 2FA 页只保留 Submit / Resend / Cancel。Resend 后仍收不到码时，出现 `Need another way`；点开后才展开换方式 |
| 16 | Sign 时钥匙串密码被拒 | 先显示提示页，再进入登录。提示页 Back 回到当前包预览 |
| 17 | 恰好一台设备时自动选定 | 对齐 CLI：恰好一台 USB 就用它；没有 USB 时，恰好一台网络设备也可以。多设备仍须用户选定 |
| 18 | 断开账号清掉当前包 | 确认断开后回到 OFF 空态，当前 IPA 预览一并清掉 |
| 19 | Sign 时缺少 Anisette URL | 进入现有 Anisette 页。Continue 后回到当前包预览，再点 Sign |

## 设计稿

总览：

![muxdrome GUI 设计稿总览](assets/gui-ux/overview.png)

| 屏幕 | 图 |
|------|----|
| 第一次启动 | ![第一次启动](assets/gui-ux/launch.png) |
| 登录 | ![登录](assets/gui-ux/login.png) |
| 登录中 | ![登录中](assets/gui-ux/login-busy.png) |
| 登录失败 | ![登录失败](assets/gui-ux/login-error.png) |
| Anisette | ![Anisette](assets/gui-ux/anisette.png) |
| Anisette 不可用 | ![Anisette 不可用](assets/gui-ux/anisette-error.png) |
| 2FA | ![2FA](assets/gui-ux/twofa.png) |
| 2FA 验证码错误 | ![2FA 错误](assets/gui-ux/twofa-error.png) |
| 2FA 仍收不到码 | ![2FA Need another way](assets/gui-ux/twofa-need.png) |
| 2FA 换方式 | ![2FA 换方式](assets/gui-ux/twofa-sms.png) |
| 已断开主屏 | ![OFF](assets/gui-ux/off.png) |
| 已连接主屏 | ![主屏](assets/gui-ux/home.png) |
| 已连接，无设备 | ![无设备](assets/gui-ux/home-nodevice.png) |
| 多设备未选定 | ![待选设备](assets/gui-ux/home-pick.png) |
| 非 IPA | ![非 IPA](assets/gui-ux/drop-reject.png) |
| usbmuxd 不可达 | ![usbmuxd](assets/gui-ux/usbmuxd.png) |
| 断开确认 | ![断开确认](assets/gui-ux/confirm.png) |
| 设备下拉 | ![设备下拉](assets/gui-ux/dropdown.png) |
| 设备下拉，超长项 | ![超长下拉](assets/gui-ux/dropdown-long.png) |
| 设备下拉，超过 10 项 | ![下拉滚动](assets/gui-ux/dropdown-scroll.png) |
| 未签名 IPA | ![未签名](assets/gui-ux/unsigned.png) |
| 需按当前设备重签 | ![需重签](assets/gui-ux/resign.png) |
| 签名中 | ![签名中](assets/gui-ux/signing.png) |
| 满证询问 | ![满证](assets/gui-ux/certs-limit.png) |
| 已可安装 | ![已签名](assets/gui-ux/signed.png) |
| 已签名但无设备 | ![无设备不能安装](assets/gui-ux/signed-nodevice.png) |
| 多设备未选，未签名 | ![未选仍可 Sign](assets/gui-ux/sign-pick.png) |
| 多设备未选，已签名 | ![未选不能 Install](assets/gui-ux/signed-pick.png) |
| 安装中 | ![安装中](assets/gui-ux/installing.png) |
| 安装成功 | ![成功](assets/gui-ux/success.png) |
| 安装失败 | ![失败](assets/gui-ux/error.png) |
| 签名时密码被拒 | ![密码被拒](assets/gui-ux/password-rejected.png) |
| 签名失败 | ![签名失败](assets/gui-ux/sign-error.png) |
| doctor 菜单 | ![doctor 菜单](assets/gui-ux/doctor.png) |
| 证书 | ![证书](assets/gui-ux/certs.png) |
| 证书，未连接账号 | ![证书未连接](assets/gui-ux/certs-offline.png) |
| 设置 | ![设置](assets/gui-ux/settings.png) |

本地打开对照稿：

```bash
open docs/assets/gui-ux/mockups.html
```

单屏：`mockups.html?s=launch`，以及 `home` / `home-nodevice` / `home-pick` / `drop-reject` / `usbmuxd` / `accounts` / `login` / `login-busy` / `login-error` / `anisette` / `anisette-error` / `twofa` / `twofa-error` / `twofa-need` / `twofa-sms` / `off` / `confirm` / `dropdown` / `dropdown-long` / `dropdown-scroll` / `unsigned` / `resign` / `signing` / `certs-limit` / `signed` / `signed-nodevice` / `sign-pick` / `signed-pick` / `installing` / `success` / `error` / `password-rejected` / `sign-error` / `doctor` / `certs` / `certs-offline` / `settings`。

## 窗口

- 第一次启动、空态主屏、OFF、doctor 菜单、断开确认：**240×300**。下拉打开时高度仍是 300；没有超长项时宽度仍是 240，有超长项时加宽到能放下最长一行。收起下拉后，宽度回到 240。
- 登录、登录中、登录失败、2FA、2FA 验证码错误、2FA Need another way、满证、进度、成功、失败、密码被拒提示：**240×340**。IPA 预览默认 **240×305**；签名失败时按错误文案的动态高度增高。
- Anisette、Anisette 不可用、2FA 换方式：**240×400**。
- 证书、设置：**360×420**。
- 关闭系统标题栏，改用自定义标题栏：左侧汉堡，中间 `muxdrome`，右侧关闭。不显示 macOS 红绿灯。
- 窗口四角圆角半径是 `crates/gui/src/common/style.rs` 里的 `WINDOW_RADIUS`，当前为 10，与设计稿 `.win` 一致。改这个数即可同时作用于 gpui 与 iced。macOS 系统标题栏窗口的圆角由系统决定，所以两套壳都用无边框透明窗口，再按该半径裁切内容。
- 自定义标题栏可拖动窗口。点 `×`、`Cmd+W` 或 `Cmd+Q` 关闭窗口并退出进程。
- 汉堡和 doctor 菜单画在窗口内部。设备下拉用覆盖层，可以超出窗口高度显示。窗口高度保持不变。有超长项时窗口宽度跟着加宽。收起下拉后宽度回到 240。预览、进度和结果页保持 240 宽。
- 页内内容超出限定高度时，内容区可以上下滑动，不显示纵向滚动条。底部操作按钮和版本号留在窗口底部。
- IPA 预览控件区不显示滚动条。默认不显示错误区域，也不为它预留高度；签名失败时在预览区下方、Sign 上方完整显示可复制的错误文案，窗口高度按错误文案的实际换行数和行高增加，错误清除后恢复。
- 输入框获得焦点时，不画外边框阴影。
- 输入框与上方说明文字的间距是 2px。`Suggested` 与下方备选列表使用同一间距。这些说明文字相对输入框左边框内缩 2px。
- 两套壳共用 `crates/gui/src/common/style.rs` 里的颜色、字号和尺寸。数值来自 [assets/gui-ux/mockups.html](assets/gui-ux/mockups.html)：正文 13px、行高 1.35；标题栏高 28、菜单与关闭 14px、标题 12px / 600；开关高 42、边框 1.5px、标签 22px / 700 / 字距 1px；设备行高 32、圆角 8、间距 6；投放区边框 1.5px 虚线、圆角 10；底栏高 26、字号 11。断开确认页是盖住主屏的底栏面板，左右边距 10，按钮沉底。
- 字体使用系统 SF。iced 在启动时从 `/System/Library/Fonts/SFNS.ttf` 生成静态实例，缓存在 `~/Library/Caches/muxdrome/fonts/`。Logs 窗口用仓库内 `JetBrainsMapleMono-Regular.ttf`（SIL OFL，无连字）。
- 界面文案先用英文。CLI 固定错误保留原意；其中的 `run muxdrome …` 换成窗口里的下一步。本文用中文说明操作。

## 第一次启动

App 第一次启动、以及之后每次启动且钥匙串会话缺失时，默认显示 **OFF 主屏**，不先打开登录页。

![第一次启动默认界面](assets/gui-ux/launch.png)

- 开关为 **OFF**，圆点靠左贴边。
- 还没有设备时，设备行显示 `No device`。若启动时已经插着设备，这一行显示该设备的名字和连接类型。
- 文件区：`Account disconnected` / `Click to connect Apple ID`。此时不能 Sign / Install。
- 底栏：`Not connected`。
- 点 OFF 或底栏账号入口后，直接进入登录界面；若配置了当前 Apple ID 则预填该账号。已保存的多账号选择仅在 CLI 中提供。

之后启动时，若钥匙串会话仍在，默认显示 **ON** 主屏。

## 屏幕与状态

```mermaid
flowchart TD
  launch[Launch] --> session{KeychainSession}
  session -->|missing| off[HomeOff]
  session -->|present| home[HomeOn]
  off -->|OFF or account| login[Login]
  login -->|Back| off
  login -->|LOGIN| anisette{NeedAnisette}
  anisette -->|yes| anisettePage[Anisette]
  anisettePage --> need2fa{Need2FA}
  anisette -->|no| need2fa
  need2fa -->|yes| twofa[TwoFactor]
  need2fa -->|no| home
  twofa -->|success| home
  twofa -->|Cancel| login
  twofa -->|Resend still missing| twofaNeed[NeedAnotherWay]
  twofaNeed -->|Need another way| twofaAlt[TwoFactorMethods]
  twofaAlt --> twofa
  home -->|ON click| confirm[ConfirmDisconnect]
  confirm -->|Disconnect, clear package| off
  confirm -->|Cancel| home
  home --> drop[DropOrChooseIpa]
  drop --> preview{ReadyForDevice}
  preview -->|no| unsigned[ShowSign]
  preview -->|yes, device selected| signed[ShowInstall]
  preview -->|signed, device unselected| waitPick[SelectDeviceToInstall]
  waitPick -->|device selected| preview
  unsigned -->|Sign click| signing[SignPackage]
  signing -->|missing Anisette| anisettePage
  signing -->|2FA or certs| prompt[WindowPrompt]
  prompt --> signing
  signing -->|password rejected| pwd[PasswordRejected]
  pwd -->|Log in| login
  pwd -->|Back| unsigned
  signing -->|ok| signed
  signing -->|fail| signError[SignError]
  signing -->|Cancel| unsigned
  signError -->|Back to package| unsigned
  signed -->|Install click| work[InstallPackage]
  work -->|ok| success[InstallSuccess]
  work -->|fail| error[ShowError]
  work -->|Cancel| signed
  error -->|Back to package| signed
  success --> home
  home --> devices[DeviceDropdown]
  devices -->|collapse| home
  home --> menu[DoctorMenu]
```

### 登录

OFF 主屏点开关，或点底栏账号入口，进入连接向导。

- 点 OFF 或底栏账号入口直接进入登录页。若配置了当前 Apple ID 则预填该账号；可编辑 Apple ID。多账号列表选择仅由 CLI 提供。
- 登录页字段：Apple ID、密码（掩码），都有可见标签。标签与输入框间距 2px，标签相对输入框左边框内缩 2px。密码框右侧有眼睛图标：掩码时是睁眼，点一下显示明文并换成闭眼，再点回到掩码。离开登录页后恢复掩码。
- 登录、Anisette 两页都不在左上角放 Back。底部一行沉底：左边 **Back**，右边主按钮。
- 登录页主按钮是 **LOGIN**，位于版本号上方。点击后走现有 `connect` / GUI `Interact`。未输入密码就点 **LOGIN** 时，窗口轻微左右晃一下，并显示 `Enter the Apple ID password.`。连接过程中按钮变为 **Connecting…** 并禁用，Back 也禁用。
- 错密时留在登录页，按钮恢复为 **LOGIN**，显示固定文案，可再输入。Anisette 不可用时留在 Anisette 页，显示固定文案，可改 URL 后再 Continue。
- 登录页点 **Back** 回到 OFF。无 Register account，无 Forgot password。Sign 过程中因钥匙串密码被拒而进入的登录页，Back 回到密码被拒提示页；登录成功后回到当前包预览。
- 密码成功后写入钥匙串。页面只说明这一点，不放 Remember password。
- 若配置缺少上次成功的 Anisette URL，LOGIN 之后进入 Anisette 页，用来添加自定义备选，不是点选内置服务器。Sign 时若缺少 URL，也进入这一页；点 **Continue** 后回到当前包预览，再点 Sign。这一路上的 **Back** 回到当前包预览。
- Anisette 页列出内置 Suggested（只展示 + `/v3/client_info` 预检对勾，不可点选）。URL 框用来加自己的服务器：点 **Add** 探测通过后出现在 Suggested 上面，可删。**Continue** 不要求填写；无自定义也走内置列表。预检进行中，每一项右侧显示旋转加载图标。预检通过的右侧换成 ✅，不通的换成 ❌。点 **Continue** 后，按钮保留 Continue，左侧出现旋转加载图标，直到 worker 收下 extras。备选顺序与 `suggested_anisette_urls()` 一致：
  1. `https://ani.iloader.app`
  2. `https://ani2.iloader.app`
  3. `https://new.ani.sidestore.io`
  4. `https://ani3.stikstore.app`
  5. `https://mac-ani.jkcoxson.com`
- 连接过程中先探测 `/v3/client_info`，再按 `anisette_url` → 用户 extras → 内置 Suggested 自动换下一个；每个 URL 的身份单独保存在钥匙串，换服务器不会清掉上一台。成功的地址写回 `anisette_url`。GUI 保持 Connecting…，不另开选择页。extras 用来加另一台 Mac-ADI v3 主机，不是每次点选服务器。
- 设置页改 Anisette 时同样是添加备选，不是点选 Suggested。
- 需要 2FA 时进入验证码页：Submit / Resend / Cancel。三个按钮沉底显示在窗口底部同一行，位于版本号上方。这一页不放 Back。点 **Cancel** 就是返回：登录流程回到登录页，并保留已填 Apple ID；Sign 过程中的 2FA 回到签名前的预览。
- 默认 2FA 页不列出换方式，也不显示 `Need another way`。
- 验证码错误时仍停在 2FA 页，显示固定文案，可再输入或 Resend。
- 点 **Resend** 后仍收不到码时，验证码框下出现一行 `Need another way`。窗口仍是 240×340。
- 点 `Need another way` 后才展开换方式，窗口改为 240×400。选项与 CLI 相同：改发到受信任设备，或改发短信到列出的号码。当前等待方式写在说明里。
- Sign 过程中若再次需要 2FA 或满证询问，用同一套窗口页，不另开第二套门户流程。
- 满证页的 **Revoke selected** 和 **Refuse** 沉底显示在窗口底部，位于版本号上方。

### 主屏

账号会话存在时显示 **ON** 主屏。会话缺失或刚断开时显示 **OFF** 主屏。

标题栏之下，从上到下：

1. 开关。**ON** 表示已连接，圆点靠右贴边；点击后弹出确认，确认后断开当前账号（对齐 `quit` 单账号），清掉当前 IPA，回到 **OFF** 空态。**OFF** 表示未连接，圆点靠左贴边；点击后进入登录。
2. **当前设备** 一行：设备类型图标 + 名字 + 连接类型（USB / Wi‑Fi / network）+ 向下箭头。箭头与密码眼睛一样，两套壳共用同一组 SVG。未选设备、无设备、usbmuxd 不可达时用通用设备图标。
3. **文件区**。ON 时空态：`Drop IPA here or click to choose`。OFF 时：`Account disconnected` / `Click to connect Apple ID`。
4. 底栏：账号入口、脱敏邮箱或 `Not connected`、版本号。

底栏账号入口用于切换或重新连接账号。OFF 开关是进入登录的主入口。OFF 时不能 Sign / Install。

### 设备下拉

- 点击当前设备行或箭头，展开列表。打开下拉时刷新设备。主窗口高度仍是 300，下拉可以超出窗口高度显示。
- 同一 UDID 的 USB 与 network 合成一行。有 USB 时连接类型显示 USB；否则显示 Wi‑Fi 或 network。安装仍按现有规则，同一 UDID 优先 USB。
- 每一项左侧有设备类型图标：iPhone 用手机图标，iPad 用平板图标。
- 每一项两行排版，两行都不换行：
  - 第一行小字：`名字：型号 · 连接类型`，例如 `小徐姐姐：iPhone 17 Pro Max · USB`
  - 第二行：完整 UDID，例如 `00008150-000969E03C47401C`
- 当前项打勾，勾选留在行右侧，不盖住文字。
- 没有超长项时，窗口宽度保持 240。有超长项时，窗口加宽，直到最长一行能完整显示。收起下拉后，窗口宽度回到 240。
- 下拉最多显示 10 个选项。10 项及以下按内容增高，默认不显示纵向滚动条。超过 10 项时只显示 10 项，并出现纵向滚动条。
- 点选一项后收起。主屏收起态显示类型图标、名字和连接类型，UDID 留在下拉列表里。
- 该行始终可点击展开或收起。展开后读取与 CLI `devices` 相同的实时设备列表；列表为空时显示旋转加载图标、`Searching for devices…` / `Waiting for a device to connect` 与简短连接提示，每 2 秒重新查询。刷新不会自动收起下拉。`usbmuxd` 不可达时下拉显示错误提示。
- 无设备时该行显示 `No device`。ON 时 Sign 仍可点，签名产物进 `$MUXDROME_HOME/work/`。已签名包在无设备时不出现 Install，并提示先连接设备。无设备时 Sign 不传 UDID。
- 恰好一台设备时自动选定，对齐 CLI：恰好一台 USB 就用它；没有 USB 时，恰好一台网络设备也可以。
- 多设备且尚未选定时，该行显示 `Select a device`。不静默挑一台。未签名或不能确认可装时，仍可点 Sign，且不传 UDID。已签名包在未选定时不出现 Install，并提示先选定一台。选定后 Install 传入该 UDID，对应 CLI `--udid`。
- `usbmuxd` 不可达时，设备行显示 `usbmuxd unreachable`，文件区说明无法列出设备。
- 插拔线或 Wi‑Fi 显示变化后，再次打开下拉应看到新列表。当前设备消失时，该行回到 `No device` 或剩余设备中待选状态。

### 选包、Sign 与 Install

仅 ON 主屏可拖入或选择 `.ipa`。OFF 与登录页不出现 Sign / Install。

1. 拖入 `.ipa`，或点击文件区打开系统文件选择框。非 `.ipa` 留在原空态，并提示 `Only IPA files are accepted`。
2. 文件区改为预览：文件名、路径、大小，以及状态。路径过长时从头部省略，优先保留末尾文件名。
3. 预览状态：
   - **Unsigned**：没有可用的 `_CodeSignature` / `embedded.mobileprovision`。主按钮 **Sign**。
   - **Needs Sign**：包已有签名，但当前设备不在描述文件里，或无法确认可装到当前设备。主按钮 **Sign**。
   - **Signed**：已签名，且已选定当前设备，并且当前设备在描述文件中，或描述文件没有设备名单。主按钮 **Install**。未选定设备或没有设备时不出现 Install。
4. 点 Sign：调用 core 的 `sign`。已选定设备时传入该 UDID。多设备未选时仍可 Sign，且不传 UDID。缺少 Anisette URL 时先进入 Anisette 页。含必要时的 Apple ID / 2FA / 满证询问。成功后预览改为可安装包；若当前已选定设备且描述文件含该设备，按钮换成 **Install**，否则提示先选定或连接设备。
5. 点 Install：调用 core 的 `install`，装到当前选定设备。未选定设备时不出现 Install。
6. 进行中：保留文件名和目标设备。签名显示 `SignStage` 文案和一条进行中动画，不写数字百分比。安装显示 `InstallStage`、真实百分比和按该百分比填充的进度条。主按钮变为 **Signing…** 或 **Installing…** 并禁用。开关、设备下拉和换包同时禁用。提供 **Cancel**。点 Cancel 中止当前任务，并回到当前包的预览页。
7. 成功：安装成功页写出包名和设备名，并提供再选一个包。
8. 失败：窗口内显示完整错误文案，并提供回到预览。签名失败和安装失败用同一套失败页，只换标题和文案。免费账号本周 App ID 额度用完、坏包、满证后拒绝，都走签名失败。
9. Sign 过程中若钥匙串密码被拒：先进入提示页，写明保存的 Apple ID 密码被拒绝，需要重新登录。点 **Log in** 再进入登录。点 **Back** 回到当前包预览。登录成功后回到该预览，可再点 Sign。
10. 预览上可清掉当前包，回到拖入空态。

GUI 与 CLI 一样把签名和安装分成两步。不能直接装到当前设备的包，不出现 Install。

未选设备、usbmuxd 不可达、包损坏、未配对，都用现有 `errors` 语义。GUI 把 `run muxdrome connect` 换成去登录，把 `run muxdrome sign` 换成去 Sign。

### 左上角菜单

点击标题栏左上汉堡，在同一窗口内打开菜单，默认展示 **Doctor**：

| 字段 | 来源 |
|------|------|
| Config | `doctor` 配置是否存在 |
| Apple ID | 脱敏邮箱 |
| Session | none / present / missing / unknown |
| usbmuxd | reachable / unreachable |
| Devices | total / usb 计数 |
| isideload / idevice | 库版本 |

Doctor 页面文本可选择并复制；灰色复制图标将整段状态报告复制到系统剪贴板，点击后变绿 300 毫秒作为反馈。Apple ID 保持脱敏。

同一菜单进入 **Certificates**、**Settings**、**Logs**。证书和设置按迭代 9 做，窗口用 360×420。**Logs** 打开独立窗口，实时显示与 stderr 相同的日志（窗口正文是剥掉 ANSI 的纯文本，终端 stderr 仍可着色）；两个窗口可分别拖动，关掉主窗口时日志窗口一并退出。内容超出可视高度且滚动条已在底部时才贴底跟随；过长的单行会换行；行号与正文同一行对齐；行号与正文用仓库内的 JetBrains Maple Mono Regular（等宽无连字，汉字约两格 ASCII）。单击选一行，Shift 单击连选，Ctrl/Cmd+A 全选，复制写出选中行。点在一行上右键可 **Copy** 该行正文或 **Clear** 全部日志；点在空白处只出 **Clear**。菜单里不出现密码、token、p12。连接或 Anisette Continue loading 时汉堡仍可打开并点 **Logs**；Doctor / About / Certificates 要等 worker 停下，避免离开正在转圈的向导页。不可用项用灰色字，hover 不变色、不可点。

- 证书页和设置页的 **Back** 沉底。证书页未连接账号时，提示先连接，并提供 **Connect Apple ID**。列证书或撤销若 Apple 要新的验证码，走和登录相同的 2FA 页，填完回到证书列表。
- 设置页可点当前账号去切换。Anisette URL 改完后点 **Save** 写回 `config.toml`。备选项与登录 Anisette 页一样显示主机名，点一项把完整 URL 填入输入框，不立刻保存。

再点一次汉堡，或点菜单外任意区域，收起下拉。点关闭区域回到主屏。

## 操作一览

| 用户动作 | 结果 |
|----------|------|
| 第一次启动 App | OFF 主屏。无设备时显示 `No device` |
| 打开 GUI，会话缺失 | OFF 主屏 |
| 打开 GUI，会话存在 | ON 主屏 |
| 点 OFF | 直接进入登录界面 |
| 点底栏账号入口 | 重新连接当前账号；登录界面可编辑 Apple ID |
| 登录、Anisette 页点底部 Back | 返回 OFF |
| 输入 Apple ID / 密码，点 LOGIN | 连接账号；必要时 Anisette 或 2FA |
| Anisette 页点备选项 | 把该地址填进 URL 框，仍可再改 |
| 2FA 点 Cancel | 返回上一页。登录流程回到登录页并保留 Apple ID |
| 打开 2FA 页 | Submit / Resend / Cancel 沉底显示在窗口底部同一行。默认不展开换方式 |
| 2FA 点 Resend 后仍收不到码 | 出现 `Need another way` |
| 点 `Need another way` | 这时才展开改发短信或受信任设备 |
| 打开满证页 | Revoke selected / Refuse 沉底显示在窗口底部 |
| 点 LOGIN | 进入连接中；按钮变为 Connecting… 并禁用 |
| 登录错密或 Anisette 不可用 | 留在当前页，显示固定文案，可重试 |
| 2FA 验证码错误 | 留在 2FA 页，可再输入或 Resend |
| 2FA 改发短信或受信任设备 | 更换等待方式后继续输入验证码 |
| 主屏点 ON | 弹出断开确认；Disconnect / Cancel 沉底 |
| 恰好一台设备 | 自动选定该设备 |
| 多设备尚未选定 | 设备行显示 Select a device。未签名包仍可 Sign；已签名包不出现 Install |
| 拖入非 IPA | 留在空态，提示只接受 IPA |
| usbmuxd 不可达 | 设备行显示 usbmuxd unreachable |
| 已签名但无设备 | 不出现 Install，提示先连接设备 |
| 设置页点 Save | 把 Anisette URL 写回配置 |
| 设置页点当前账号 | 进入切换账号 |
| 确认断开 | 清掉当前包，回到 OFF 空态 |
| OFF 或登录页 | 不能 Sign / Install |
| 点设备行 | 展开下拉并刷新；窗口高度仍是 300；下拉可超出窗口；两行不换行；有超长项时窗口加宽；10 项及以下不显示纵向滚动条 |
| 点设备行 | 展开或收起；无设备时显示搜索 / 等待连接状态 |
| 下拉中点选 | 更新当前设备，列表收起，窗口宽度回到 240 |
| 收起下拉 | 列表关闭，窗口宽度回到 240 |
| 拖入或选择 `.ipa` | 显示文件名、大小和预览状态 |
| 未签名，或不能装到当前设备 | 出现 Sign。多设备未选时仍可 Sign |
| 点 Sign | 已选定设备时带上该 UDID；未选定时不传 UDID。显示阶段文案和进行中动画；成功后可 Install |
| Sign 时缺少 Anisette URL | 进入 Anisette 页；Continue 后回到当前包预览 |
| Sign 时钥匙串密码被拒 | 先显示提示，再进入登录 |
| 已签名且当前设备在描述文件中 | 出现 Install。未选定设备时不出现 |
| 点 Install | 显示安装百分比进度，安装到当前设备 |
| 签名或安装进行中 | 禁用开关、设备下拉和换包 |
| 签名或安装点 Cancel | 中止当前任务，回到当前包的预览页 |
| 安装成功 | 显示包名和设备名，可再选包 |
| 失败 | 显示固定错误和下一步 |
| 点汉堡 | 打开菜单。连接进行中可开 Logs，Doctor / About / Certs 等 worker 停下 |
| 点右上角关闭 | 窗口关闭，进程退出 |

## 和现有迭代的关系

迭代 5 的脚手架与 doctor 字段验收仍然有效。doctor 摘要从首页表格改到左上角菜单，字段集合不变。

后续实现按此稿改壳，不回写迭代 5 的完成记录：

| 后续工作 | 按本稿落地的部分 |
|----------|------------------|
| 迭代 6 紧凑壳与登录 | 自定义标题栏、第一次启动 OFF 主屏、OFF / ON、断开确认并清掉当前包、直接登录、LOGIN 沉底、Anisette、2FA、底栏账号入口。多账号选择仅由 CLI 提供；2FA 换方式只在 Need another way 之后展开 |
| 迭代 7 设备下拉 | 主屏当前设备 + 下拉；恰好一台时自动选定；同一 UDID 合并；打开时刷新；设备类型图标；两行不换行；最多显示 10 项；下拉可超出窗口；超长项时窗口加宽；收起后回到 240 |
| 迭代 8 签装 | 拖入 / 选文件、预览状态、未选设备仍可 Sign、Install 先选定一台、Sign 传 UDID、缺 Anisette 先去填写、Install、签名进行中动画、安装百分比、进行中禁用开关下拉和换包、Cancel 中止并回预览、密码被拒先提示、成功与失败 |
| 迭代 9 左上菜单 | doctor 摘要、Certificates、Settings。证书和设置窗口 360×420；设置页 Anisette 备选项一键填入 |
| 迭代 10 设计 | 本稿已确认。实现验收并入迭代 6–9 |
| 迭代 11 汉堡页签、登录容错与 Logs | 汉堡与下拉融成标题栏页签；GSA 身份拒绝后换 Anisette；独立 Logs 窗口（缩放、换行、贴底、多选复制、等宽字体） |

窗口实现按本文，顺序见 [`09-phase3-plan.md`](09-phase3-plan.md)。刷新守护暂缓，不挡 GUI。迭代 6 起窗口改为紧凑壳：自定义标题栏、OFF / ON、登录 / Anisette / 2FA。设备行仍是占位。

## 本轮明确不做

- 不把 Register / Forgot password 做进登录页
- 不放 Remember password、Start automatically
- 不用 ON 表示安装结果或设备在线
- 不因下拉或菜单改变空态主屏高度；没有超长项时也不改变 240 宽度
- 不在 GUI 里再写一套签名或安装
- 签名进度不写数字百分比

## 已拍板

1. 空态主屏默认锁定 240×300。下拉有超长项时窗口加宽，高度仍是 300；收起下拉后宽度回到 240。预览、进度、结果和登录相关页用 240×340。Anisette 和 2FA 换方式展开用 240×400。证书和设置用 360×420。
2. 密码只进钥匙串。登录页不放 Remember password。
3. Start automatically 不放进登录主路径。
4. 关闭系统标题栏，使用自定义标题栏：左上汉堡，右上关闭。

# 未签名 IPA 流水线衔接

## 现有流水线（典型 Expo / RN 工程）

在应用仓库里通常会有两套 iOS 产物：

| 构建目标 | 产物 | 签名 |
|-----------|------|------|
| 正式 / 商店包 | 已签名 IPA（Match / 付费账号） | 已签名 |
| 未签名调试包 | `*-unsigned.ipa`（`CODE_SIGNING_ALLOWED=NO`） | **未签名** |

未签名包常被建议用 Sideloadly 一类工具安装。本项目目标是替换该步骤。

侧载工具只消费**已经打好的 IPA**，不负责 Expo 环境变量或 JS bundle 配置。

## 建议集成方式（实现后）

```bash
# 1. 在应用仓库打未签名包（示例）
make build-ios-unsigned

# 2. 侧载（本工具）
cargo run -p muxdrome-cli -- install ./output/app-unsigned.ipa
```

可选：在应用仓库的 `Makefile` 增加：

```make
sideload-ios: build-ios-unsigned
	cargo run --manifest-path /path/to/muxdrome/Cargo.toml \
	  -p muxdrome-cli -- install output/app-unsigned.ipa
```

（等 Phase 1 完成后再加，避免空命令。）

## Bundle ID / 信任

- unsigned 包的 Bundle ID 来自应用工程配置（如 Expo 的 `ios.bundleIdentifier` / 环境变量）。
- 免费账号侧载后，需在设备上信任该开发者证书。
- 若与已装包冲突，用侧载工具的 Bundle ID 覆盖或先卸旧包。

## 与付费签名的分工

```text
日常真机验证（免费 ID）  →  unsigned IPA + muxdrome
商店 / TestFlight        →  付费账号正式签名流水线
```

不必用本工具替代 Match / 正式签名。

## 验收用例

1. 未签名 IPA 构建成功。  
2. `muxdrome devices` 能看到手机。  
3. `install` 完成后主屏出现应用，冷启动无闪退（允许业务登录失败，只要进程起来）。  
4. 约 7 天后 `refresh` 可恢复可用（Phase 2）。

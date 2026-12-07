# Android：FluxTunnel（基于 FlClash 重打包）

Windows 端是 FluxTunnel（Rust + Tauri）。Android 端使用 **FlClash 作为内核与 UI 基座**，由 CI 自动重打包：解码官方 APK → 改应用显示名为 `FluxTunnel` → 重新编译资源 → 用固定密钥签名。产物与 Windows 安装包同版本、同 Release 发布。

## 安装

从本仓库 Release 下载（文件名统一为 `FluxTunnel-<版本>-android-<abi>.apk`）：

- `*-arm64.apk`：绝大多数现代手机（推荐）
- `*-armv7.apk`：较老的 32 位设备
- `SHA256SUMS.txt`：校验和，可用 `sha256sum -c SHA256SUMS.txt` 核对；Android 上可用 MT 管理器或 Termux

> 本包的签名与官方 FlClash 不同，**无法覆盖安装官方 FlClash**。从官方版迁移需先卸载（会清掉 FlClash 内已保存的订阅与配置）。

安装后打开 FluxTunnel →「订阅」→ 右上角 `+` → 添加订阅链接：

```
https://raw.githubusercontent.com/mcajun87/free-node-aggregator/main/sub/sub.txt
```

如果 raw.githubusercontent.com 无法访问，使用镜像：

```
https://ghproxy.net/https://raw.githubusercontent.com/mcajun87/free-node-aggregator/main/sub/sub.txt
https://ghfast.top/https://raw.githubusercontent.com/mcajun87/free-node-aggregator/main/sub/sub.txt
```

首次导入建议先开启「使用系统代理更新」或「使用内核代理更新」。

## 打包链做了什么

1. 拉取 `chen08209/FlClash` 最新 Release 的 `android-arm64.apk` 与 `android-armv7.apk`；缺任意一个直接失败，不发布半套。
2. `apktool d -s` 解包（不反编译 dex，保留原始 `classes.dex` 与 `lib/*.so`）。
3. 把 `res/values/strings.xml` 的 `app_name` 从 `FlClash` 改为 `FluxTunnel`（Manifest 的 `android:label` 指向该字符串，因此桌面名、任务列表名随之改变）。
4. 补一个 `srcCompat` 属性声明——apktool 解码 Flutter/AppCompat 包时会丢掉该属性，缺失会导致 aapt2 链接失败。
5. `apktool b` 重编译资源，`uber-apk-signer` 做 zipalign + v2/v3 签名。
6. 产物改名 `FluxTunnel-<版本>-android-<abi>.apk`，生成 `SHA256SUMS.txt`，上传到同一个 Release。

## 签名

- 签名密钥只保存在仓库 Secrets 的 `ANDROID_KEYSTORE_B64`（keystore 文件内容的 base64），CI 每次从该 secret 还原，不生成新密钥、也不把密钥作为 Release 资产公开。
- keystore 口令固定为 `fluxtunnel`，别名 `flux`。缺 secret 时 CI 直接失败，不会用临时密钥签出无法升级的包。
- 该 keystore 自 0.1.6 起沿用，因此 0.1.6 之后的包可覆盖升级；更换密钥后旧包与新包签名不同，升级需要先卸载。

## 已知限制

- 只改显示名与包外命名，**不改 FlClash 的业务逻辑**；APK 内部包名仍为 `com.follow.clash`，`applicationId` 未变。
- FlClash 自身的 bug（闪退、订阅解析失败、TUN 启动失败）需要改 FlClash 源码才能修，本仓库没有 Android 源码目录，重打包无法处理。
- 重打包依赖 apktool 对目标 SDK 的兼容性：上游把 `targetSdkVersion` 提到 apktool 内置 aapt2 不支持的值时，需要升级 apktool 版本。

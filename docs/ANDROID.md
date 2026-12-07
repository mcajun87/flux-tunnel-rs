# Android：FlClash

Windows 端是 FluxTunnel（Rust + Tauri）。Android 端直接使用 **FlClash**，因为它已经支持本项目需要的协议、TUN/VPN、订阅分组和测速。

## 安装

从本仓库 Release 或 Actions 产物中下载：

- `FlClash-android-arm64.apk`：绝大多数现代手机（推荐）
- `FlClash-android-armv7.apk`：较老的 32 位设备

安装后打开 FlClash →「订阅」→ 右上角 `+` → 添加订阅链接：

```
https://raw.githubusercontent.com/mcajun87/free-node-aggregator/main/sub/sub.txt
```

如果 raw.githubusercontent.com 无法访问，使用镜像：

```
https://ghproxy.net/https://raw.githubusercontent.com/mcajun87/free-node-aggregator/main/sub/sub.txt
https://ghfast.top/https://raw.githubusercontent.com/mcajun87/free-node-aggregator/main/sub/sub.txt
```

FlClash 设置里可以开启「使用系统代理更新」「使用内核代理更新」，首次导入建议先开启其中一个。

## 说明

- 本仓库的 Android 工作流目前**打包官方 FlClash APK**，不做二次修改，保证与作者发布版本一致。
- 订阅内容、节点解析和测速都在 FlClash 内完成；FluxTunnel 的 Windows 解析器与 FlClash 使用同一份订阅。
- 如果后续需要「安装即自带订阅」的定制 APK，需要基于 FlClash 源码（Flutter + Go core + Rust helper）构建，并维护 default subscription 补丁。

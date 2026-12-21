## v0.1.20

### 原生桌面版（Windows + Ubuntu 22.04）
- **桌面端彻底重做为原生软件**：新增 `crates/flux-desktop`，纯 Rust + egui/eframe（OpenGL）原生 GUI，单可执行文件，不含 Electron / Tauri / WebView / WebKit / Python；旧 `crates/flux-app`（Tauri 网页壳）退役。
- **Windows**：`FluxTunnel_0.1.20_windows_x64.zip`，解压即用（`FluxTunnel.exe` + `mihomo.exe` v1.19.34 + `Country.mmdb`）；系统代理写注册表 `Internet Settings` 并备份/还原原设置，清 PAC 并通知 WinINET。
- **Ubuntu 22.04 amd64**：`FluxTunnel_0.1.20_amd64.deb`（`sudo dpkg -i` 安装，启动器出现 FluxTunnel，内核位于 `/usr/lib/fluxtunnel/mihomo`）；系统代理走 `gsettings org.gnome.system.proxy`。
- 界面：浅色/深色主题；首页（当前出口、速率曲线与累计流量、模式切换、系统代理、自动连接、快捷操作）、代理节点（万级列表虚拟滚动、搜索、只看可用、按延迟排序、真连接测速/测速并选最快、单击切换）、订阅（多订阅、镜像回退、通过本地代理更新、内置备用节点）、连接、规则、日志、设置（端口、日志级别、LAN、IPv6、真连接测试 URL / 连接信息测试网址、路由预设、广告拦截、屏蔽 AAAA、主题）。
- 订阅下载上限提升到 64 MB（修复 10 MB 上限导致 1.1 万行大订阅读取失败）；TLS 改用系统栈（Linux OpenSSL / Windows SChannel）。
- 设置默认值与 Android 0.1.20 对齐：真连接测试 URL `https://www.gstatic.com/generate_204`，连接信息测试网址 `https://speed.cloudflare.com/meta`。

### Android
- 同 0.1.20：设置中新增可配置的「真连接测试 URL」与「连接信息测试网址」；出口检测改探 `https://speed.cloudflare.com/meta`（带 Referer），解析 clientIp / asOrganization / colo。

Windows: `FluxTunnel_<version>_windows_x64.zip`
Android: `FluxTunnel-<version>-android-arm64.apk` / `-armv7.apk`

---

### 本次更新
- **发布流程修正**：版本号、tag 与 Release 标题统一从 `Cargo.toml` 读取，发布说明改由本文件提供，以后每次发布只需改版本号，不再在 CI 里写死。
- **域名解析策略三档真正落地**：AsIs / IPIfNonMatch / IPOnDemand 不再是换标签，按 Xray `routing.domainStrategy` 语义分层生成规则——AsIs 下 IP 规则一律带 `no-resolve`；IPOnDemand 保持导入顺序、遇 IP 规则即解析；IPIfNonMatch（默认）把 IP 类规则排到域名规则之后。
- **规则集也参与分层**：`ipcidr` 的 `RULE-SET` 在 IPIfNonMatch 下整体挪到域名类集合之后，`domain` / `classical` 集合保持导入的相对顺序；`classical` 内部无法拆分，保持原位。
- **关于页改为单卡**：删除独立的「关于」卡片，「FluxTunnel 版本 / 最后检查更新 / 数据目录」三行并入右侧 FluxTunnel 信息卡，数据目录带「打开」按钮；系统信息卡只保留操作系统、开机自启、运行模式。
- **README 重写**：按 mihomo + Xray 侧车的真实架构重写说明，补上 IE 代理开关、结构化规则表、规则集、广告拦截、13 项解锁检测等内容，并在标题下加入首页截图。

### 现有功能
- mihomo 主内核 + 可选 Xray 侧车，订阅解析、21k 节点虚拟滚动列表、镜像回退、多订阅自动更新。
- 延迟 / 下载双模式测速、自动选最快、恢复上次节点。
- 三套路由预置 + 结构化自定义规则表 + 规则集（`rule-providers`）+ 广告拦截开关。
- 代理网络（IE 代理）一键开关，关闭时写回启用前的原始代理设置并清理 PAC。
- TUN 模式（管理员）、FakeIP 仅 TUN 生效、必应每日一图壁纸、白/黑主题与 6 色主题色。

### English
- Release pipeline fixed: version, tag and title now come from `Cargo.toml`, notes come from this file; bumping the version is the only step needed for the next release.
- `domainStrategy` is implemented for real: AsIs adds `no-resolve` to every IP rule, IPOnDemand keeps the imported order, IPIfNonMatch moves all IP rules behind domain rules.
- `ipcidr` rule providers are layered too: their `RULE-SET` entries are placed after domain/classical sets under IPIfNonMatch, while domain/classical sets keep their relative order.
- About page merged into a single FluxTunnel info card; version, last update check and data directory rows moved there, system info keeps only OS, autostart and run mode.
- README rewritten for the mihomo + Xray architecture, with a home screenshot under the title.

Windows: `FluxTunnel_<version>_x64-setup.exe`
Android: `FluxTunnel-<version>-android-arm64.apk` / `-armv7.apk`，校验用 `SHA256SUMS.txt`

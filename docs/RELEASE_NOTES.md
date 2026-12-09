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

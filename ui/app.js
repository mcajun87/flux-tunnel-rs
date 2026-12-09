const tauri = window.__TAURI__ || {};
const invoke = tauri.core?.invoke || tauri.invoke;
const listen = tauri.event?.listen || tauri.listen;

const ROW_HEIGHT = 52;
const PAGE_SIZE = 200;
const $ = (selector, root = document) => root.querySelector(selector);
const $$ = (selector, root = document) => Array.from(root.querySelectorAll(selector));

const app = {
  state: null,
  page: "home",
  selected: null,
  selectedDetailId: null,
  settingsDirty: false,
  logs: [],
  traffic: [],
  lastTraffic: null,
  testing: false,
  testTotal: 0,
  testDone: 0,
  nodeList: null,
  renderQueued: false,
};

/* ------------------------------------------------------------------ */
/* formatting                                                          */
/* ------------------------------------------------------------------ */

function escapeHtml(value) {
  return String(value ?? "")
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;")
    .replaceAll('"', "&quot;")
    .replaceAll("'", "&#39;");
}

function fmtBytes(value) {
  const n = Number(value) || 0;
  if (n < 1024) return `${n} B`;
  const units = ["KB", "MB", "GB", "TB"];
  let v = n / 1024;
  let i = 0;
  while (v >= 1024 && i < units.length - 1) {
    v /= 1024;
    i++;
  }
  return `${v.toFixed(v >= 100 ? 0 : v >= 10 ? 1 : 2)} ${units[i]}`;
}

function fmtSpeed(value) {
  return `${fmtBytes(value)}/s`;
}

function fmtNum(value) {
  return new Intl.NumberFormat("zh-CN").format(Number(value) || 0);
}

function timeAgo(ts) {
  if (!ts) return "从未";
  const diff = Math.max(0, Math.floor(Date.now() / 1000) - ts);
  if (diff < 60) return "刚刚";
  if (diff < 3600) return `${Math.floor(diff / 60)} 分钟前`;
  if (diff < 86400) return `${Math.floor(diff / 3600)} 小时前`;
  return `${Math.floor(diff / 86400)} 天前`;
}

function clock(ts) {
  const date = new Date((Number(ts) || 0) * 1000);
  return date.toLocaleTimeString("zh-CN", { hour12: false });
}

function latencyClass(ms) {
  if (ms === null || ms === undefined) return "";
  if (ms === 0) return "bad";
  if (ms < 350) return "good";
  if (ms < 900) return "medium";
  return "bad";
}

function latencyText(ms) {
  if (ms === null || ms === undefined) return "未测速";
  if (ms === 0) return "不可用";
  return `${ms} ms`;
}

function speedText(bps) {
  if (!bps || bps <= 0) return "—";
  if (bps >= 1024 * 1024) return `${(bps / 1024 / 1024).toFixed(1)} MB/s`;
  if (bps >= 1024) return `${Math.round(bps / 1024)} KB/s`;
  return `${Math.round(bps)} B/s`;
}

function protoLabel(protocol) {
  const map = {
    vless: "VLESS",
    vmess: "VMess",
    trojan: "Trojan",
    ss: "SS",
    hysteria2: "HY2",
    tuic: "TUIC",
    wireguard: "WG",
    ssr: "SSR",
    http: "HTTP",
    socks5: "SOCKS5",
  };
  return map[protocol] || String(protocol || "?").toUpperCase();
}

function flagEmoji(country) {
  if (!country || country.length !== 2) return "";
  const code = country.toUpperCase();
  if (!/^[A-Z]{2}$/.test(code)) return "";
  return String.fromCodePoint(...[...code].map((c) => 0x1f1e6 + c.charCodeAt(0) - 65));
}

function nodeFlag(node) {
  const name = node.name || "";
  if (/^[\u{1F1E6}-\u{1F1FF}]{2}/u.test(name)) return "";
  return flagEmoji(node.country);
}

function engineRunning() {
  return app.state?.engine?.status === "running";
}
function engineStarting() {
  return app.state?.engine?.status === "starting";
}

/* ------------------------------------------------------------------ */
/* bootstrap                                                           */
/* ------------------------------------------------------------------ */

document.addEventListener("DOMContentLoaded", init);

async function init() {
  if (!invoke) {
    document.body.innerHTML =
      '<div style="padding:40px;font-family:sans-serif;color:#ddd">请通过 FluxTunnel 桌面应用打开此页面。</div>';
    return;
  }
  app.nodeList = new NodeList();
  bindNavigation();
  bindHome();
  bindProxyToolbar();
  bindSubscriptions();
  bindRules();
  bindSettings();
  bindRouteTable();
  bindExtraRuleSets();
  bindLogs();
  bindModal();
  bindKeyboard();
  await refreshState();
  await refreshSelected(true);
  renderAll();
  refreshExitInfo().catch(() => {});
  loadBing();
  await setupEvents();
  setInterval(() => {
    if (!app.settingsDirty) refreshState().catch(() => {});
  }, 12000);
  setInterval(() => {
    if (app.page === "proxies") app.nodeList.render();
  }, 30000);
}

async function refreshState() {
  const state = await invoke("get_state");
  app.state = state;
  if (!app.logs.length && Array.isArray(state.logs) && state.logs.length) {
    app.logs = state.logs.slice(-400);
  }
  applyTheme(state.settings?.theme);
  renderAll();
}

async function refreshSelected(force = false) {
  const id = app.state?.selected_node;
  if (!id) {
    app.selected = null;
    app.selectedDetailId = null;
    return;
  }
  if (!force && app.selectedDetailId === id) return;
  try {
    const detail = await invoke("get_node_detail", { id });
    app.selected = detail.node;
    app.selectedDetailId = id;
  } catch {
    app.selected = null;
  }
}

async function refreshExitInfo() {
  const element = $("#home-exit-ip");
  if (!element) return;
  if (!engineRunning()) {
    element.textContent = "出口 IP --";
    return;
  }
  element.textContent = "出口 IP 查询中…";
  try {
    const info = await invoke("fetch_exit_info");
    element.textContent = info.loc ? `出口 IP ${info.ip} · ${info.loc}` : `出口 IP ${info.ip}`;
    element.title = `${info.url} · ${info.elapsed_ms} ms（点击刷新）`;
  } catch (error) {
    element.textContent = "出口 IP 获取失败";
    element.title = String(error);
  }
}

/* ------------------------------------------------------------------ */
/* rendering                                                           */
/* ------------------------------------------------------------------ */

function renderAll() {
  renderEngine();
  renderHome();
  renderStats();
  renderSubscriptions();
  renderRules();
  renderSettings();
  renderAbout();
  renderLogs();
  renderTopbar();
}

function renderEngine() {
  const engine = app.state?.engine;
  const status = engine?.status || "stopped";
  const dot = $("#engine-dot");
  const topDot = $("#top-dot");
  const pillTitle = $("#engine-pill-title");
  const pillSub = $("#engine-pill-sub");
  const topText = $("#top-status-text");
  if (dot) dot.className = `dot ${status}`;
  topDot.className = `dot ${status}`;
  const labels = {
    running: ["已连接", `混合端口 ${engine?.mixed_port || "—"}`],
    starting: ["连接中…", "正在启动内核"],
    stopping: ["停止中…", "正在关闭内核"],
    stopped: ["已停止", "引擎未运行"],
    error: ["引擎错误", engine?.error || "启动失败"],
  };
  const [title, sub] = labels[status] || labels.stopped;
  if (pillTitle) pillTitle.textContent = title;
  if (pillSub) pillSub.textContent = sub;
  topText.textContent = title;
  $("#top-toggle").textContent =
    status === "running" ? "停止" : status === "starting" ? "连接中…" : "启动";
  $("#top-toggle").disabled = status === "starting" || status === "stopping";
  const connectLabel = $("#connect-label");
  connectLabel.textContent =
    status === "running" ? "断开连接" : status === "starting" ? "连接中…" : "连接";
  $("#connect-btn").disabled = status === "starting" || status === "stopping";
  $("#connect-btn").classList.toggle("primary", status !== "running");
  $("#connect-btn").classList.toggle("ghost", status === "running");
}

function renderTopbar() {
  renderEngine();
}

function renderHome() {
  const engine = app.state?.engine;
  const node = app.selected;
  $("#home-node-name").textContent = node?.name || "未选择节点";
  $("#home-node-addr").textContent = node ? `${node.server}:${node.port}` : "--";
  const proto = $("#home-node-proto");
  proto.textContent = node ? protoLabel(node.protocol) : "—";
  proto.className = "badge ghost";
  const latency = $("#home-node-latency");
  latency.textContent = latencyText(node?.latency_ms);
  latency.className = `latency-pill ${latencyClass(node?.latency_ms)}`;

  const mode = app.state?.settings?.mode || "rule";
  $$("#mode-segmented button").forEach((button) => {
    button.classList.toggle("active", button.dataset.mode === mode);
  });
  const settings = app.state?.settings || {};
  $("#sw-system-proxy").checked = !!settings.system_proxy;
  $("#sw-tun").checked = !!settings.tun_enable;
  $("#sw-auto-connect").checked = !!settings.auto_connect;
  // 关的方向永远可点：代理指向死端口断网时，用户必须能一键切回直连。
  $("#sw-system-proxy").disabled = !engineRunning() && !settings.system_proxy;
  refreshProxyDetail();

  const logs = app.logs.slice(-3);
  $("#home-logs").innerHTML =
    logs
      .map((line) => `<div><span style="color:var(--muted-2)">${clock(line.ts)}</span> ${escapeHtml(line.message)}</div>`)
      .join("") || '<div style="color:var(--muted-2)">暂无日志</div>';
}

function renderStats() {
  const stats = app.state?.stats;
  if (!stats) return;
  const set = (sel, val) => {
    const el = $(sel);
    if (el) el.textContent = val;
  };
  set("#stat-total", fmtNum(stats.total));
  set("#stat-supported", fmtNum(stats.supported));
  set("#stat-alive", fmtNum(stats.alive));
  set("#stat-tested", fmtNum(stats.tested));
  set("#stat-subs", fmtNum(stats.subscriptions));
  set("#stat-countries", fmtNum(stats.countries));
  set("#stat-favorites", fmtNum(stats.favorites));
  set("#side-node-total", fmtNum(stats.total));
  set(
    "#nav-node-count",
    stats.total > 999 ? `${Math.round(stats.total / 1000)}k` : fmtNum(stats.total)
  );
}

function renderSubscriptions() {
  const subs = app.state?.subscriptions || [];
  const list = $("#sub-list");
  if (!subs.length) {
    list.innerHTML =
      '<div class="card" style="grid-column:1/-1;text-align:center;color:var(--muted);padding:40px">还没有订阅，点击右上角「添加订阅」开始。</div>';
    return;
  }
  list.innerHTML = subs
    .map(
      (sub) => `
    <div class="card sub-card" data-sub-id="${escapeHtml(sub.id)}">
      <div class="sub-top">
        <div>
          <div class="sub-name">${escapeHtml(sub.name)}</div>
          <div class="sub-url">${escapeHtml(sub.url)}</div>
        </div>
        <span class="sub-source">${sub.source === "file" ? "LOCAL" : "REMOTE"}</span>
      </div>
      <div class="sub-stats">
        <span><b>${fmtNum(sub.node_count)}</b> 节点</span>
        <span>更新 <b>${timeAgo(sub.last_updated)}</b></span>
        <span>每 <b>${sub.auto_update_hours || 0}h</b></span>
      </div>
      ${
        sub.last_error
          ? `<div class="sub-error">${escapeHtml(sub.last_error)}</div>`
          : ""
      }
      <div class="sub-actions">
        <button class="btn ghost small" data-sub-action="update">更新</button>
        <button class="btn ghost small" data-sub-action="update-proxy" title="经本地混合端口拉取">代理更新</button>
        <button class="btn ghost small" data-sub-action="copy">复制链接</button>
        <button class="btn ghost small" data-sub-action="delete" style="color:var(--danger)">删除</button>
      </div>
    </div>`
    )
    .join("");
}

const RULE_KINDS = [
  ["DOMAIN-SUFFIX", "域名后缀"],
  ["DOMAIN", "域名"],
  ["DOMAIN-KEYWORD", "域名关键词"],
  ["IP-CIDR", "IP 网段"],
  ["IP-CIDR6", "IPv6 网段"],
  ["GEOIP", "GEOIP 地区"],
  ["PROCESS-NAME", "进程名"],
  ["RAW", "原始规则"],
];
const RULE_POLICIES = ["PROXY", "DIRECT", "REJECT"];

function ruleRowId() {
  return Math.random().toString(36).slice(2, 10);
}

/// 把旧的裸文本行翻译成一行规则表；认不出的写法整行塞进 RAW，保存时原样回写。
function parseRuleLine(line) {
  const parts = line.split(",").map((part) => part.trim());
  const kind = (parts[0] || "").toUpperCase();
  const known = RULE_KINDS.some(([key]) => key === kind) && kind !== "RAW";
  if (!known || !parts[1]) {
    return { id: ruleRowId(), kind: "RAW", value: line, policy: "PROXY", note: "", enabled: true };
  }
  return {
    id: ruleRowId(),
    kind,
    value: parts[1],
    policy: RULE_POLICIES.includes((parts[2] || "").toUpperCase()) ? parts[2].toUpperCase() : "PROXY",
    note: "",
    enabled: true,
  };
}

function loadRuleRows(settings) {
  const rows = (settings?.custom_rule_rows || []).map((row) => ({
    id: ruleRowId(),
    kind: RULE_KINDS.some(([key]) => key === (row.kind || "").toUpperCase()) ? row.kind.toUpperCase() : "DOMAIN-SUFFIX",
    value: row.value || "",
    policy: RULE_POLICIES.includes((row.policy || "").toUpperCase()) ? row.policy.toUpperCase() : "PROXY",
    note: row.note || "",
    enabled: row.enabled !== false,
  }));
  if (rows.length === 0) {
    return (settings?.custom_rules || []).map(parseRuleLine);
  }
  return rows;
}

function ruleRowLine(row) {
  if (row.kind === "RAW") return row.value.trim();
  return `${row.kind},${row.value.trim()},${row.policy}`;
}

function renderRuleTable() {
  const table = $("#rule-table");
  if (!table) return;
  if (!app.ruleRows) app.ruleRows = loadRuleRows(app.state?.settings);
  table.innerHTML = "";
  if (app.ruleRows.length === 0) {
    const empty = document.createElement("div");
    empty.className = "rule-empty";
    empty.textContent = "还没有自定义规则。点右上角「添加规则」新建一条。";
    table.append(empty);
    return;
  }
  const head = document.createElement("div");
  head.className = "rule-grid rule-head";
  head.innerHTML = "<span>#</span><span>类型</span><span>内容</span><span>出站</span><span>备注</span><span>启用</span><span></span>";
  table.append(head);
  app.ruleRows.forEach((row, index) => {
    const line = document.createElement("div");
    line.className = `rule-grid rule-row${row.enabled ? "" : " off"}`;
    line.dataset.id = row.id;
    const options = RULE_KINDS.map(
      ([key, label]) => `<option value="${key}"${key === row.kind ? " selected" : ""}>${label}</option>`,
    ).join("");
    const policyOptions = RULE_POLICIES.map(
      (key) => `<option value="${key}"${key === row.policy ? " selected" : ""}>${key === "PROXY" ? "代理" : key === "DIRECT" ? "直连" : "拒绝"}</option>`,
    ).join("");
    line.innerHTML = `
      <span class="rule-idx">${index + 1}</span>
      <select class="select rule-kind">${options}</select>
      <input class="input rule-value" spellcheck="false" placeholder="${row.kind === "IP-CIDR" || row.kind === "IP-CIDR6" ? "1.2.3.0/24" : row.kind === "RAW" ? "DOMAIN-SUFFIX,example.com,PROXY" : "example.com"}" value="${escapeHtml(row.value)}">
      <select class="select rule-policy">${policyOptions}</select>
      <input class="input rule-note" placeholder="仅本地备注" value="${escapeHtml(row.note)}">
      <label class="rule-switch"><input type="checkbox" ${row.enabled ? "checked" : ""}><span></span></label>
      <span class="rule-actions">
        <button class="icon-btn rule-up" title="上移"><svg viewBox="0 0 24 24"><path d="M12 19V5M6 11l6-6 6 6"/></svg></button>
        <button class="icon-btn rule-down" title="下移"><svg viewBox="0 0 24 24"><path d="M12 5v14M6 13l6 6 6-6"/></svg></button>
        <button class="icon-btn rule-del" title="删除"><svg viewBox="0 0 24 24"><path d="M6 6l12 12M18 6L6 18"/></svg></button>
      </span>`;
    table.append(line);
  });
}

function ruleRowById(id) {
  return (app.ruleRows || []).find((row) => row.id === id);
}

function bindRuleTable() {
  const table = $("#rule-table");
  if (!table) return;
  table.addEventListener("click", (event) => {
    const row = event.target.closest(".rule-row");
    if (!row) return;
    const item = ruleRowById(row.dataset.id);
    if (!item) return;
    if (event.target.closest(".rule-up") || event.target.closest(".rule-down")) {
      const index = app.ruleRows.indexOf(item);
      const target = index + (event.target.closest(".rule-up") ? -1 : 1);
      if (target < 0 || target >= app.ruleRows.length) return;
      app.ruleRows.splice(index, 1);
      app.ruleRows.splice(target, 0, item);
      renderRuleTable();
      return;
    }
    if (event.target.closest(".rule-del")) {
      app.ruleRows = app.ruleRows.filter((row) => row.id !== item.id);
      renderRuleTable();
    }
  });
  table.addEventListener("change", (event) => {
    const row = event.target.closest(".rule-row");
    if (!row) return;
    const item = ruleRowById(row.dataset.id);
    if (!item) return;
    if (event.target.classList.contains("rule-switch-check")) return;
    if (event.target.closest(".rule-switch")) {
      item.enabled = event.target.checked;
      row.classList.toggle("off", !item.enabled);
      return;
    }
    if (event.target.classList.contains("rule-kind")) {
      item.kind = event.target.value;
      renderRuleTable();
    } else if (event.target.classList.contains("rule-policy")) {
      item.policy = event.target.value;
    }
  });
  table.addEventListener("input", (event) => {
    const row = event.target.closest(".rule-row");
    if (!row) return;
    const item = ruleRowById(row.dataset.id);
    if (!item) return;
    if (event.target.classList.contains("rule-value")) item.value = event.target.value;
    if (event.target.classList.contains("rule-note")) item.note = event.target.value;
  });
}

function renderRules() {
  const mode = app.state?.settings?.mode || "rule";
  $$("#rule-mode-grid .mode-card").forEach((card) => {
    card.classList.toggle("active", card.dataset.mode === mode);
  });
  if (!app.settingsDirty) {
    app.ruleRows = loadRuleRows(app.state?.settings);
  }
  renderRuleTable();
}

const CORE_PROTOCOLS = [
  ["vless", "VLESS", true],
  ["vmess", "VMess", true],
  ["trojan", "Trojan", true],
  ["ss", "Shadowsocks", true],
  ["socks5", "Socks", true],
  ["http", "HTTP", true],
  ["hysteria2", "Hysteria2", false],
  ["tuic", "TUIC", false],
  ["wireguard", "WireGuard", false],
];

function renderCoreMap(settings) {
  const box = $("#core-map");
  if (!box) return;
  const map = settings.core_map || {};
  box.innerHTML = "";
  for (const [key, label, xrayOk] of CORE_PROTOCOLS) {
    const row = document.createElement("div");
    row.className = "core-row";
    const name = document.createElement("span");
    name.textContent = label;
    const select = document.createElement("select");
    select.className = "select";
    select.dataset.protocol = key;
    const options = [["auto", "自动"], ["mihomo", "mihomo"]];
    if (xrayOk) options.push(["xray", "Xray"]);
    for (const [value, text] of options) {
      const option = document.createElement("option");
      option.value = value;
      option.textContent = text;
      select.appendChild(option);
    }
    select.value = xrayOk ? map[key] || "auto" : map[key] === "xray" ? "auto" : map[key] || "auto";
    select.addEventListener("change", markSettingsDirty);
    row.append(name, select);
    box.appendChild(row);
  }
}

function collectCoreMap() {
  const map = {};
  $$("#core-map select").forEach((select) => {
    const value = select.value;
    if (value && value !== "auto") map[select.dataset.protocol] = value;
  });
  return map;
}


/**
 * v2rayN 路由设置里的「预定义规则集列表」：每一行是一整份分流规则，勾选即
 * 生效、同一时间只用一套。数量列由后端按真实生成的规则条数统计，不猜。
 */
const ROUTE_PRESETS = [
  { profile: "bypass", alias: "V4-绕过大陆(Whitelist)" },
  { profile: "blacklist", alias: "V4-黑名单(Blacklist)" },
  { profile: "global", alias: "V4-全局(Global)" },
];

/// 三档的语义，写在开关下方，和 v2rayN 列表里的「数量」一起给出口径。
const ROUTE_DESCS = {
  bypass: "国内直连，其余走代理",
  blacklist: "只有命中的规则走代理，其余直连",
  global: "除局域网和环回外全部走代理",
};

async function renderRouteTable() {
  const box = $("#route-table");
  const select = $("#set-route-profile");
  if (!box || !select) return;
  const current = select.value || "bypass";
  const counts = {};
  try {
    for (const row of await invoke("route_profiles")) counts[row.profile] = row.count;
    // route_profiles renders the stored settings; while the ad switch is
    // already toggled in the form the extra REJECT line has to be added here.
    const saved = !!(app.state && app.state.settings && app.state.settings.block_ads);
    const box_ads = $("#set-block-ads");
    const delta = (box_ads && box_ads.checked ? 1 : 0) - (saved ? 1 : 0);
    for (const key of Object.keys(counts)) counts[key] += delta;
  } catch (error) {
    counts.error = true;
  }
  box.innerHTML = ROUTE_PRESETS.map(
    (row) => `<div class="setting-row route-switch${row.profile === current ? " on" : ""}" data-profile="${row.profile}">
        <div class="setting-text">
          <div class="setting-title">${row.alias}</div>
          <div class="setting-desc">${ROUTE_DESCS[row.profile]} · ${counts[row.profile] ?? "--"} 条规则</div>
        </div>
        <div class="setting-ctrl"><input type="checkbox" class="checkbox"${row.profile === current ? " checked" : ""} /></div>
      </div>`,
  ).join("");
}

function ruleSetId() {
  return Math.random().toString(36).slice(2, 10);
}

function ruleSetRows() {
  if (!app.state || !app.state.settings) return [];
  if (!Array.isArray(app.state.settings.rule_sets)) app.state.settings.rule_sets = [];
  return app.state.settings.rule_sets;
}

function renderExtraRuleSets() {
  const box = $("#ruleset-extra");
  if (!box) return;
  const rows = ruleSetRows();
  if (!rows.length) {
    box.innerHTML = "";
    return;
  }
  const behaviorText = { domain: "域名", ipcidr: "IP 段", classical: "混合" };
  const policyText = { DIRECT: "直连", PROXY: "代理", REJECT: "拦截" };
  box.innerHTML = rows
    .map(
      (item, index) => `<div class="ruleset-extra-row${item.enabled ? " on" : ""}" data-index="${index}">
        <div class="ruleset-extra-main">
          <div class="ruleset-extra-title">${escapeHtml(item.alias || item.id)}</div>
          <div class="ruleset-extra-meta">${behaviorText[item.behavior] || "域名"} · ${policyText[item.policy] || "代理"}${item.interval_hours ? ` · 每 ${item.interval_hours} 小时更新` : " · 只拉一次"}</div>
          <div class="ruleset-extra-url mono">${escapeHtml(item.url)}</div>
        </div>
        <div class="setting-ctrl"><input type="checkbox" class="checkbox" data-action="toggle"${item.enabled ? " checked" : ""} /></div>
        <button class="icon-btn" data-action="remove" title="删除规则集">✕</button>
      </div>`,
    )
    .join("");
}

async function persistRuleSets(message) {
  const settings = { ...app.state.settings, rule_sets: ruleSetRows() };
  try {
    const result = await invoke("update_settings", { settings });
    app.state.settings = settings;
    if (result && result.restart_required) {
      $("#restart-banner").classList.remove("hidden");
    }
    toast(message, "info");
  } catch (error) {
    toast(String(error), "error");
    await refreshState().catch(() => {});
  }
  renderExtraRuleSets();
}

function openAddRuleSet() {
  openModal({
    title: "添加规则集",
    body: `
      <div class="field">
        <label>别名</label>
        <input class="input" id="rs-alias" placeholder="例如：自定义分流" />
      </div>
      <div class="field">
        <label>规则地址</label>
        <input class="input" id="rs-url" placeholder="https://…/rules.txt" />
        <div class="field-note">mihomo 会自己下载并缓存到数据目录 rulesets/ 下，地址必须是 http(s)。</div>
      </div>
      <div class="field">
        <label>类型</label>
        <select class="select" id="rs-behavior">
          <option value="domain">域名（domain）</option>
          <option value="ipcidr">IP 段（ipcidr）</option>
          <option value="classical">混合（classical）</option>
        </select>
      </div>
      <div class="field">
        <label>出站</label>
        <select class="select" id="rs-policy">
          <option value="PROXY">代理</option>
          <option value="DIRECT">直连</option>
          <option value="REJECT">拦截</option>
        </select>
      </div>
      <div class="field">
        <label>更新间隔（小时，0 表示只拉一次）</label>
        <input class="input" id="rs-interval" type="number" min="0" value="24" />
      </div>`,
    footer: `<button class="btn ghost" data-close>取消</button><button class="btn primary" id="rs-add-confirm">添加</button>`,
    onMount: (root) => {
      $("#rs-add-confirm", root).addEventListener("click", async () => {
        const url = $("#rs-url", root).value.trim();
        if (!/^https?:\/\//.test(url)) {
          toast("请输入有效的 http(s) 规则地址", "warn");
          return;
        }
        const alias = $("#rs-alias", root).value.trim() || `规则集 ${ruleSetRows().length + 1}`;
        ruleSetRows().push({
          id: ruleSetId(),
          alias,
          url,
          behavior: $("#rs-behavior", root).value,
          policy: $("#rs-policy", root).value,
          interval_hours: Number($("#rs-interval", root).value) || 0,
          enabled: true,
        });
        closeModal();
        await persistRuleSets(`已添加规则集「${alias}」，重启引擎后生效`);
      });
    },
  });
}

function openImportRuleSets() {
  openModal({
    title: "一键导入规则集",
    body: `
      <div class="field">
        <label>规则集清单</label>
        <textarea class="textarea" id="rs-import-text" spellcheck="false" placeholder='[
  {"alias":"大陆域名直连","url":"https://…/direct.txt","behavior":"domain","policy":"DIRECT","interval_hours":24},
  {"alias":"广告域名拦截","url":"https://…/reject.txt","behavior":"domain","policy":"REJECT","interval_hours":24}
]'></textarea>
        <div class="field-note">粘贴 JSON 数组，或选择本地 .json 文件。支持的字段：alias、url、behavior（domain/ipcidr/classical）、policy（PROXY/DIRECT/REJECT）、interval_hours。</div>
      </div>
      <div class="field">
        <label>从文件读取</label>
        <input class="input" id="rs-import-file" type="file" accept=".json,.txt,application/json,text/plain" />
      </div>`,
    footer: `<button class="btn ghost" data-close>取消</button><button class="btn primary" id="rs-import-confirm">导入</button>`,
    onMount: (root) => {
      $("#rs-import-file", root).addEventListener("change", async (event) => {
        const file = event.target.files && event.target.files[0];
        if (!file) return;
        $("#rs-import-text", root).value = await file.text();
      });
      $("#rs-import-confirm", root).addEventListener("click", async () => {
        const text = $("#rs-import-text", root).value.trim();
        if (!text) {
          toast("请粘贴规则集 JSON 或选择文件", "warn");
          return;
        }
        let parsed;
        try {
          parsed = JSON.parse(text);
        } catch (error) {
          toast(`JSON 解析失败：${error.message}`, "error");
          return;
        }
        const list = Array.isArray(parsed)
          ? parsed
          : parsed.rule_sets || parsed.rules || parsed.items || [];
        if (!Array.isArray(list) || !list.length) {
          toast("没有读到规则集条目", "warn");
          return;
        }
        const added = [];
        for (const item of list) {
          const url = String(item.url || "").trim();
          if (!/^https?:\/\//.test(url)) continue;
          ruleSetRows().push({
            id: ruleSetId(),
            alias: String(item.alias || item.name || `规则集 ${ruleSetRows().length + 1}`),
            url,
            behavior: ["domain", "ipcidr", "classical"].includes(item.behavior)
              ? item.behavior
              : "domain",
            policy: ["PROXY", "DIRECT", "REJECT"].includes(item.policy)
              ? item.policy
              : "PROXY",
            interval_hours: Number(item.interval_hours) || 0,
            enabled: true,
          });
          added.push(aliasName(item));
        }
        if (!added.length) {
          toast("清单里没有可用的 http(s) 规则地址", "warn");
          return;
        }
        closeModal();
        await persistRuleSets(`已导入 ${added.length} 个规则集，重启引擎后生效`);
      });
    },
  });
}

function aliasName(item) {
  return String(item.alias || item.name || "规则集");
}

function bindExtraRuleSets() {
  const box = $("#ruleset-extra");
  if (!box) return;
  box.addEventListener("change", async (event) => {
    const toggle = event.target.closest("[data-action='toggle']");
    if (!toggle) return;
    const row = toggle.closest(".ruleset-extra-row");
    const item = ruleSetRows()[Number(row.dataset.index)];
    if (!item) return;
    item.enabled = toggle.checked;
    row.classList.toggle("on", item.enabled);
    await persistRuleSets(`规则集已${item.enabled ? "启用" : "停用"}，重启引擎后生效`);
  });
  box.addEventListener("click", async (event) => {
    const remove = event.target.closest("[data-action='remove']");
    if (!remove) return;
    const row = remove.closest(".ruleset-extra-row");
    const index = Number(row.dataset.index);
    const item = ruleSetRows()[index];
    if (!item) return;
    ruleSetRows().splice(index, 1);
    renderExtraRuleSets();
    await persistRuleSets(`已删除规则集「${item.alias || item.id}」，重启引擎后生效`);
  });
  $("#ruleset-add").addEventListener("click", openAddRuleSet);
  $("#ruleset-import").addEventListener("click", openImportRuleSets);
}

function bindRouteTable() {
  // Delegated on document: the settings page and the switches are both rebuilt,
  // so per-element binding would go stale after a save. 三档互斥，点哪行就切到
  // 哪行，再点当前行不会关掉（v2rayN 的列表同样是单选）。
  document.addEventListener("click", (event) => {
    const target = event.target;
    if (!target || !target.closest) return;
    const routeRow = target.closest(".route-switch");
    if (!routeRow || !target.closest("#route-table")) return;
    const select = $("#set-route-profile");
    const profile = routeRow.dataset.profile;
    if (!select || !profile) return;
    if (select.value !== profile) {
      select.value = profile;
      markSettingsDirty();
    }
    // 重绘一次，把被点掉的勾选状态摆回来。
    renderRouteTable();
  renderExtraRuleSets();
  });
  document.addEventListener("change", (event) => {
    const target = event.target;
    if (target && target.id === "set-block-ads") renderRouteTable();
  });
}

function renderSettings() {
  if (!app.state || app.settingsDirty) return;
  const s = app.state.settings;
  $("#set-mixed-port").value = s.mixed_port;
  $("#set-controller-port").value = s.controller_port;
  $("#set-log-level").value = s.log_level;
  $("#set-allow-lan").checked = !!s.allow_lan;
  $("#set-ipv6").checked = !!s.ipv6;
  $("#set-engine-path").value = s.engine_path || "";
  $("#set-xray-enabled").checked = !!s.xray_enabled;
  $("#set-xray-path").value = s.xray_path || "";
  $("#set-xray-port").value = s.xray_port || 0;
  $("#set-test-url").value = s.test_url;
  $("#set-test-timeout").value = s.test_timeout_ms;
  $("#set-test-concurrency").value = s.test_concurrency;
  $("#set-info-url").value = s.current_info_url || "";
  $("#set-max-nodes").value = s.max_engine_nodes || 0;
  $("#set-theme").value = s.theme || "dark";
  syncThemeSeg(s.theme);
  $("#set-auto-connect").checked = !!s.auto_connect;
  $("#set-auto-launch").checked = !!s.auto_launch;
  $("#set-close-tray").checked = s.close_to_tray !== false;
  $("#set-tun").checked = !!s.tun_enable;
  $("#set-sub-interval").value = s.subscription_interval_hours || 6;
  $("#set-dns-direct").value = s.dns_direct || "";
  $("#set-dns-remote").value = s.dns_remote || "";
  $("#set-dns-bootstrap").value = s.dns_bootstrap || "";
  $("#set-block-aaaa").checked = s.block_aaaa !== false;
  syncAaaaState();
  // Older stores have no fake-ip fields at all: keep the engine defaults.
  $("#set-fake-ip").checked = s.fake_ip !== false;
  $("#set-fake-ip-range").value = s.fake_ip_range || "198.18.0.1/16";
  $("#set-fake-ip-filter").value = (s.fake_ip_filter || [])
    .filter((item) => !["*.lan", "*.local", "localhost.ptlogin2.qq.com"].includes(item))
    .join("\n");
  // Older stores only carry the boolean, so map it onto the three-state select.
  $("#set-presolve-mode").value = s.presolve_mode
    ? s.presolve_mode
    : s.outbound_presolve
      ? "hosts"
      : "off";
  $("#set-route-profile").value = s.route_profile || "bypass";
  $("#set-block-ads").checked = !!s.block_ads;
  renderRouteTable();
  $("#set-system-proxy-mode").value = s.system_proxy_mode || "off";
  $("#set-crash-dump").checked = !!s.crash_dump;
  $("#set-smart-select").value = s.smart_select || "latency";
  $("#set-speed-url").value = s.speed_test_url || "";
  $("#set-dns-hosts").value = (s.dns_hosts || []).join("\n");
  $("#set-proxy-bypass").value = s.proxy_bypass || "";
  $("#set-rule-resolve").value = s.rule_resolve || "ipifnonmatch";
  renderCoreMap(s);
  $("#settings-hint").textContent = "修改后点击保存。";
  refreshSysProxyState();
}

/// IE / WinINET 代理现状的一句话描述，首页开关和设置页共用。
function proxyDetailText(info) {
  if (!info) return "读取系统代理状态失败";
  if (info.autoConfig) return `⚠ PAC 脚本 ${info.autoConfig} 正在生效，浏览器不一定走代理`;
  if (!info.enable) return "当前直连：IE / 系统流量不经过代理";
  if (info.ours) {
    return info.listening
      ? `已走代理：127.0.0.1:${info.port}`
      : `⚠ 指向 127.0.0.1:${info.port}，端口没监听，会断网`;
  }
  if (info.dead) return `⚠ 指向 ${info.server}，端口没监听，浏览器会断网`;
  return `指向 ${info.server}（其他程序设置的）`;
}

async function refreshProxyDetail(info) {
  const sub = $("#sw-proxy-sub");
  if (!sub) return;
  try {
    sub.textContent = proxyDetailText(info || (await invoke("proxy_diagnose")));
  } catch (error) {
    sub.textContent = `读取代理状态失败：${error}`;
  }
}

async function refreshSysProxyState() {
  const el = $("#sysproxy-state");
  if (!el) return;
  try {
    const info = await invoke("proxy_diagnose");
    el.textContent = proxyDetailText(info) + (info.backup ? " · 保留了启用前的原值" : "");
    el.dataset.ours = info.enable && info.ours ? "1" : "";
    refreshProxyDetail(info);
  } catch (error) {
    el.textContent = `读取失败：${error}`;
  }
}

function renderAbout() {
  const state = app.state;
  if (!state) return;
  $("#app-version").textContent = `FluxTunnel v${state.version}`;
  $("#about-version").textContent = state.version;
  const engineEl = $("#about-engine");
  if (engineEl) {
    const engineName = state.engine?.engine_name || "mihomo";
    engineEl.textContent = state.engine?.version
      ? `${engineName} ${state.engine.version}`
      : `${engineName}（未连接）`;
  }
  $("#about-data").textContent = state.data_dir || "--";
  refreshXrayInfo().catch(() => {});
  renderInfoCards().catch(() => {});
}

function fmtInfoDuration(seconds) {
  if (!Number.isFinite(seconds) || seconds < 0) return "--";
  const days = Math.floor(seconds / 86400);
  const hours = Math.floor((seconds % 86400) / 3600);
  const minutes = Math.floor((seconds % 3600) / 60);
  const secs = Math.floor(seconds % 60);
  if (days > 0) return `${days} 天 ${hours} 小时`;
  if (hours > 0) return `${hours} 小时 ${minutes} 分`;
  if (minutes > 0) return `${minutes} 分 ${secs} 秒`;
  return `${secs} 秒`;
}

async function renderInfoCards() {
  const state = app.state;
  if (!state) return;
  const engine = state.engine || {};
  const running = Boolean(engine.started_at);
  $("#ci-kernel").textContent = engine.version
    ? `${engine.engine_name || "mihomo"} ${engine.version}`
    : running
      ? state.settings.xray_enabled
        ? "mihomo + xray（版本未知）"
        : "mihomo（版本未知）"
      : "未运行";
  $("#ci-port").textContent = String(engine.mixed_port || state.settings.mixed_port || "--");
  $("#ci-uptime").textContent = running
    ? fmtInfoDuration(Date.now() / 1000 - engine.started_at)
    : "--";
  try {
    const proxy = await invoke("system_proxy_status");
    $("#ci-proxy").textContent = proxy.enabled ? proxy.server : "未启用";
  } catch (error) {
    $("#ci-proxy").textContent = "--";
  }
  try {
    const profiles = await invoke("route_profiles");
    const active = profiles.find((item) => item.profile === state.settings.route_profile);
    $("#ci-rules").textContent = active ? String(active.count) : "--";
  } catch (error) {
    $("#ci-rules").textContent = "--";
  }
  if (!app.osInfo) {
    app.osInfo = await invoke("system_info").catch(() => null);
  }
  $("#si-os").textContent = app.osInfo?.os || "--";
  $("#si-autolaunch").textContent = state.settings.auto_launch ? "已开启" : "已关闭";
  $("#si-mode").textContent = state.settings.xray_enabled
    ? "内置内核 + Xray 侧车"
    : "内置内核（mihomo）";
  $("#si-updated").textContent = state.last_update_check
    ? new Date(state.last_update_check * 1000).toLocaleString()
    : "从未检查";
  const siVersion = $("#si-version");
  if (siVersion) siVersion.textContent = `v${state.version}`;
}

setInterval(() => {
  const state = app.state;
  const engine = state?.engine;
  const target = document.getElementById("ci-uptime");
  if (!target) return;
  target.textContent = engine?.started_at
    ? fmtInfoDuration(Date.now() / 1000 - engine.started_at)
    : "--";
}, 1000);

async function refreshXrayInfo() {
  const target = $("#about-xray");
  if (!target || !invoke) return;
  try {
    const info = await invoke("xray_info");
    if (!info.enabled) {
      target.textContent = "未启用";
    } else if (!info.available) {
      target.textContent = "已启用，但未找到 xray.exe";
    } else if (info.running) {
      target.textContent = `运行中（socks ${info.socks_port}）`;
    } else {
      target.textContent = `已启用（${info.path.split(/[\\/]/).pop()}）`;
    }
    target.title = info.path || "";
  } catch (error) {
    target.textContent = "--";
  }
}

function applyTheme(theme) {
  document.body.dataset.theme = theme === "light" ? "light" : "dark";
}

const ACCENT_KEY = "flux-accent";

function applyAccent(color, deep) {
  if (!color) return;
  document.body.style.setProperty("--accent", color);
  document.body.style.setProperty("--accent-deep", deep || color);
  try {
    localStorage.setItem(ACCENT_KEY, JSON.stringify([color, deep || color]));
  } catch (e) {}
  document.querySelectorAll("#accent-swatches .swatch").forEach((b) => {
    b.classList.toggle("on", b.dataset.color === color);
  });
}

function initAccent() {
  let saved = null;
  try {
    saved = JSON.parse(localStorage.getItem(ACCENT_KEY) || "null");
  } catch (e) {}
  if (Array.isArray(saved) && saved[0]) applyAccent(saved[0], saved[1]);
}

function syncThemeSeg(theme) {
  const v = theme === "light" ? "light" : "dark";
  document.querySelectorAll("#theme-seg .seg-btn").forEach((b) => {
    b.classList.toggle("on", b.dataset.themeVal === v);
  });
}

document.querySelectorAll("#theme-seg .seg-btn").forEach((btn) => {
  btn.addEventListener("click", () => {
    const v = btn.dataset.themeVal;
    $("#set-theme").value = v;
    applyTheme(v);
    syncThemeSeg(v);
    $("#settings-hint").textContent = "有未保存的修改。";
  });
});

document.querySelectorAll("#accent-swatches .swatch").forEach((btn) => {
  btn.addEventListener("click", () => {
    applyAccent(btn.dataset.color, btn.dataset.deep);
  });
});

initAccent();
syncThemeSeg(document.body.dataset.theme);

/* ------------------------------------------------------------------ */
/* navigation                                                          */
/* ------------------------------------------------------------------ */

const PAGE_META = {
  home: ["首页", "OVERVIEW"],
  proxies: ["代理节点", "PROXIES"],
  subscriptions: ["订阅", "SUBSCRIPTIONS"],
  connections: ["连接", "CONNECTIONS"],
  rules: ["规则", "ROUTING"],
  logs: ["日志", "LOGS"],
  tests: ["解锁测试", "UNLOCK"],
  settings: ["设置", "SETTINGS"],
};

function goto(page) {
  if (!PAGE_META[page]) return;
  app.page = page;
  const scroller = document.querySelector(".content");
  if (scroller) scroller.scrollTop = 0;
  $$(".nav-item").forEach((item) => item.classList.toggle("active", item.dataset.page === page));
  $$(".page").forEach((section) => section.classList.toggle("active", section.id === `page-${page}`));
  const [title, eyebrow] = PAGE_META[page];
  $("#page-title").textContent = title;
  $("#page-eyebrow").textContent = eyebrow;
  if (page === "proxies" && app.nodeList) app.nodeList.ensureLoaded();
  if (page === "connections") loadConnections();
  if (page === "settings") refreshSysProxyState();
  if (page === "logs") renderLogs();
  if (page === "tests") renderUnlock();
}

function bindNavigation() {
  $$(".nav-item").forEach((item) => item.addEventListener("click", () => goto(item.dataset.page)));
  $("#go-proxies").addEventListener("click", () => goto("proxies"));
  $("#empty-go-sub").addEventListener("click", () => goto("subscriptions"));
  const topSettings = $("#top-settings");
  if (topSettings) topSettings.addEventListener("click", () => goto("settings"));
  bindConnections();
  bindUnlock();
}

/* ------------------------------------------------------------------ */
/* home actions                                                        */
/* ------------------------------------------------------------------ */

function bindHome() {
  $("#connect-btn").addEventListener("click", toggleEngine);
  $("#top-toggle").addEventListener("click", toggleEngine);
  $("#quick-test").addEventListener("click", testAndSelectFastest);
  $("#home-exit-ip").addEventListener("click", refreshExitInfo);
  $("#quick-update").addEventListener("click", () => refreshAllSubscriptions(false));
  $("#refresh-all-direct")?.addEventListener("click", () => refreshAllSubscriptions(false));
  $("#refresh-all-proxy")?.addEventListener("click", () => {
    if (!engineRunning()) {
      toast("通过代理更新需要先启动引擎", "warn");
      return;
    }
    refreshAllSubscriptions(true);
  });
  $("#quick-restart").addEventListener("click", restartEngine);
  $("#quick-export").addEventListener("click", exportConfig);
  $("#quick-data").addEventListener("click", openDataDir);
  $("#open-data").addEventListener("click", openDataDir);
  $("#quit-app").addEventListener("click", quitApp);

  $$("#mode-segmented button").forEach((button) => {
    button.addEventListener("click", async () => {
      try {
        await invoke("set_mode", { mode: button.dataset.mode });
        app.state.settings.mode = button.dataset.mode;
        renderHome();
        renderRules();
        toast(`已切换到${button.textContent}模式`);
      } catch (error) {
        toast(String(error), "error");
      }
    });
  });

  $("#sw-system-proxy").addEventListener("change", async (event) => {
    const enabled = event.target.checked;
    event.target.disabled = true;
    try {
      const result = await invoke("set_system_proxy", { enabled });
      app.state.settings.system_proxy = enabled;
      toast(result?.message || (enabled ? "已走代理" : "已切回直连"), "success");
      refreshProxyDetail();
      if (app.page === "settings") refreshSysProxyState();
    } catch (error) {
      event.target.checked = !enabled;
      toast(String(error), "error");
    } finally {
      event.target.disabled = false;
      renderHome();
    }
  });

  $("#sw-tun").addEventListener("change", async (event) => {
    const enabled = event.target.checked;
    event.target.disabled = true;
    toast(enabled ? "正在启用 TUN 并重启引擎…" : "正在关闭 TUN 并重启引擎…", "warn", 4000);
    try {
      await invoke("set_tun", { enabled });
      app.state.settings.tun_enable = enabled;
      toast(enabled ? "TUN 已启用" : "TUN 已关闭", "success");
      await refreshState();
    } catch (error) {
      event.target.checked = !enabled;
      toast(String(error), "error");
    } finally {
      event.target.disabled = false;
      renderHome();
    }
  });

  $("#sw-auto-connect").addEventListener("change", async (event) => {
    const enabled = event.target.checked;
    app.state.settings.auto_connect = enabled;
    try {
      await invoke("update_settings", { settings: app.state.settings });
      toast(enabled ? "已开启自动连接" : "已关闭自动连接");
    } catch (error) {
      toast(String(error), "error");
    }
  });
}

async function toggleEngine() {
  if (engineStarting()) return;
  try {
    if (engineRunning()) {
      await invoke("stop_engine");
      toast("引擎已停止");
    } else {
      toast("正在启动引擎…", "warn", 2500);
      await invoke("start_engine");
    }
    await refreshState();
  } catch (error) {
    toast(String(error), "error");
  }
}

async function testAndSelectFastest() {
  if (!engineRunning()) {
    toast("请先连接引擎", "warn");
    return;
  }
  // Prefer the list the user is actually looking at (respects search / filter);
  // fall back to the first nodes of the store when the node list is not loaded.
  const visible = [...app.nodeList.visible()].slice(0, 500).map((node) => node.id);
  toast(
    visible.length
      ? `正在测速当前列表前 ${visible.length} 个节点并自动选择最快…`
      : "正在测速前 200 个节点并自动选择最快…",
    "warn",
    3000,
  );
  try {
    const ids = visible.length ? visible : await invoke("node_ids", { query: { limit: 200 } });
    app.autoSelectAfterTest = true;
    await startTests(ids);
  } catch (error) {
    app.autoSelectAfterTest = false;
    toast(String(error), "error");
  }
}

async function refreshAllSubscriptions(viaProxy = false) {
  toast(viaProxy ? "正在通过代理更新订阅…" : "正在更新订阅…", "warn", 3000);
  try {
    const reports = await invoke("refresh_all", { viaProxy });
    const total = reports.reduce((sum, report) => sum + report.node_count, 0);
    toast(`订阅更新完成，共 ${fmtNum(total)} 个节点`, "success");
    await refreshState();
    app.nodeList?.reload();
    markRestartNeeded("订阅已更新，重启引擎后新的节点列表才会生效。");
  } catch (error) {
    toast(String(error), "error");
  }
}

async function restartEngine() {
  toast("正在重启引擎…", "warn", 3000);
  try {
    await invoke("restart_engine");
    await refreshState();
    toast("引擎已重启", "success");
  } catch (error) {
    toast(String(error), "error", 5000);
  }
}

// Node list changed (subscription refreshed / imported / deleted): the running
// engine still holds the previous configuration, so advertise a restart.
function markRestartNeeded(message) {
  if (!engineRunning()) return;
  const banner = $("#restart-banner");
  const label = banner?.querySelector("span");
  if (label && message) label.textContent = message;
  banner?.classList.remove("hidden");
}

async function exportConfig() {
  try {
    const path = await invoke("export_config");
    toast(`配置已导出到 ${path}`, "success", 5000);
  } catch (error) {
    toast(String(error), "error");
  }
}

async function openDataDir() {
  try {
    await invoke("open_data_dir");
  } catch (error) {
    toast(String(error), "error");
  }
}

async function quitApp() {
  try {
    await invoke("quit_app");
  } catch {
    window.close();
  }
}

/* ------------------------------------------------------------------ */
/* proxy list                                                          */
/* ------------------------------------------------------------------ */

function currentQuery() {
  return {
    search: $("#node-search").value.trim(),
    protocol: $("#filter-protocol").value,
    subscription: "",
    status: $("#filter-status").value,
    sort: $("#sort-by").value,
    favorites_only: $("#fav-filter").classList.contains("active"),
    offset: 0,
    limit: PAGE_SIZE,
  };
}

class NodeList {
  constructor() {
    this.scroll = $("#node-scroll");
    this.rows = $("#node-rows");
    this.spacer = $("#node-spacer");
    this.cache = new Map();
    this.total = 0;
    this.query = {};
    this.pending = new Set();
    this.generation = 0;
    this.loaded = false;
    this.frame = null;
    this.selection = new Set();
    this.anchor = null;
    this.scroll.addEventListener("scroll", () => this.onScroll(), { passive: true });
    this.rows.addEventListener("click", (event) => this.onClick(event));
    this.rows.addEventListener("dblclick", (event) => this.onDoubleClick(event));
    this.rows.addEventListener("contextmenu", (event) => this.onContextMenu(event));
    document.addEventListener("click", (event) => {
      if (!event.target.closest("#node-ctx")) closeNodeMenu();
    });
    document.addEventListener("keydown", (event) => {
      if (event.key === "Escape") closeNodeMenu();
    });
    window.addEventListener("resize", () => this.queueRender());
  }

  ensureLoaded() {
    if (!this.loaded) this.reload();
  }

  // Rows currently held client-side for this list (respects search and filters
  // as applied by the last query).
  visible() {
    return [...this.cache.values()].filter(Boolean);
  }

  reload() {
    this.loaded = true;
    this.query = currentQuery();
    this.cache.clear();
    this.pending.clear();
    this.selection.clear();
    this.anchor = null;
    this.total = 0;
    this.generation++;
    this.scroll.scrollTop = 0;
    this.spacer.style.height = "0px";
    this.rows.innerHTML = "";
    $("#node-empty").classList.add("hidden");
    this.fetchPage(0);
  }

  async fetchPage(pageIndex) {
    if (pageIndex < 0 || this.pending.has(pageIndex)) return;
    const generation = this.generation;
    this.pending.add(pageIndex);
    try {
      const result = await invoke("query_nodes", {
        query: { ...this.query, offset: pageIndex * PAGE_SIZE, limit: PAGE_SIZE },
      });
      if (generation !== this.generation) return;
      this.total = result.total;
      result.items.forEach((item, index) => this.cache.set(result.offset + index, item));
      $("#node-empty").classList.toggle("hidden", this.total > 0);
      if (this.total === 0) {
        $("#node-empty").querySelector(".empty-title").textContent = "没有匹配的节点";
        $("#node-empty").querySelector(".empty-sub").textContent = "尝试调整搜索条件或过滤器";
      }
      this.render();
      this.updateSummary();
    } catch (error) {
      $("#node-empty").classList.remove("hidden");
      $("#node-empty").querySelector(".empty-title").textContent = "节点加载失败";
      $("#node-empty").querySelector(".empty-sub").textContent = String(error);
    } finally {
      this.pending.delete(pageIndex);
    }
  }

  queueRender() {
    if (this.frame) return;
    this.frame = requestAnimationFrame(() => {
      this.frame = null;
      this.render();
    });
  }

  render() {
    if (!this.total) {
      this.spacer.style.height = "0px";
      this.rows.innerHTML = "";
      this.selection.clear();
      this.updateSummary();
      return;
    }
    const scrollTop = this.scroll.scrollTop;
    const viewport = this.scroll.clientHeight || 600;
    const first = Math.max(0, Math.floor(scrollTop / ROW_HEIGHT) - 6);
    const last = Math.min(this.total, Math.ceil((scrollTop + viewport) / ROW_HEIGHT) + 6);
    this.spacer.style.height = `${this.total * ROW_HEIGHT}px`;
    let html = "";
    const missing = new Set();
    for (let index = first; index < last; index++) {
      const node = this.cache.get(index);
      if (!node) {
        missing.add(Math.floor(index / PAGE_SIZE));
        const top = index * ROW_HEIGHT;
        html += `<div class="node-row" style="top:${top}px"><div class="node-radio"></div><div class="node-main"><div class="node-skeleton" style="position:relative;top:0;left:0;width:45%"></div></div></div>`;
        continue;
      }
      html += this.rowHtml(node, index);
    }
    this.rows.innerHTML = html;
    missing.forEach((page) => this.fetchPage(page));
    this.updateSummary(this.selection.size || undefined);
  }

  rowHtml(node, index) {
    const selected = app.state?.selected_node === node.id;
    const multi = this.selection.has(node.id);
    const flag = nodeFlag(node);
    const latency = latencyText(node.latency_ms);
    const latencyClassValue = latencyClass(node.latency_ms);
    const unsupported = !node.supported ? '<span class="node-unsupported">不支持</span>' : "";
    return `
      <div class="node-row ${selected ? "selected" : ""} ${multi ? "multi-selected" : ""}" data-id="${node.id}" data-index="${index}" style="top:${index * ROW_HEIGHT}px">
        <div class="node-radio"></div>
        <div class="node-main">
          <div class="node-name">${flag ? `<span>${flag}</span>` : ""}<span>${escapeHtml(node.name)}</span>${unsupported}</div>
          <div class="node-sub">${escapeHtml(node.server)}:${node.port}</div>
        </div>
        <div><span class="proto ${node.protocol}">${protoLabel(node.protocol)}</span></div>
        <div class="node-addr">${escapeHtml(node.server)}:${node.port}</div>
        <div class="cell-latency"><span class="latency-pill ${latencyClassValue}">${latency}</span></div>
        <div class="cell-speed"><span class="node-speed ${node.speed_bps >= 1024 * 1024 ? "fast" : ""}">${speedText(node.speed_bps)}</span></div>
        <div class="cell-star"><button class="star ${node.favorite ? "on" : ""}" data-action="favorite" data-id="${node.id}" title="收藏">${node.favorite ? "★" : "☆"}</button></div>
      </div>`;
  }

  updateSummary(selectedCount) {
    const base = `共 ${fmtNum(this.total)} 个节点${this.query.search ? `（搜索：${this.query.search}）` : ""}`;
    $("#node-summary").textContent = selectedCount ? `${base} · 已选 ${selectedCount}` : base;
  }

  async onClick(event) {
    const star = event.target.closest('[data-action="favorite"]');
    if (star) {
      event.stopPropagation();
      const id = Number(star.dataset.id);
      const node = [...this.cache.values()].find((item) => item.id === id);
      const next = !(node?.favorite);
      try {
        await invoke("set_favorite", { id, favorite: next });
        if (node) node.favorite = next;
        star.classList.toggle("on", next);
        star.textContent = next ? "★" : "☆";
      } catch (error) {
        toast(String(error), "error");
      }
      return;
    }
    const row = event.target.closest(".node-row");
    if (!row) return;
    const id = Number(row.dataset.id);
    const index = Number(row.dataset.index);
    closeNodeMenu();
    if (event.ctrlKey || event.metaKey) {
      if (this.selection.has(id)) this.selection.delete(id);
      else this.selection.add(id);
      this.anchor = index;
    } else if (event.shiftKey && this.anchor !== null) {
      const from = Math.min(this.anchor, index);
      const to = Math.max(this.anchor, index);
      this.selection.clear();
      for (let i = from; i <= to; i++) {
        const node = this.cache.get(i);
        if (node) this.selection.add(node.id);
      }
    } else {
      this.selection.clear();
      this.selection.add(id);
      this.anchor = index;
    }
    this.updateSelectionStyles();
    const count = this.selection.size;
    this.updateSummary(count);
  }

  async onDoubleClick(event) {
    if (event.target.closest('[data-action="favorite"]')) return;
    const row = event.target.closest(".node-row");
    if (!row) return;
    await this.selectNode(Number(row.dataset.id));
  }

  onContextMenu(event) {
    const row = event.target.closest(".node-row");
    if (!row) return;
    event.preventDefault();
    const id = Number(row.dataset.id);
    if (!this.selection.has(id)) {
      this.selection.clear();
      this.selection.add(id);
      this.anchor = Number(row.dataset.index);
    }
    this.updateSelectionStyles();
    this.updateSummary(this.selection.size);
    openNodeMenu(event.clientX, event.clientY, [...this.selection]);
  }

  updateSelectionStyles() {
    const rows = this.rows.querySelectorAll(".node-row");
    rows.forEach((row) => {
      const id = Number(row.dataset.id);
      row.classList.toggle("multi-selected", this.selection.has(id));
    });
  }

  async selectNode(id) {
    try {
      await invoke("select_node", { id });
      app.state.selected_node = id;
      await refreshSelected(true);
      renderHome();
      this.render();
      refreshExitInfo();
      toast(`已选择 ${app.selected?.name || "节点"}`, "success", 1800);
    } catch (error) {
      toast(String(error), "error");
    }
  }

  onScroll() {
    closeNodeMenu();
    this.queueRender();
  }
}

/* ------------------------------------------------------------------ */
/* node context menu                                                   */
/* ------------------------------------------------------------------ */

let nodeMenuEl = null;

function closeNodeMenu() {
  if (nodeMenuEl) {
    nodeMenuEl.remove();
    nodeMenuEl = null;
  }
}

function openNodeMenu(x, y, ids) {
  closeNodeMenu();
  const el = document.createElement("div");
  el.className = "ctx-menu";
  el.id = "node-ctx";
  el.innerHTML = `
    <button data-act="activate">设为活动</button>
    <button data-act="copy">复制分享链接</button>
    <div class="ctx-sep"></div>
    <button data-act="delete" class="danger">移除所选（${ids.length}）</button>
    <button data-act="prune" class="danger">按测试结果移除无效</button>
    <div class="ctx-sep"></div>
    <button data-act="test-tcp">测试延迟（多选）</button>
    <button data-act="test-conn">测试真连接延迟（多选）</button>
    <button data-act="speed">测试速度（多选）</button>
    <button data-act="sort-result">按测试结果排序</button>
    <div class="ctx-sep"></div>
    <button data-act="select-all">全选</button>
    <button data-act="fav">收藏 / 取消收藏</button>
    <button data-act="pin">置顶</button>`;
  el.style.left = "0px";
  el.style.top = "0px";
  document.body.appendChild(el);
  const width = el.offsetWidth;
  const height = el.offsetHeight;
  const left = Math.max(8, Math.min(x, window.innerWidth - width - 8));
  const top = Math.max(8, Math.min(y, window.innerHeight - height - 8));
  el.style.left = `${left}px`;
  el.style.top = `${top}px`;
  nodeMenuEl = el;
  el.addEventListener("click", (event) => {
    const button = event.target.closest("button[data-act]");
    if (!button) return;
    const act = button.dataset.act;
    closeNodeMenu();
    runNodeAction(act, ids);
  });
}

async function copyText(text) {
  try {
    await navigator.clipboard.writeText(text);
    return;
  } catch (error) {
    // WebView may deny the async clipboard API; fall back to the old path.
  }
  const area = document.createElement("textarea");
  area.value = text;
  area.style.position = "fixed";
  area.style.opacity = "0";
  document.body.appendChild(area);
  area.select();
  document.execCommand("copy");
  area.remove();
}

async function runNodeAction(act, ids) {
  const first = ids[0];
  const list = app.nodeList;
  try {
    if (act === "activate") {
      await list.selectNode(first);
      return;
    }
    if (act === "test") {
      startTests(ids, "latency");
      return;
    }
    if (act === "test-tcp") {
      const count = await invoke("tcp_latency", { ids });
      toast(`开始 TCP 延迟测试：${count} 个节点`, "success", 3000);
      return;
    }
    if (act === "test-conn") {
      startTests(ids, "latency");
      return;
    }
    if (act === "speed") {
      startTests(ids, "speed");
      return;
    }
    if (act === "prune") {
      const removed = await invoke("delete_dead_nodes", {
        query: { ...list.query, status: "dead", limit: 0 },
      });
      list.selection.clear();
      list.reload();
      toast(
        removed ? `已移除 ${removed} 个无效节点` : "没有已测过且无效的节点",
        removed ? "success" : "warn",
      );
      return;
    }
    if (act === "sort-result") {
      const select = $("#sort-by");
      if (select) {
        if (![...select.options].some((option) => option.value === "latency")) {
          const option = document.createElement("option");
          option.value = "latency";
          option.textContent = "延迟";
          select.appendChild(option);
        }
        select.value = "latency";
      }
      list.reload();
      toast("已按测试结果（延迟）排序", "success");
      return;
    }
    if (act === "select-all") {
      const all = await invoke("node_ids", { query: { ...list.query, limit: 0 } });
      list.selection.clear();
      for (const id of all) list.selection.add(id);
      list.render();
      toast(`已全选 ${all.length} 个节点`, "success");
      return;
    }
    if (act === "copy") {
      const links = await invoke("node_share_links", { ids });
      if (!links.length) {
        toast("这些节点没有可复制的分享链接", "warn");
        return;
      }
      await copyText(links.join("\n"));
      toast(`已复制 ${links.length} 条分享链接`, "success");
      return;
    }
    if (act === "fav") {
      const current = [...list.cache.values()].filter((node) => ids.includes(node.id));
      const allFav = current.length > 0 && current.every((node) => node.favorite);
      for (const id of ids) {
        await invoke("set_favorite", { id, favorite: !allFav });
      }
      list.reload();
      toast(allFav ? "已取消收藏" : `已收藏 ${ids.length} 个节点`, "success");
      return;
    }
    if (act === "pin") {
      await invoke("pin_nodes", { ids });
      list.reload();
      toast("已置顶", "success");
      return;
    }
    if (act === "delete") {
      const yes = window.confirm(`确定删除选中的 ${ids.length} 个节点？此操作不可撤销。`);
      if (!yes) return;
      const removed = await invoke("delete_nodes", { ids });
      list.selection.clear();
      list.reload();
      toast(`已删除 ${removed} 个节点`, "success");
      return;
    }
  } catch (error) {
    toast(String(error), "error");
  }
}

function bindProxyToolbar() {
  let timer = null;
  $("#node-search").addEventListener("input", () => {
    clearTimeout(timer);
    timer = setTimeout(() => app.nodeList.reload(), 220);
  });
  ["#filter-protocol", "#filter-status", "#sort-by"].forEach((selector) => {
    $(selector).addEventListener("change", () => app.nodeList.reload());
  });
  $("#fav-filter").addEventListener("click", () => {
    $("#fav-filter").classList.toggle("active");
    app.nodeList.reload();
  });
  $("#test-visible").addEventListener("click", () => {
    const ids = [...app.nodeList.cache.values()].slice(0, 500).map((node) => node.id);
    if (!ids.length) {
      toast("当前列表没有可测速的节点", "warn");
      return;
    }
    startTests(ids, "latency");
  });
  $("#test-speed-visible").addEventListener("click", () => {
    const ids = [...app.nodeList.cache.values()].slice(0, 500).map((node) => node.id);
    if (!ids.length) {
      toast("当前列表没有可测速的节点", "warn");
      return;
    }
    startTests(ids, "speed");
  });
  $("#test-fastest").addEventListener("click", testAndSelectFastest);
  $("#test-all").addEventListener("click", async () => {
    if (app.testing) {
      toast("正在测速中，请稍候", "warn");
      return;
    }
    if (!engineRunning()) {
      toast("请先连接引擎再测速", "warn");
      return;
    }
    try {
      // limit 0 = every node in the store, no 200 / 500 cap.
      const ids = await invoke("node_ids", { query: { limit: 0 } });
      if (!ids.length) {
        toast("没有可测速的节点", "warn");
        return;
      }
      toast(
        `全量测速：${ids.length} 个节点（耗时取决于设置里的并发数，可点「取消测速」中断）`,
        "warn",
        4000,
      );
      await startTests(ids, "latency");
    } catch (error) {
      toast(String(error), "error");
    }
  });
  $("#test-cancel").addEventListener("click", async () => {
    try {
      await invoke("cancel_tests");
      toast("已请求取消，正在结束已发出的请求…", "warn", 2500);
    } catch (error) {
      toast(String(error), "error");
    }
  });
}

async function startTests(ids, mode = "latency") {
  if (app.testing) {
    toast("正在测速中，请稍候", "warn");
    return;
  }
  if (!engineRunning()) {
    toast("请先连接引擎再测速", "warn");
    return;
  }
  if (!ids.length) {
    toast("没有可测速的节点", "warn");
    return;
  }
  try {
    const count = await invoke("test_delays", { ids, mode });
    if (!count) {
      toast("没有可测速的节点", "warn");
    }
  } catch (error) {
    toast(String(error), "error");
  }
}

function updateTestProgress() {
  const element = $("#test-progress");
  if (!app.testing) {
    element.textContent = "";
    return;
  }
  element.textContent = app.testTotal
    ? `测速中 ${app.testDone} / ${app.testTotal}`
    : "测速中…";
}

/* ------------------------------------------------------------------ */
/* subscriptions                                                       */
/* ------------------------------------------------------------------ */

function bindSubscriptions() {
  $("#add-sub-btn").addEventListener("click", openAddSubscription);
  $("#import-file-btn").addEventListener("click", () => $("#import-file").click());
  $("#import-file").addEventListener("change", async (event) => {
    const file = event.target.files?.[0];
    event.target.value = "";
    if (!file) return;
    try {
      toast(`正在解析 ${file.name}…`, "warn", 3000);
      const content = await file.text();
      const report = await invoke("import_subscription", {
        name: file.name.replace(/\.[^.]+$/, ""),
        content,
      });
      toast(`导入完成：${fmtNum(report.node_count)} 个节点`, "success");
      await refreshState();
      app.nodeList?.reload();
      markRestartNeeded("已导入新节点，重启引擎后才会加载到代理内核。");
    } catch (error) {
      toast(String(error), "error", 6000);
    }
  });

  $("#sub-list").addEventListener("click", async (event) => {
    const button = event.target.closest("[data-sub-action]");
    if (!button) return;
    const card = button.closest("[data-sub-id]");
    const id = card?.dataset.subId;
    const action = button.dataset.subAction;
    if (!id) return;
    if (action === "update" || action === "update-proxy") {
      const viaProxy = action === "update-proxy";
      if (viaProxy && !engineRunning()) {
        toast("通过代理更新需要先启动引擎", "warn");
        return;
      }
      button.disabled = true;
      button.textContent = viaProxy ? "代理更新中…" : "更新中…";
      try {
        const report = await invoke("update_subscription", { id, viaProxy });
        toast(`更新完成：${fmtNum(report.node_count)} 个节点`, "success");
        await refreshState();
        app.nodeList?.reload();
        markRestartNeeded("订阅内容已变化，重启引擎后新的节点列表才会生效。");
      } catch (error) {
        toast(String(error), "error", 6000);
      } finally {
        button.disabled = false;
        button.textContent = viaProxy ? "代理更新" : "更新";
      }
    } else if (action === "copy") {
      const sub = app.state.subscriptions.find((item) => item.id === id);
      if (sub) {
        await navigator.clipboard.writeText(sub.url).then(
          () => toast("链接已复制", "success"),
          () => toast("复制失败", "error")
        );
      }
    } else if (action === "delete") {
      const sub = app.state.subscriptions.find((item) => item.id === id);
      const confirmed = await confirmDialog("删除订阅", `确定删除「${sub?.name || id}」及其节点吗？`);
      if (!confirmed) return;
      try {
        await invoke("delete_subscription", { id });
        toast("订阅已删除", "success");
        await refreshState();
        app.nodeList?.reload();
        markRestartNeeded("节点列表已变化，重启引擎后代理内核才会同步。");
      } catch (error) {
        toast(String(error), "error");
      }
    }
  });
}

function openAddSubscription() {
  const body = `
    <div class="field">
      <label>订阅名称</label>
      <input class="input" id="modal-sub-name" placeholder="例如：免费节点聚合" />
    </div>
    <div class="field">
      <label>订阅链接</label>
      <input class="input" id="modal-sub-url" placeholder="https://…/sub.txt" />
      <div class="field-note">支持 Base64 / 明文 / Clash YAML 节点列表。推荐链接：
        <a href="#" id="use-default-sub" style="color:var(--accent)">使用 free-node-aggregator</a>
      </div>
    </div>
    <div class="field">
      <label>自动更新间隔（小时，0 表示关闭）</label>
      <input class="input" id="modal-sub-interval" type="number" min="0" max="168" value="6" />
    </div>`;
  openModal({
    title: "添加订阅",
    body,
    footer: `<button class="btn ghost" data-close>取消</button><button class="btn primary" id="modal-add-confirm">添加并更新</button>`,
    onMount: (root) => {
      $("#use-default-sub", root).addEventListener("click", (event) => {
        event.preventDefault();
        $("#modal-sub-url", root).value =
          "https://raw.githubusercontent.com/mcajun87/free-node-aggregator/main/sub/sub.txt";
        $("#modal-sub-name", root).value = "免费节点聚合";
      });
      $("#modal-add-confirm", root).addEventListener("click", async () => {
        const name = $("#modal-sub-name", root).value.trim() || "新订阅";
        const url = $("#modal-sub-url", root).value.trim();
        const interval = Number($("#modal-sub-interval", root).value) || 6;
        if (!/^https?:\/\//.test(url)) {
          toast("请输入有效的 http(s) 订阅链接", "warn");
          return;
        }
        const button = $("#modal-add-confirm", root);
        button.disabled = true;
        button.textContent = "添加中…";
        try {
          await invoke("add_subscription", { name, url, autoUpdateHours: interval });
          closeModal();
          toast("订阅已添加，正在后台拉取…", "success");
          await refreshState();
        } catch (error) {
          button.disabled = false;
          button.textContent = "添加并更新";
          toast(String(error), "error");
        }
      });
    },
  });
}

/* ------------------------------------------------------------------ */
/* rules / settings                                                    */
/* ------------------------------------------------------------------ */

function bindRules() {
  bindRuleTable();
  $$("#rule-mode-grid .mode-card").forEach((card) => {
    card.addEventListener("click", async () => {
      try {
        await invoke("set_mode", { mode: card.dataset.mode });
        app.state.settings.mode = card.dataset.mode;
        renderRules();
        renderHome();
        toast("模式已切换");
      } catch (error) {
        toast(String(error), "error");
      }
    });
  });
  $("#rule-add").addEventListener("click", () => {
    if (!app.ruleRows) app.ruleRows = loadRuleRows(app.state?.settings);
    app.ruleRows.push({ id: ruleRowId(), kind: "DOMAIN-SUFFIX", value: "", policy: "PROXY", note: "", enabled: true });
    renderRuleTable();
  });
  $("#save-rules").addEventListener("click", async () => {
    if (!app.state) return;
    const rows = (app.ruleRows || []).filter((row) => row.value.trim());
    const bad = rows.find((row) => row.kind !== "RAW" && (row.value.includes(",") || (row.kind.startsWith("IP-CIDR") && !row.value.includes("/"))));
    if (bad) {
      toast(bad.kind.startsWith("IP-CIDR") ? "IP 网段要写成 1.2.3.0/24 这种带掩码的形式" : "规则内容里不能有英文逗号", "error");
      return;
    }
    const custom = rows.map(ruleRowLine);
    const customRuleRows = rows.map(({ kind, value, policy, note, enabled }) => ({ kind, value: value.trim(), policy, note, enabled }));
    try {
      const result = await invoke("update_settings", {
        settings: { ...app.state.settings, custom_rules: [], custom_rule_rows: customRuleRows },
      });
      app.state.settings.custom_rules = [];
      app.state.settings.custom_rule_rows = customRuleRows;
      app.settingsDirty = false;
      toast(`规则已保存（${custom.length} 条）`, "success");
      if (result.restart_required) $("#restart-banner").classList.remove("hidden");
    } catch (error) {
      toast(String(error), "error");
    }
  });
}

function syncAaaaState() {
  const ipv6 = $("#set-ipv6").checked;
  const aaaa = $("#set-block-aaaa");
  // 启用 IPv6 时不能再阻止 AAAA，否则 IPv6 等于没开。
  if (ipv6) aaaa.checked = false;
  aaaa.disabled = ipv6;
}

function markSettingsDirty() {
  app.settingsDirty = true;
  $("#settings-hint").textContent = "有未保存的修改。";
}

function bindSettings() {
  $$(
    "#set-mixed-port,#set-controller-port,#set-log-level,#set-allow-lan,#set-ipv6,#set-engine-path,#set-xray-enabled,#set-xray-path,#set-xray-port,#set-test-url,#set-test-timeout,#set-test-concurrency,#set-info-url,#set-max-nodes,#set-theme,#set-auto-connect,#set-auto-launch,#set-tun,#set-close-tray,#set-sub-interval,#set-dns-direct,#set-dns-remote,#set-dns-bootstrap,#set-block-aaaa,#set-fake-ip,#set-fake-ip-range,#set-fake-ip-filter,#set-dns-hosts,#set-proxy-bypass,#set-presolve-mode,#set-route-profile,#set-block-ads,#set-rule-resolve,#set-system-proxy-mode,#set-crash-dump,#set-smart-select,#set-speed-url"
  ).forEach((element) => {
    element.addEventListener("input", markSettingsDirty);
    element.addEventListener("change", markSettingsDirty);
  });
  $("#set-theme").addEventListener("change", (event) => applyTheme(event.target.value));
  $("#set-ipv6").addEventListener("change", () => {
    syncAaaaState();
    markSettingsDirty();
  });

  $("#save-settings").addEventListener("click", async () => {
    if (!app.state) return;
    const settings = {
      ...app.state.settings,
      mixed_port: Number($("#set-mixed-port").value) || 7890,
      controller_port: Number($("#set-controller-port").value) || 9090,
      log_level: $("#set-log-level").value,
      allow_lan: $("#set-allow-lan").checked,
      ipv6: $("#set-ipv6").checked,
      engine_path: $("#set-engine-path").value.trim(),
      xray_enabled: $("#set-xray-enabled").checked,
      xray_path: $("#set-xray-path").value.trim(),
      xray_port: Math.max(0, Number($("#set-xray-port").value) || 0),
      core_map: collectCoreMap(),
      dns_direct: $("#set-dns-direct").value.trim(),
      dns_remote: $("#set-dns-remote").value.trim(),
      dns_bootstrap: $("#set-dns-bootstrap").value.trim(),
      dns_servers: [$("#set-dns-direct").value.trim()].filter(Boolean),
      dns_hosts: $("#set-dns-hosts")
        .value.split("\n")
        .map((item) => item.trim())
        .filter(Boolean),
      block_aaaa: $("#set-block-aaaa").checked,
      fake_ip: $("#set-fake-ip").checked,
      fake_ip_range: $("#set-fake-ip-range").value.trim(),
      fake_ip_filter: $("#set-fake-ip-filter")
        .value.split("\n")
        .map((item) => item.trim())
        .filter(Boolean),
      presolve_mode: $("#set-presolve-mode").value,
      outbound_presolve: $("#set-presolve-mode").value === "hosts",
      route_profile: $("#set-route-profile").value,
      block_ads: $("#set-block-ads").checked,
      rule_resolve: $("#set-rule-resolve").value,
      system_proxy_mode: $("#set-system-proxy-mode").value,
      crash_dump: $("#set-crash-dump").checked,
      smart_select: $("#set-smart-select").value,
      speed_test_url: $("#set-speed-url").value.trim(),
      proxy_bypass: $("#set-proxy-bypass").value.trim(),
      test_url: $("#set-test-url").value.trim(),
      test_timeout_ms: Number($("#set-test-timeout").value) || 5000,
      test_concurrency: Number($("#set-test-concurrency").value) || 16,
      current_info_url: $("#set-info-url").value.trim() || "https://www.cloudflare.com/cdn-cgi/trace",
      max_engine_nodes: Math.max(0, Number($("#set-max-nodes").value) || 0),
      theme: $("#set-theme").value,
      auto_connect: $("#set-auto-connect").checked,
      auto_launch: $("#set-auto-launch").checked,
      tun_enable: $("#set-tun").checked,
      close_to_tray: $("#set-close-tray").checked,
      subscription_interval_hours: Number($("#set-sub-interval").value) || 6,
    };
    try {
      const result = await invoke("update_settings", { settings });
      app.state.settings = settings;
      app.settingsDirty = false;
      // The three-state proxy switch takes effect immediately; a failure here
      // must not hide the fact that everything else saved fine.
      try {
        await invoke("set_system_proxy_mode", { mode: settings.system_proxy_mode });
      } catch (error) {
        toast(`系统代理未应用：${error}`, "error");
      }
      renderSettings();
      toast("设置已保存", "success");
      if (result.restart_required) {
        $("#restart-banner").classList.remove("hidden");
      } else {
        $("#restart-banner").classList.add("hidden");
      }
      applyTheme(settings.theme);
    } catch (error) {
      toast(String(error), "error");
    }
  });

  $("#reload-settings").addEventListener("click", async () => {
    app.settingsDirty = false;
    await refreshState();
    $("#restart-banner").classList.add("hidden");
    toast("已恢复为已保存的设置");
  });

  $("#banner-restart").addEventListener("click", async () => {
    $("#restart-banner").classList.add("hidden");
    await restartEngine();
  });

  $("#about-data-btn").addEventListener("click", openDataDir);
  $("#about-export").addEventListener("click", exportConfig);
  $("#about-check").addEventListener("click", async (event) => {
    const button = event.currentTarget;
    const label = button.textContent;
    button.disabled = true;
    button.textContent = "检查中…";
    try {
      const result = await invoke("check_update");
      if (result.newer) {
        toast(`发现新版本 v${result.latest}，当前 v${result.current}`, "warn", 4000);
      } else {
        toast(`已是最新版本 v${result.current}`, "info");
      }
      await refreshState();
    } catch (error) {
      toast(String(error), "error", 4000);
    } finally {
      button.disabled = false;
      button.textContent = label;
    }
  });

  // One-click repair for a proxy left behind by an unclean shutdown: the
  // engine must be stopped first, otherwise clearing it would cut the user's
  // own connection instead of repairing it.
  $("#repair-proxy").addEventListener("click", async () => {
    const button = $("#repair-proxy");
    button.disabled = true;
    try {
      const result = await invoke("repair_system_proxy");
      toast(result.message, "success");
      await refreshSysProxyState();
    } catch (error) {
      toast(String(error), "error");
    } finally {
      button.disabled = false;
    }
  });
}

/* ------------------------------------------------------------------ */
/* logs & traffic                                                      */
/* ------------------------------------------------------------------ */

function bindLogs() {
  $("#clear-logs").addEventListener("click", async () => {
    app.logs = [];
    try {
      await invoke("clear_logs");
    } catch {}
    renderLogs();
  });
  $("#log-search").addEventListener("input", renderLogs);
  $("#log-autoscroll").addEventListener("change", renderLogs);
}

function addLog(line) {
  app.logs.push(line);
  if (app.logs.length > 900) app.logs.splice(0, app.logs.length - 900);
  if (app.page === "logs") renderLogs();
  if (app.page === "home") renderHome();
}

function renderLogs() {
  const search = ($("#log-search")?.value || "").toLowerCase();
  const list = $("#log-list");
  if (!list) return;
  const lines = app.logs.filter((line) => !search || line.message.toLowerCase().includes(search)).slice(-600);
  list.innerHTML = lines
    .map(
      (line) => `
      <div class="log-line">
        <span class="log-time">${clock(line.ts)}</span>
        <span class="log-level ${line.level}">${line.level.toUpperCase()}</span>
        <span class="log-msg">${escapeHtml(line.message)}</span>
      </div>`
    )
    .join("");
  if ($("#log-autoscroll")?.checked) list.scrollTop = list.scrollHeight;
}

/* ------------------------------------------------------------------ */
/* connections                                                         */
/* ------------------------------------------------------------------ */

function fmtDuration(start) {
  const time = Date.parse(start);
  if (!time) return "--";
  const seconds = Math.max(0, Math.floor((Date.now() - time) / 1000));
  const minutes = Math.floor(seconds / 60);
  return `${minutes}:${String(seconds % 60).padStart(2, "0")}`;
}

async function loadConnections() {
  const list = $("#conn-list");
  if (!list) return;
  let data;
  try {
    data = await invoke("list_connections");
  } catch (error) {
    list.innerHTML = `<div class="empty-hint">${escapeHtml(String(error))}</div>`;
    return;
  }
  const rows = data?.connections ?? [];
  const sub = $("#conn-sub");
  if (sub) {
    sub.textContent = `${rows.length} 条连接 · ↑${fmtBytes(data?.uploadTotal ?? 0)} ↓${fmtBytes(data?.downloadTotal ?? 0)}`;
  }
  list.innerHTML = rows.length
    ? rows
        .map(
          (item) => `
      <div class="conn-row">
        <span class="conn-host" title="${escapeHtml(item.dest || "")}">${escapeHtml(item.host || "--")}</span>
        <span class="conn-rule">${escapeHtml(item.rule || "--")}</span>
        <span class="conn-chain" title="${escapeHtml(item.chains || "")}">${escapeHtml(item.chains || "--")}</span>
        <span class="conn-num">${fmtBytes(item.upload || 0)}</span>
        <span class="conn-num">${fmtBytes(item.download || 0)}</span>
        <span class="conn-num">${fmtDuration(item.start)}</span>
        <button class="icon-btn conn-kill" data-id="${escapeHtml(item.id || "")}" title="关闭连接">
          <svg viewBox="0 0 24 24"><path d="M6 6l12 12M18 6 6 18"/></svg>
        </button>
      </div>`,
        )
        .join("")
    : '<div class="empty-hint">暂无活跃连接</div>';
}

function bindConnections() {
  const refresh = $("#conn-refresh");
  if (refresh) refresh.addEventListener("click", loadConnections);
  const closeAll = $("#conn-close-all");
  if (closeAll) {
    closeAll.addEventListener("click", async () => {
      try {
        await invoke("close_connection", { id: null });
        toast("已关闭全部连接", "ok");
      } catch (error) {
        toast(String(error), "error");
      }
      loadConnections();
    });
  }
  const list = $("#conn-list");
  if (list) {
    list.addEventListener("click", async (event) => {
      const button = event.target.closest(".conn-kill");
      if (!button) return;
      try {
        await invoke("close_connection", { id: button.dataset.id });
      } catch (error) {
        toast(String(error), "error");
      }
      loadConnections();
    });
  }
}

/* ------------------------------------------------------------------ */
/* unlock test                                                         */
/* ------------------------------------------------------------------ */

/* 流媒体解锁检测：判定逻辑、状态文案、状态色与图标全部照 Clash Verge Rev 的 media-unlock。 */

const UNLOCK_STORAGE_KEY = "fluxtunnel_unlock_results_v2";
const UNLOCK_CONCURRENCY = 4;

// 文案取自 clash-verge-rev 的 src/locales/zh/tests.json statuses.test。
const UNLOCK_LABEL_KEYS = {
  Pending: "待检测",
  Yes: "支持",
  No: "不支持",
  Failed: "测试失败",
  Risky: "存疑",
  Completed: "检测完成",
  "Disallowed ISP": "不允许的 ISP",
  "Originals Only": "仅限原创",
  "No (IP Banned By Disney+)": "不支持（IP 被 Disney+ 禁止）",
  "Unsupported Country/Region": "不支持的国家/地区",
  "Failed (Network Connection)": "测试失败（网络连接问题）",
};

const UNLOCK_ICONS = {
  pending:
    '<svg viewBox="0 0 24 24"><circle cx="12" cy="12" r="9"/><path d="M12 7v5l3 3"/></svg>',
  yes:
    '<svg viewBox="0 0 24 24"><circle cx="12" cy="12" r="9"/><path d="M8 12.5l2.6 2.6L16 9.5"/></svg>',
  no:
    '<svg viewBox="0 0 24 24"><circle cx="12" cy="12" r="9"/><path d="M9 9l6 6M15 9l-6 6"/></svg>',
  soon:
    '<svg viewBox="0 0 24 24"><circle cx="12" cy="12" r="9"/><path d="M12 7v5l3 2"/></svg>',
  help:
    '<svg viewBox="0 0 24 24"><circle cx="12" cy="12" r="9"/><path d="M12 15.5v.01"/><path d="M9.6 9.4a2.5 2.5 0 1 1 3.6 2.3c-.7.4-1.2.9-1.2 1.7"/></svg>',
};

const unlockState = { items: [], loading: new Set(), all: false };

// 状态色，照 CV Rev 的 getStatusColor：只有明确的支持/不支持才上色，其余走默认灰。
function unlockTone(status) {
  if (!status || status === "Pending") return "idle";
  if (status === "Yes") return "ok";
  if (status === "No") return "bad";
  if (status === "Soon" || status === "Risky") return "warn";
  if (status.includes("Failed")) return "bad";
  if (status === "Completed") return "info";
  if (
    status === "Disallowed ISP" ||
    status === "Blocked" ||
    status === "Unsupported Country/Region"
  ) {
    return "bad";
  }
  return "default";
}

function unlockIcon(status) {
  if (status === "Pending" || !status) return "pending";
  if (status === "Yes") return "yes";
  if (status === "No") return "no";
  if (status === "Soon") return "soon";
  return "help";
}

function unlockLabel(status) {
  return UNLOCK_LABEL_KEYS[status] ?? status ?? "待检测";
}

function unlockEscape(value) {
  return String(value ?? "").replace(/[&<>"']/g, (ch) => ({
    "&": "&amp;",
    "<": "&lt;",
    ">": "&gt;",
    '"': "&quot;",
    "'": "&#39;",
  })[ch]);
}

function saveUnlockResults() {
  try {
    localStorage.setItem(UNLOCK_STORAGE_KEY, JSON.stringify(unlockState.items));
  } catch (error) {
    /* 存不下就只留内存里的结果 */
  }
}

function mergeUnlockItems(items) {
  let stored = [];
  try {
    stored = JSON.parse(localStorage.getItem(UNLOCK_STORAGE_KEY) || "[]");
  } catch (error) {
    stored = [];
  }
  if (!Array.isArray(stored)) stored = [];
  const saved = new Map(
    stored
      .filter((item) => item && typeof item.name === "string")
      .map((item) => [item.name.trim().toLowerCase(), item]),
  );
  return items
    .map((item) => {
      const hit = saved.get(item.name.trim().toLowerCase());
      if (!hit) return item;
      // 上次已经有结果的，直接带出来，不用等重新检测。
      return {
        ...item,
        status: hit.status || item.status,
        region: hit.region ?? item.region,
        check_time: hit.check_time ?? item.check_time,
      };
    })
    .sort((a, b) => a.name.localeCompare(b.name));
}

async function loadUnlockItems() {
  try {
    unlockState.items = mergeUnlockItems(await invoke("unlock_items"));
  } catch (error) {
    unlockState.items = [];
  }
  renderUnlock();
}

function unlockCard(item) {
  const loading = unlockState.loading.has(item.name);
  const status = loading ? "Pending" : item.status || "Pending";
  const tone = loading ? "idle" : unlockTone(item.status || "Pending");
  return `
    <div class="unlock-card ${tone}">
      <div class="unlock-head">
        <span class="unlock-name">${unlockEscape(item.name)}</span>
        <button class="unlock-refresh${loading ? " spin" : ""}" data-name="${unlockEscape(item.name)}" title="测试">
          <svg viewBox="0 0 24 24"><path d="M20 11a8 8 0 1 0-2.3 5.7"/><path d="M20 4v7h-7"/></svg>
        </button>
      </div>
      <div class="unlock-chips">
        <span class="unlock-pill ${tone}">${UNLOCK_ICONS[unlockIcon(status)]}<span>${unlockEscape(unlockLabel(status))}</span></span>
        ${item.region ? `<span class="unlock-region">${unlockEscape(item.region)}</span>` : ""}
      </div>
      <div class="unlock-foot">${unlockEscape(item.check_time || "-- --")}</div>
    </div>`;
}

function renderUnlock() {
  const grid = $("#unlock-grid");
  if (!grid) return;
  grid.innerHTML = unlockState.items.map(unlockCard).join("");
}

async function runUnlockOne(name) {
  if (unlockState.loading.has(name)) return;
  unlockState.loading.add(name);
  renderUnlock();
  try {
    const result = await invoke("unlock_check", { name });
    unlockState.items = unlockState.items.map((item) =>
      item.name === name ? result : item,
    );
    saveUnlockResults();
  } catch (error) {
    unlockState.items = unlockState.items.map((item) =>
      item.name === name
        ? {
            ...item,
            status: "Failed",
            check_time: new Date().toLocaleString(),
          }
        : item,
    );
    toast(`${name}：${String(error)}`, "error");
  } finally {
    unlockState.loading.delete(name);
    renderUnlock();
  }
}

async function runUnlockAll() {
  if (unlockState.all) return;
  const button = $("#unlock-all");
  unlockState.all = true;
  unlockState.loading = new Set(unlockState.items.map((item) => item.name));
  if (button) {
    button.disabled = true;
    button.classList.add("running");
    button.querySelector("span").textContent = "测试中...";
  }
  renderUnlock();

  // 和 Clash Verge Rev 一样限制 4 个并发，避免一次把出口打死。
  const queue = unlockState.items.map((item) => item.name);
  const worker = async () => {
    while (queue.length) {
      const name = queue.shift();
      try {
        const result = await invoke("unlock_check", { name });
        unlockState.items = unlockState.items.map((item) =>
          item.name === name ? result : item,
        );
      } catch (error) {
        unlockState.items = unlockState.items.map((item) =>
          item.name === name
            ? {
                ...item,
                status: "Failed",
                check_time: new Date().toLocaleString(),
              }
            : item,
        );
      }
      unlockState.loading.delete(name);
      renderUnlock();
    }
  };
  await Promise.all(
    Array.from({ length: Math.min(UNLOCK_CONCURRENCY, queue.length) }, worker),
  );

  saveUnlockResults();
  unlockState.loading = new Set();
  unlockState.all = false;
  if (button) {
    button.disabled = false;
    button.classList.remove("running");
    button.querySelector("span").textContent = "测试全部";
  }
  renderUnlock();
}

function bindUnlock() {
  const grid = $("#unlock-grid");
  if (grid) {
    loadUnlockItems();
    grid.addEventListener("click", (event) => {
      const button = event.target.closest(".unlock-refresh");
      if (!button) return;
      runUnlockOne(button.dataset.name);
    });
  }
  const all = $("#unlock-all");
  if (all && !all.dataset.bound) {
    all.dataset.bound = "1";
    all.addEventListener("click", runUnlockAll);
  }
}

function onTraffic(payload) {
  app.lastTraffic = payload;
  app.traffic.push({ down: payload.downloadSpeed || 0, up: payload.uploadSpeed || 0 });
  if (app.traffic.length > 90) app.traffic.shift();
  $("#traffic-down").textContent = fmtSpeed(payload.downloadSpeed || 0);
  $("#traffic-up").textContent = fmtSpeed(payload.uploadSpeed || 0);
  $("#traffic-down-total").textContent = fmtBytes(payload.downloadTotal || 0);
  $("#traffic-up-total").textContent = fmtBytes(payload.uploadTotal || 0);
  const setUp = (sel, val) => {
    const el = $(sel);
    if (el) el.textContent = val;
  };
  setUp("#side-up", fmtSpeed(payload.uploadSpeed || 0));
  setUp("#side-down", fmtSpeed(payload.downloadSpeed || 0));
  setUp("#stat-up-speed", fmtSpeed(payload.uploadSpeed || 0));
  setUp("#stat-down-speed", fmtSpeed(payload.downloadSpeed || 0));
  setUp("#stat-up-total", fmtBytes(payload.uploadTotal || 0));
  setUp("#stat-down-total", fmtBytes(payload.downloadTotal || 0));
  drawTrafficChart();
}

function drawTrafficChart() {
  const canvas = $("#traffic-chart");
  if (!canvas || !canvas.offsetWidth) return;
  const dpr = window.devicePixelRatio || 1;
  const width = canvas.clientWidth;
  const height = 86;
  canvas.width = Math.round(width * dpr);
  canvas.height = Math.round(height * dpr);
  const ctx = canvas.getContext("2d");
  ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
  ctx.clearRect(0, 0, width, height);
  const samples = app.traffic;
  if (!samples.length) return;

  const max = Math.max(...samples.map((item) => item.down), 1024);
  ctx.strokeStyle = "rgba(118,144,163,0.14)";
  ctx.lineWidth = 1;
  for (let i = 1; i <= 3; i++) {
    const y = (height / 4) * i;
    ctx.beginPath();
    ctx.moveTo(0, y);
    ctx.lineTo(width, y);
    ctx.stroke();
  }

  const gradient = ctx.createLinearGradient(0, 0, 0, height);
  gradient.addColorStop(0, "rgba(30,111,232,0.24)");
  gradient.addColorStop(1, "rgba(30,111,232,0)");
  const step = width / Math.max(samples.length - 1, 1);
  ctx.beginPath();
  samples.forEach((sample, index) => {
    const x = index * step;
    const y = height - (sample.down / max) * (height - 8) - 2;
    if (index === 0) ctx.moveTo(x, y);
    else ctx.lineTo(x, y);
  });
  ctx.lineTo(width, height);
  ctx.lineTo(0, height);
  ctx.closePath();
  ctx.fillStyle = gradient;
  ctx.fill();

  ctx.beginPath();
  samples.forEach((sample, index) => {
    const x = index * step;
    const y = height - (sample.down / max) * (height - 8) - 2;
    if (index === 0) ctx.moveTo(x, y);
    else ctx.lineTo(x, y);
  });
  ctx.strokeStyle = "#1e6fe8";
  ctx.lineWidth = 1.6;
  ctx.stroke();
}

/* ------------------------------------------------------------------ */
/* events & modal                                                      */
/* ------------------------------------------------------------------ */

async function setupEvents() {
  await listen("engine", async (event) => {
    if (!app.state) return;
    app.state.engine = event.payload;
    renderEngine();
    renderHome();
    if (event.payload.status === "running") {
      await refreshState();
      app.nodeList?.reload();
      refreshExitInfo();
    }
    refreshSysProxyState();
  });

  await listen("traffic", (event) => onTraffic(event.payload));

  await listen("test-start", (event) => {
    app.testing = true;
    app.testTotal = event.payload?.total || 0;
    app.testDone = 0;
    $("#test-cancel")?.classList.remove("hidden");
    updateTestProgress();
  });

  await listen("delay", (event) => {
    const payload = event.payload;
    app.testDone++;
    updateTestProgress();
    for (const node of app.nodeList.cache.values()) {
      if (node.id === payload.id) {
        node.latency_ms = payload.ok ? payload.latency : null;
      }
    }
    if (app.selected?.id === payload.id) {
      app.selected.latency_ms = payload.ok ? payload.latency : null;
      renderHome();
    }
    if (app.page === "proxies") app.nodeList.queueRender();
  });

  await listen("speed", (event) => {
    const payload = event.payload || {};
    for (const node of app.nodeList.cache.values()) {
      if (node.id === payload.id) node.speed_bps = payload.speed_bps;
    }
    if (app.selected?.id === payload.id) {
      app.selected.speed_bps = payload.speed_bps;
      renderHome();
    }
    if (app.page === "proxies") app.nodeList.queueRender();
  });

  await listen("test-done", async (event) => {
    app.testing = false;
    $("#test-cancel")?.classList.add("hidden");
    updateTestProgress();
    const payload = event.payload || {};
    const summary =
      typeof payload.ok === "number"
        ? `测速完成：成功 ${payload.ok} 个，失败 ${payload.failed || 0} 个`
        : "测速完成";
    if (app.autoSelectAfterTest) {
      app.autoSelectAfterTest = false;
      try {
        const id = await invoke("auto_select_fastest");
        if (id) {
          app.state.selected_node = id;
          await refreshSelected(true);
          renderHome();
          toast("已自动选择最快的节点", "success");
        } else {
          toast("这批节点都不可用，没有可自动选择的节点", "warn", 4000);
        }
      } catch (error) {
        toast(String(error), "warn");
      }
    } else {
      toast(summary, "success", 4000);
    }
    await refreshState();
    if (app.page === "proxies") app.nodeList.render();
  });

  await listen("log", (event) => addLog(event.payload));

  await listen("subscriptions", async () => {
    await refreshState();
  });

  await listen("sub-progress", (event) => {
    const payload = event.payload;
    if (payload?.message) toast(payload.message, "warn", 2500);
  });

  await listen("selected", async (event) => {
    if (!app.state) return;
    app.state.selected_node = event.payload.id;
    await refreshSelected(true);
    renderHome();
    app.nodeList?.render();
  });

  await listen("settings", (event) => {
    if (!app.state) return;
    if (event.payload && typeof event.payload === "object" && event.payload.mixed_port) {
      app.state.settings = event.payload;
    }
    renderHome();
  });

  await listen("system-proxy", (event) => {
    if (!app.state) return;
    app.state.settings.system_proxy = !!event.payload.enabled;
    renderHome();
    refreshSysProxyState();
  });

  await listen("favorite", (event) => {
    if (!app.state) return;
    for (const node of app.nodeList.cache.values()) {
      if (node.id === event.payload.id) node.favorite = event.payload.favorite;
    }
  });

  await listen("ready", () => {});
}

let modalCloseHandler = null;

function bindModal() {
  $("#modal-close").addEventListener("click", closeModal);
  $("#modal-backdrop").addEventListener("click", (event) => {
    if (event.target === $("#modal-backdrop")) closeModal();
  });
}

function openModal({ title, body, footer, onMount }) {
  $("#modal-title").textContent = title;
  $("#modal-body").innerHTML = body;
  $("#modal-foot").innerHTML = footer || "";
  $("#modal-backdrop").classList.remove("hidden");
  $$("#modal-foot [data-close]").forEach((button) => button.addEventListener("click", closeModal));
  if (onMount) onMount($("#modal"));
}

function closeModal() {
  $("#modal-backdrop").classList.add("hidden");
  if (modalCloseHandler) {
    modalCloseHandler(false);
    modalCloseHandler = null;
  }
}

function confirmDialog(title, message) {
  return new Promise((resolve) => {
    modalCloseHandler = resolve;
    openModal({
      title,
      body: `<p style="font-size:12px;color:var(--muted);line-height:1.7">${escapeHtml(message)}</p>`,
      footer: `<button class="btn ghost" data-close>取消</button><button class="btn primary" id="confirm-ok">确定</button>`,
      onMount: () => {
        $("#confirm-ok").addEventListener("click", () => {
          modalCloseHandler = null;
          $("#modal-backdrop").classList.add("hidden");
          resolve(true);
        });
      },
    });
  });
}

function toast(message, type = "info", duration = 3200) {
  const container = $("#toasts");
  const element = document.createElement("div");
  element.className = `toast ${type}`;
  element.textContent = message;
  container.appendChild(element);
  setTimeout(() => {
    element.style.opacity = "0";
    element.style.transform = "translateX(10px)";
    element.style.transition = "0.2s";
    setTimeout(() => element.remove(), 220);
  }, duration);
}

function bindKeyboard() {
  document.addEventListener("keydown", (event) => {
    if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "k") {
      event.preventDefault();
      goto("proxies");
      $("#node-search").focus();
      $("#node-search").select();
    }
    if (event.key === "Escape") closeModal();
  });
}
let bingImages = [];
let bingIndex = 0;

async function loadBing() {
  const card = $("#bing-card");
  if (!card) return;
  try {
    const list = await invoke("bing_wallpapers", { count: 2 });
    bingImages = Array.isArray(list) ? list : [];
    bingIndex = 0;
    renderBing();
  } catch (error) {
    $("#bing-title").textContent = "必应每日一图未获取";
    card.title = `必应每日一图获取失败：${error}（点图重试）`;
  }
}

function renderBing() {
  const item = bingImages[bingIndex];
  if (!item) return;
  $("#bing-img").src = item.data;
  const wall = $("#wall-img");
  if (wall) {
    wall.src = item.data;
    wall.classList.add("on");
  }
  $("#bing-title").textContent = item.title || "必应每日一图";
  const bingCard = $("#bing-card");
  if (bingCard) bingCard.title = [item.title, item.copyright, item.date].filter(Boolean).join(" · ");
  $("#bing-next").style.display = bingImages.length > 1 ? "" : "none";
}

document.addEventListener("DOMContentLoaded", () => {
  const next = document.querySelector("#bing-next");
  if (next) {
    next.addEventListener("click", () => {
      if (!bingImages.length) return;
      bingIndex = (bingIndex + 1) % bingImages.length;
      renderBing();
    });
  }
  const card = document.querySelector("#bing-card");
  if (card) {
    card.addEventListener("click", (event) => {
      if (event.target.closest("#bing-next")) return;
      loadBing();
    });
  }
});

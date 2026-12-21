//! Main application state + egui views.

use crate::engine::{push_log, Engine, LogLine, LogQueue, Phase};
use crate::net;
use crate::state::{self, Paths, Store, APP_VERSION};
use crate::sysproxy;
use crate::theme::{self, bold, palette, regular, Palette};
use eframe::egui::{self, Align, Align2, Color32, FontFamily, FontId, Margin, RichText, Rounding, Sense, Stroke};
use flux_core::model::Node;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Home,
    Nodes,
    Subs,
    Connections,
    Rules,
    Logs,
    Settings,
}

impl Page {
    fn title(self) -> &'static str {
        match self {
            Page::Home => "首页",
            Page::Nodes => "代理节点",
            Page::Subs => "订阅",
            Page::Connections => "连接",
            Page::Rules => "规则",
            Page::Logs => "日志",
            Page::Settings => "设置",
        }
    }
    fn glyph(self) -> &'static str {
        match self {
            Page::Home => "◉",
            Page::Nodes => "☰",
            Page::Subs => "▤",
            Page::Connections => "⇅",
            Page::Rules => "⚖",
            Page::Logs => "▦",
            Page::Settings => "⚙",
        }
    }
}

pub enum Msg {
    SubDone {
        sub_id: String,
        name: String,
        result: Result<(Vec<Node>, usize), String>,
    },
    Delay {
        id: u64,
        ms: i64,
    },
    DelayDone {
        total: usize,
    },
    ExitDone(Result<net::ExitInfo, String>),
}

#[derive(Clone)]
pub struct ConnRow {
    pub id: String,
    pub host: String,
    pub rule: String,
    pub chain: String,
    pub upload: u64,
    pub download: u64,
    pub start: String,
    pub network: String,
}

pub struct FluxApp {
    paths: Paths,
    store: Store,
    nodes: Vec<Node>,
    engine: Engine,
    logs: LogQueue,
    page: Page,
    p: Palette,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    toast: Option<(String, Instant)>,
    toast_err: bool,
    // nodes page
    query: String,
    only_alive: bool,
    sort_latency: bool,
    latency: HashMap<u64, i64>,
    testing: bool,
    tested: usize,
    test_total: usize,
    auto_pick: bool,
    // subscriptions
    updating: Arc<AtomicBool>,
    via_proxy_sub: bool,
    sub_url_input: String,
    sub_name_input: String,
    // exit probe
    exit_info: Option<net::ExitInfo>,
    exit_err: Option<String>,
    checking_exit: bool,
    // traffic
    down_rate: u64,
    up_rate: u64,
    total_down: u64,
    total_up: u64,
    last_down: u64,
    last_up: u64,
    last_poll: Instant,
    rate_hist: VecDeque<(f32, f32)>,
    // connections / rules
    conns: Vec<ConnRow>,
    conns_at: Option<Instant>,
    rules: Vec<(String, String, String)>,
    rules_at: Option<Instant>,
    // misc
    icon_tex: Option<egui::TextureHandle>,
    last_ui_theme_dark: Option<bool>,
    started_auto: bool,
}

impl FluxApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let paths = Paths::new();
        let store = state::load_store(&paths);
        let nodes = state::load_nodes(&paths);
        let (tx, rx) = std::sync::mpsc::channel();
        let dark = store.settings.theme == "dark";
        let p = palette(dark);
        theme::apply_visuals(&cc.egui_ctx, &p);
        let icon_tex = load_icon_texture(&cc.egui_ctx);
        Self {
            paths,
            store,
            nodes,
            engine: Engine::default(),
            logs: Arc::new(Mutex::new(VecDeque::new())),
            page: Page::Home,
            p,
            tx,
            rx,
            toast: None,
            toast_err: false,
            query: String::new(),
            only_alive: false,
            sort_latency: false,
            latency: HashMap::new(),
            testing: false,
            tested: 0,
            test_total: 0,
            auto_pick: false,
            updating: Arc::new(AtomicBool::new(false)),
            via_proxy_sub: false,
            sub_url_input: String::new(),
            sub_name_input: String::new(),
            exit_info: None,
            exit_err: None,
            checking_exit: false,
            down_rate: 0,
            up_rate: 0,
            total_down: 0,
            total_up: 0,
            last_down: 0,
            last_up: 0,
            last_poll: Instant::now(),
            rate_hist: VecDeque::new(),
            conns: Vec::new(),
            conns_at: None,
            rules: Vec::new(),
            rules_at: None,
            icon_tex,
            last_ui_theme_dark: Some(dark),
            started_auto: false,
        }
    }

    fn dark(&self) -> bool {
        self.p.dark
    }

    fn persist(&self) {
        state::save_store(&self.paths, &self.store);
    }

    fn toast(&mut self, msg: impl Into<String>) {
        self.toast = Some((msg.into(), Instant::now()));
        self.toast_err = false;
    }

    fn toast_err(&mut self, msg: impl Into<String>) {
        self.toast = Some((msg.into(), Instant::now()));
        self.toast_err = true;
    }

    // ------------------------------------------------------------------
    // Engine control
    // ------------------------------------------------------------------

    fn start_engine(&mut self) {
        let res = self.engine.start(
            &self.paths,
            &self.store.settings,
            &self.nodes,
            self.store.selected,
            &self.logs,
        );
        match res {
            Ok(()) => push_log(&self.logs, "app", "正在启动内核…"),
            Err(e) => {
                push_log(&self.logs, "error", e.clone());
                self.toast_err(e);
            }
        }
    }

    fn stop_engine(&mut self) {
        self.engine.stop(&self.logs);
        if self.store.settings.system_proxy_mode == "auto" {
            let _ = sysproxy::disable(&self.paths.proxy_backup_file());
            self.store.settings.system_proxy = false;
            self.store.settings.system_proxy_mode = "off".to_string();
            self.persist();
        }
    }

    fn restart_engine(&mut self) {
        self.engine.stop(&self.logs);
        self.start_engine();
    }

    fn select_node(&mut self, id: u64, silent: bool) {
        self.store.selected = Some(id);
        self.persist();
        let name = self
            .nodes
            .iter()
            .find(|n| n.id == id)
            .map(|n| n.name.clone())
            .unwrap_or_default();
        if self.engine.is_running() {
            if let Some(engine_name) = self.engine.mapping.get(&id).cloned() {
                match net::select(self.engine.controller_port, &self.engine.secret, "PROXY", &engine_name) {
                    Ok(()) => {
                        if !silent {
                            self.toast(format!("已切换到 {name}"));
                        }
                    }
                    Err(e) => self.toast_err(e),
                }
            } else {
                self.toast_err("这个节点不支持当前内核（协议不被 mihomo 支持）");
            }
        } else if !silent {
            self.toast(format!("已选择 {name}（启动内核后生效）"));
        }
    }

    fn apply_preferred_node(&mut self) {
        if let Some(id) = self.engine.preferred.or(self.store.selected) {
            if let Some(name) = self.engine.mapping.get(&id).cloned() {
                let _ = net::select(self.engine.controller_port, &self.engine.secret, "PROXY", &name);
                self.store.selected = Some(id);
                self.persist();
                return;
            }
        }
        // nothing selected yet: pick the first node the engine knows
        if let Some(node) = self.nodes.iter().find(|n| self.engine.mapping.contains_key(&n.id)) {
            let id = node.id;
            let name = node.name.clone();
            if let Some(engine_name) = self.engine.mapping.get(&id).cloned() {
                let _ = net::select(self.engine.controller_port, &self.engine.secret, "PROXY", &engine_name);
            }
            self.store.selected = Some(id);
            self.persist();
            push_log(&self.logs, "app", format!("默认选择节点: {name}"));
        }
    }

    fn set_mode(&mut self, mode: &str) {
        if self.store.settings.mode == mode {
            return;
        }
        self.store.settings.mode = mode.to_string();
        self.persist();
        if self.engine.is_running() {
            match net::patch_mode(self.engine.controller_port, &self.engine.secret, mode) {
                Ok(()) => self.toast(format!("代理模式已切换为 {}", mode_label(mode))),
                Err(e) => self.toast_err(e),
            }
        }
    }

    fn set_sysproxy(&mut self, on: bool) {
        let port = self.store.settings.mixed_port;
        let backup = self.paths.proxy_backup_file();
        let bypass = self.store.settings.proxy_bypass.clone();
        let result = if on {
            sysproxy::enable(port, &backup, &bypass)
        } else {
            sysproxy::disable(&backup)
        };
        match result {
            Ok(msg) => {
                self.store.settings.system_proxy = on;
                self.store.settings.system_proxy_mode = if on { "auto" } else { "off" }.to_string();
                self.persist();
                self.toast(msg);
            }
            Err(e) => {
                self.toast_err(e);
            }
        }
    }

    fn set_theme(&mut self, dark: bool) {
        self.store.settings.theme = if dark { "dark" } else { "light" }.to_string();
        self.persist();
    }

    // ------------------------------------------------------------------
    // Subscriptions
    // ------------------------------------------------------------------

    fn update_subscription(&mut self, sub_id: String) {
        if self.updating.load(Ordering::SeqCst) {
            self.toast("已有订阅正在更新，请稍候");
            return;
        }
        let Some(sub) = self
            .store
            .subscriptions
            .iter()
            .find(|s| s.id == sub_id)
            .cloned()
        else {
            return;
        };
        self.updating.store(true, Ordering::SeqCst);
        push_log(&self.logs, "app", format!("开始更新订阅: {}", sub.name));
        let tx = self.tx.clone();
        let logs = self.logs.clone();
        let flag = self.updating.clone();
        let via_proxy = if self.via_proxy_sub && self.engine.is_running() {
            Some(self.engine.mixed_port)
        } else {
            None
        };
        std::thread::spawn(move || {
            let dl = net::download_subscription(&sub.url, via_proxy, |line| {
                push_log(&logs, "app", line)
            });
            let result = match dl {
                Ok(text) => {
                    let parsed = flux_core::parse_subscription(&text, &sub.id);
                    push_log(
                        &logs,
                        "app",
                        format!(
                            "订阅解析完成: {} 个节点（原始 {} 条，重复 {})",
                            parsed.nodes.len(),
                            parsed.total,
                            parsed.duplicates
                        ),
                    );
                    Ok((parsed.nodes, text.len()))
                }
                Err(e) => {
                    push_log(&logs, "error", format!("订阅下载失败: {e}"));
                    Err(e)
                }
            };
            flag.store(false, Ordering::SeqCst);
            let _ = tx.send(Msg::SubDone {
                sub_id: sub.id.clone(),
                name: sub.name.clone(),
                result,
            });
        });
    }

    fn load_builtin_nodes(&mut self) {
        let body = include_str!("../assets/sub-mini.txt");
        let parsed = flux_core::parse_subscription(body, "builtin");
        let count = parsed.nodes.len();
        self.nodes.retain(|n| n.subscription_id != "builtin");
        self.nodes.extend(parsed.nodes);
        state::save_nodes(&self.paths, &self.nodes);
        self.latency.clear();
        push_log(&self.logs, "app", format!("已载入内置备用节点: {count} 个"));
        self.toast(format!("已载入内置备用节点 {count} 个，重启引擎后生效"));
    }

    fn add_subscription(&mut self) {
        let url = self.sub_url_input.trim().to_string();
        if url.is_empty() {
            self.toast_err("请填写订阅链接");
            return;
        }
        if !url.starts_with("http://") && !url.starts_with("https://") {
            self.toast_err("订阅链接需要以 http:// 或 https:// 开头");
            return;
        }
        if self.store.subscriptions.iter().any(|s| s.url == url) {
            self.toast("这个订阅已经在列表里了");
            return;
        }
        let name = if self.sub_name_input.trim().is_empty() {
            format!("订阅 {}", self.store.subscriptions.len() + 1)
        } else {
            self.sub_name_input.trim().to_string()
        };
        let sub = flux_core::Subscription::new(name, url);
        let id = sub.id.clone();
        self.store.subscriptions.push(sub);
        self.persist();
        self.sub_url_input.clear();
        self.sub_name_input.clear();
        self.update_subscription(id);
    }

    fn delete_subscription(&mut self, sub_id: &str) {
        self.store.subscriptions.retain(|s| s.id != sub_id);
        self.nodes.retain(|n| n.subscription_id != sub_id);
        let selected_gone = self
            .store
            .selected
            .map(|id| !self.nodes.iter().any(|n| n.id == id))
            .unwrap_or(false);
        if selected_gone {
            self.store.selected = None;
        }
        state::save_nodes(&self.paths, &self.nodes);
        self.persist();
        self.toast("订阅及其节点已删除");
    }

    // ------------------------------------------------------------------
    // Speed test + exit probe
    // ------------------------------------------------------------------

    fn test_delays(&mut self, auto_pick: bool) {
        if self.testing {
            return;
        }
        if !self.engine.is_running() {
            self.toast_err("请先启动内核再测速（真连接测速需要内核在跑）");
            return;
        }
        let indices = self.shown_indices();
        let items: Vec<(u64, String)> = indices
            .iter()
            .filter_map(|&i| {
                let node = &self.nodes[i];
                self.engine
                    .mapping
                    .get(&node.id)
                    .map(|name| (node.id, name.clone()))
            })
            .take(300)
            .collect();
        if items.is_empty() {
            self.toast_err("当前列表里没有可测速的节点");
            return;
        }
        let total = items.len();
        self.testing = true;
        self.tested = 0;
        self.test_total = total;
        self.auto_pick = auto_pick;
        self.latency.clear();
        push_log(&self.logs, "app", format!("开始真连接测速: {total} 个节点"));
        let tx = self.tx.clone();
        let queue = Arc::new(Mutex::new(VecDeque::from(items)));
        let workers = 8.min(total);
        let port = self.engine.controller_port;
        let secret = self.engine.secret.clone();
        let url = self.store.settings.test_url.clone();
        let timeout = self.store.settings.test_timeout_ms.max(1000);
        std::thread::spawn(move || {
            let mut handles = Vec::new();
            for _ in 0..workers {
                let q = queue.clone();
                let tx = tx.clone();
                let url = url.clone();
                let secret = secret.clone();
                handles.push(std::thread::spawn(move || loop {
                    let item = { q.lock().ok().and_then(|mut q| q.pop_front()) };
                    let Some((id, name)) = item else { break };
                    let ms = net::delay(port, &secret, &name, &url, timeout);
                    let _ = tx.send(Msg::Delay { id, ms });
                }));
            }
            for h in handles {
                let _ = h.join();
            }
            let _ = tx.send(Msg::DelayDone { total });
        });
    }

    fn check_exit(&mut self) {
        if self.checking_exit {
            return;
        }
        if !self.engine.is_running() {
            self.toast_err("请先启动内核再检测出口");
            return;
        }
        self.checking_exit = true;
        self.exit_err = None;
        let tx = self.tx.clone();
        let port = self.engine.mixed_port;
        let url = self.store.settings.current_info_url.clone();
        std::thread::spawn(move || {
            let r = net::check_exit(port, &url);
            let _ = tx.send(Msg::ExitDone(r));
        });
    }

    fn poll_engine(&mut self) {
        if !self.engine.is_running() {
            return;
        }
        let now = Instant::now();
        if now.duration_since(self.last_poll) < Duration::from_millis(900) {
            return;
        }
        let dt = now.duration_since(self.last_poll).as_secs_f32().max(0.2);
        self.last_poll = now;
        let Ok(value) = net::connections(self.engine.controller_port, &self.engine.secret) else {
            return;
        };
        let down = value["downloadTotal"].as_u64().unwrap_or(0);
        let up = value["uploadTotal"].as_u64().unwrap_or(0);
        let dd = down.saturating_sub(self.last_down);
        let du = up.saturating_sub(self.last_up);
        self.last_down = down;
        self.last_up = up;
        self.total_down = down;
        self.total_up = up;
        self.down_rate = (dd as f32 / dt) as u64;
        self.up_rate = (du as f32 / dt) as u64;
        self.rate_hist
            .push_back((self.down_rate as f32, self.up_rate as f32));
        while self.rate_hist.len() > 48 {
            self.rate_hist.pop_front();
        }
        let mut rows = Vec::new();
        for item in value["connections"].as_array().cloned().unwrap_or_default() {
            let host_field = item["metadata"]["host"].as_str().unwrap_or("").to_string();
            let ip = item["metadata"]["destinationIP"].as_str().unwrap_or("").to_string();
            let port = item["metadata"]["destinationPort"].as_str().unwrap_or("").to_string();
            let dest = if ip.is_empty() {
                String::new()
            } else {
                format!("{ip}:{port}")
            };
            let chain = item["chains"]
                .as_array()
                .map(|list| {
                    list.iter()
                        .filter_map(|v| v.as_str())
                        .collect::<Vec<_>>()
                        .join(" → ")
                })
                .unwrap_or_default();
            rows.push(ConnRow {
                id: item["id"].as_str().unwrap_or("").to_string(),
                host: if host_field.is_empty() { dest } else { host_field },
                rule: item["rule"].as_str().unwrap_or("--").to_string(),
                chain,
                upload: item["upload"].as_u64().unwrap_or(0),
                download: item["download"].as_u64().unwrap_or(0),
                start: item["start"].as_str().unwrap_or("").to_string(),
                network: item["metadata"]["network"].as_str().unwrap_or("").to_string(),
            });
        }
        rows.sort_by(|a, b| (b.upload + b.download).cmp(&(a.upload + a.download)));
        rows.truncate(300);
        self.conns = rows;
        self.conns_at = Some(now);
    }

    fn refresh_rules(&mut self) {
        if !self.engine.is_running() {
            self.rules.clear();
            return;
        }
        if let Ok(list) = net::rules(self.engine.controller_port, &self.engine.secret) {
            self.rules = list;
            self.rules_at = Some(Instant::now());
        }
    }

    // ------------------------------------------------------------------
    // Filtering
    // ------------------------------------------------------------------

    fn shown_indices(&self) -> Vec<usize> {
        let q = self.query.trim().to_lowercase();
        let mut list: Vec<usize> = (0..self.nodes.len())
            .filter(|&i| {
                let n = &self.nodes[i];
                if self.only_alive && self.latency.get(&n.id).copied().unwrap_or(0) <= 0 {
                    return false;
                }
                if q.is_empty() {
                    return true;
                }
                n.name.to_lowercase().contains(&q)
                    || n.server.to_lowercase().contains(&q)
                    || n.protocol.as_str().contains(&q)
                    || n.country
                        .as_deref()
                        .map(|c| c.to_lowercase().contains(&q))
                        .unwrap_or(false)
            })
            .collect();
        if self.sort_latency {
            list.sort_by_key(|&i| {
                let id = self.nodes[i].id;
                match self.latency.get(&id) {
                    Some(&ms) if ms > 0 => ms,
                    Some(_) => i64::MAX / 2,
                    None => i64::MAX / 2 + 1,
                }
            });
        }
        list
    }

    fn alive_count(&self) -> usize {
        if self.latency.is_empty() {
            return 0;
        }
        self.nodes
            .iter()
            .filter(|n| self.latency.get(&n.id).copied().unwrap_or(0) > 0)
            .count()
    }

    fn selected_node(&self) -> Option<&Node> {
        let id = self.store.selected?;
        self.nodes.iter().find(|n| n.id == id)
    }

    // ------------------------------------------------------------------
    // Main loop
    // ------------------------------------------------------------------

    fn handle_messages(&mut self) {
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                Msg::SubDone {
                    sub_id,
                    name,
                    result,
                } => match result {
                    Ok((new_nodes, _bytes)) => {
                        let count = new_nodes.len();
                        self.nodes.retain(|n| n.subscription_id != sub_id);
                        self.nodes.extend(new_nodes);
                        state::save_nodes(&self.paths, &self.nodes);
                        if let Some(sub) = self
                            .store
                            .subscriptions
                            .iter_mut()
                            .find(|s| s.id == sub_id)
                        {
                            sub.node_count = count;
                            sub.last_updated = Some(chrono::Utc::now().timestamp());
                            sub.last_error = None;
                        }
                        self.persist();
                        self.latency.clear();
                        self.only_alive = false;
                        if self.engine.is_running() {
                            push_log(&self.logs, "app", "节点已更新，重启内核后生效");
                            self.toast(format!("订阅「{name}」已更新: {count} 个节点（重启内核后生效）"));
                        } else {
                            self.toast(format!("订阅「{name}」已更新: {count} 个节点"));
                        }
                    }
                    Err(e) => {
                        if let Some(sub) = self
                            .store
                            .subscriptions
                            .iter_mut()
                            .find(|s| s.id == sub_id)
                        {
                            sub.last_error = Some(e.clone());
                        }
                        self.persist();
                        self.toast_err(format!("订阅「{name}」更新失败: {e}"));
                    }
                },
                Msg::Delay { id, ms } => {
                    self.latency.insert(id, ms);
                    self.tested += 1;
                }
                Msg::DelayDone { total } => {
                    self.testing = false;
                    let alive = self
                        .nodes
                        .iter()
                        .filter(|n| self.latency.get(&n.id).copied().unwrap_or(0) > 0)
                        .count();
                    push_log(&self.logs, "app", format!("测速完成: {total} 个节点，{alive} 个可用"));
                    if self.auto_pick {
                        self.auto_pick = false;
                        if let Some(best) = self
                            .nodes
                            .iter()
                            .filter_map(|n| {
                                let ms = *self.latency.get(&n.id)?;
                                if ms > 0 {
                                    Some((ms, n.id))
                                } else {
                                    None
                                }
                            })
                            .min_by_key(|(ms, _)| *ms)
                            .map(|(_, id)| id)
                        {
                            self.select_node(best, false);
                        } else {
                            self.toast_err("全部节点都测不通，没有可选的节点");
                        }
                    } else {
                        self.toast(format!("测速完成: {alive} 个可用"));
                    }
                }
                Msg::ExitDone(result) => {
                    self.checking_exit = false;
                    match result {
                        Ok(info) => {
                            self.exit_err = None;
                            self.exit_info = Some(info);
                        }
                        Err(e) => {
                            self.exit_err = Some(e);
                        }
                    }
                }
            }
        }
    }

    fn sidebar(&mut self, ctx: &egui::Context) {
        let p = self.p;
        let dark = self.dark();
        let mut toggle_theme = false;
        let panel = egui::SidePanel::left("nav")
            .resizable(false)
            .exact_width(176.0)
            .frame(
                egui::Frame::none()
                    .fill(p.sidebar)
                    .inner_margin(Margin::symmetric(12.0, 14.0)),
            );
        panel.show(ctx, |ui| {
            // brand
            ui.horizontal(|ui| {
                if let Some(tex) = &self.icon_tex {
                    ui.add(
                        egui::Image::new((tex.id(), egui::vec2(34.0, 34.0)))
                            .rounding(Rounding::same(9.0)),
                    );
                }
                ui.vertical(|ui| {
                    ui.add_space(1.0);
                    ui.label(bold("FluxTunnel", 16.5).color(p.text));
                    ui.label(regular("NATIVE DESKTOP", 8.5).color(p.muted));
                });
            });
            ui.add_space(14.0);
            for page in [
                Page::Home,
                Page::Nodes,
                Page::Subs,
                Page::Connections,
                Page::Rules,
                Page::Logs,
                Page::Settings,
            ] {
                let active = self.page == page;
                let (rect, resp) = ui.allocate_exact_size(
                    egui::vec2(ui.available_width(), 36.0),
                    Sense::click(),
                );
                let painter = ui.painter();
                if active {
                    painter.rect_filled(rect, Rounding::same(8.0), p.accent_soft);
                } else if resp.hovered() {
                    painter.rect_filled(rect, Rounding::same(8.0), p.card2);
                }
                let color = if active { p.accent } else { p.text2 };
                painter.text(
                    rect.left_center() + egui::vec2(12.0, 0.0),
                    Align2::LEFT_CENTER,
                    page.glyph(),
                    FontId::new(14.0, FontFamily::Proportional),
                    color,
                );
                painter.text(
                    rect.left_center() + egui::vec2(34.0, 0.0),
                    Align2::LEFT_CENTER,
                    page.title(),
                    FontId::new(13.5, if active { theme::bold_family() } else { FontFamily::Proportional }),
                    color,
                );
                if page == Page::Nodes {
                    painter.text(
                        rect.right_center() - egui::vec2(10.0, 0.0),
                        Align2::RIGHT_CENTER,
                        format!("{}", self.nodes.len()),
                        FontId::new(11.0, FontFamily::Proportional),
                        p.muted,
                    );
                }
                if resp.clicked() {
                    self.page = page;
                    if page == Page::Rules {
                        self.refresh_rules();
                    }
                }
            }

            // bottom
            ui.with_layout(egui::Layout::bottom_up(Align::LEFT), |ui| {
                ui.label(regular(format!("FluxTunnel v{APP_VERSION}"), 11.0).color(p.muted));
                ui.add_space(2.0);
                let label = if dark { "☀ 浅色主题" } else { "◐ 深色主题" };
                if ui
                    .add(
                        egui::Button::new(regular(label, 12.5).color(p.muted))
                            .frame(false),
                    )
                    .clicked()
                {
                    toggle_theme = true;
                }
                ui.add_space(4.0);
                // status mini
                let (dot, text) = match &self.engine.phase {
                    Phase::Running => (p.green, "已连接"),
                    Phase::Starting => (p.warn, "启动中"),
                    Phase::Failed(_) => (p.red, "内核异常"),
                    Phase::Stopped => (p.muted, "未连接"),
                };
                ui.horizontal(|ui| {
                    let (rect, _) =
                        ui.allocate_exact_size(egui::vec2(8.0, 8.0), Sense::hover());
                    ui.painter().circle_filled(rect.center(), 4.0, dot);
                    ui.label(regular(text, 12.0).color(p.text2));
                });
            });
        });
        if toggle_theme {
            self.set_theme(!dark);
        }
    }

    fn toast_view(&mut self, ctx: &egui::Context) {
        let Some((msg, at)) = &self.toast else { return };
        if at.elapsed() > Duration::from_millis(3600) {
            self.toast = None;
            return;
        }
        let err = self.toast_err;
        let p = self.p;
        let msg = msg.clone();
        let bg = if err { p.red } else { Color32::from_rgb(0x1f, 0x29, 0x37) };
        egui::Area::new(egui::Id::new("toast"))
            .anchor(Align2::CENTER_BOTTOM, egui::vec2(0.0, -22.0))
            .interactable(false)
            .show(ctx, |ui| {
                egui::Frame::none()
                    .fill(bg)
                    .rounding(Rounding::same(10.0))
                    .inner_margin(Margin::symmetric(16.0, 9.0))
                    .show(ui, |ui| {
                        ui.label(regular(msg, 13.0).color(Color32::WHITE));
                    });
            });
        ctx.request_repaint_after(Duration::from_millis(120));
    }
}

// ---------------------------------------------------------------------------
// Widgets
// ---------------------------------------------------------------------------

fn card_frame(p: &Palette) -> egui::Frame {
    egui::Frame::none()
        .fill(p.card)
        .rounding(Rounding::same(12.0))
        .stroke(Stroke::new(1.0, p.border))
        .inner_margin(Margin::same(16.0))
}

fn full_card<R>(ui: &mut egui::Ui, p: &Palette, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let width = ui.available_width();
    let resp = card_frame(p).show(ui, |ui| {
        ui.set_min_width(width - 32.0);
        ui.set_max_width(width - 32.0);
        add(ui)
    });
    resp.inner
}

fn pill(ui: &mut egui::Ui, text: &str, fg: Color32, bg: Color32) {
    egui::Frame::none()
        .fill(bg)
        .rounding(Rounding::same(999.0))
        .inner_margin(Margin::symmetric(8.0, 3.0))
        .show(ui, |ui| {
            ui.add_space(-2.0);
            ui.label(regular(text, 11.0).color(fg));
            ui.add_space(-2.0);
        });
}

fn soft(color: Color32, bg: Color32) -> Color32 {
    let mix = |a: u8, b: u8| ((a as u16 * 22 + b as u16 * 78) / 100) as u8;
    Color32::from_rgb(
        mix(color.r(), bg.r()),
        mix(color.g(), bg.g()),
        mix(color.b(), bg.b()),
    )
}

fn accent_button(ui: &mut egui::Ui, p: &Palette, text: &str, enabled: bool) -> bool {
    let btn = egui::Button::new(regular(text, 13.0).color(Color32::WHITE))
        .fill(if enabled { p.accent } else { p.accent.gamma_multiply(0.45) })
        .stroke(Stroke::NONE)
        .rounding(Rounding::same(8.0))
        .min_size(egui::vec2(0.0, 30.0));
    ui.add_enabled(enabled, btn).clicked()
}

fn ghost_button(ui: &mut egui::Ui, p: &Palette, text: &str) -> bool {
    let btn = egui::Button::new(regular(text, 13.0).color(p.text2))
        .fill(p.card2)
        .stroke(Stroke::new(1.0, p.border))
        .rounding(Rounding::same(8.0))
        .min_size(egui::vec2(0.0, 30.0));
    ui.add(btn).clicked()
}

/// iOS-style toggle. Returns true when clicked.
fn toggle(ui: &mut egui::Ui, p: &Palette, on: bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(40.0, 22.0), Sense::click());
    let painter = ui.painter();
    let bg = if on { p.accent } else { soft(p.muted, p.card) };
    painter.rect_filled(rect, Rounding::same(11.0), bg);
    let cx = if on {
        rect.right() - 11.0
    } else {
        rect.left() + 11.0
    };
    painter.circle_filled(egui::pos2(cx, rect.center().y), 8.5, Color32::WHITE);
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp.clicked()
}

fn segmented(ui: &mut egui::Ui, p: &Palette, options: &[(&str, &str)], current: &str) -> Option<String> {
    let mut picked = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        for (value, label) in options {
            let active = *value == current;
            let text = regular(*label, 12.5).color(if active { Color32::WHITE } else { p.text2 });
            let btn = egui::Button::new(text)
                .fill(if active { p.accent } else { p.card })
                .stroke(if active { Stroke::NONE } else { Stroke::new(1.0, p.border) })
                .rounding(Rounding::same(7.0))
                .min_size(egui::vec2(0.0, 26.0));
            if ui.add(btn).clicked() && !active {
                picked = Some(value.to_string());
            }
        }
    });
    picked
}

fn mode_label(mode: &str) -> &'static str {
    match mode {
        "global" => "全局",
        "direct" => "直连",
        _ => "规则",
    }
}

fn proto_label(node: &Node) -> String {
    node.protocol.as_str().to_uppercase()
}

fn truncate_chars(text: &str, max: usize) -> String {
    let count = text.chars().count();
    if count <= max {
        text.to_string()
    } else {
        let mut out: String = text.chars().take(max.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}

fn fmt_bytes(n: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut value = n as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{n} B")
    } else {
        format!("{value:.2} {}", UNITS[unit])
    }
}

fn fmt_rate(bytes_per_sec: u64) -> String {
    format!("{}/s", fmt_bytes(bytes_per_sec))
}

fn fmt_duration(start: &str) -> String {
    let Ok(t) = chrono::DateTime::parse_from_rfc3339(start) else {
        return "--".to_string();
    };
    let secs = chrono::Utc::now().signed_duration_since(t).num_seconds().max(0);
    if secs < 60 {
        format!("{secs}s")
    } else if secs < 3600 {
        format!("{}m {}s", secs / 60, secs % 60)
    } else {
        format!("{}h {}m", secs / 3600, (secs % 3600) / 60)
    }
}

fn fmt_uptime(secs: u64) -> String {
    if secs < 60 {
        format!("{secs} 秒")
    } else if secs < 3600 {
        format!("{} 分 {} 秒", secs / 60, secs % 60)
    } else {
        format!("{} 时 {} 分", secs / 3600, (secs % 3600) / 60)
    }
}

fn fmt_when(ts: Option<i64>) -> String {
    let Some(ts) = ts else { return "从未更新".to_string() };
    chrono::DateTime::from_timestamp(ts, 0)
        .map(|t| t.with_timezone(&chrono::Local).format("%m-%d %H:%M").to_string())
        .unwrap_or_else(|| "从未更新".to_string())
}

fn load_icon_texture(ctx: &egui::Context) -> Option<egui::TextureHandle> {
    let bytes = include_bytes!("../assets/icon.png");
    let img = image::load_from_memory(bytes).ok()?.to_rgba8();
    let (w, h) = img.dimensions();
    let pixel = egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], img.as_raw());
    Some(ctx.load_texture("flux-logo", pixel, egui::TextureOptions::LINEAR))
}

// ---------------------------------------------------------------------------
// Pages
// ---------------------------------------------------------------------------

impl FluxApp {
    fn page_home(&mut self, ui: &mut egui::Ui) {
        let p = self.p;
        let running = self.engine.is_running();
        let starting = self.engine.phase == Phase::Starting;
        let mode = self.store.settings.mode.clone();
        let sysproxy_on = self.store.settings.system_proxy_mode == "auto";
        let auto_connect = self.store.settings.auto_connect;
        let selected_name = self
            .selected_node()
            .map(|n| n.name.clone())
            .unwrap_or_else(|| "未选择节点".to_string());
        let selected_proto = self.selected_node().map(proto_label).unwrap_or_default();
        let selected_latency = self.store.selected.and_then(|id| self.latency.get(&id).copied());
        let uptime = self.engine.uptime();

        // ---- header ----
        ui.horizontal(|ui| {
            ui.label(bold("首页", 22.0).color(p.text));
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                let btn_text = if running || starting { "停止" } else { "启动" };
                if accent_button(ui, &p, btn_text, true) {
                    if running || starting {
                        self.stop_engine();
                    } else {
                        self.start_engine();
                    }
                }
                // status pill
                let (dot, label) = match &self.engine.phase {
                    Phase::Running => (p.green, "已连接".to_string()),
                    Phase::Starting => (p.warn, "启动中…".to_string()),
                    Phase::Failed(e) => (p.red, truncate_chars(e, 18)),
                    Phase::Stopped => (p.muted, "未连接".to_string()),
                };
                egui::Frame::none()
                    .fill(p.card)
                    .rounding(Rounding::same(999.0))
                    .stroke(Stroke::new(1.0, p.border))
                    .inner_margin(Margin::symmetric(10.0, 5.0))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 5.0;
                            let (rect, _) = ui.allocate_exact_size(egui::vec2(8.0, 8.0), Sense::hover());
                            ui.painter().circle_filled(rect.center(), 4.0, dot);
                            ui.label(regular(label, 12.0).color(p.text2));
                        });
                    });
            });
        });
        ui.add_space(6.0);

        // ---- hero card: current exit + traffic ----
        full_card(ui, &p, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.set_min_width(ui.available_width() - 300.0);
                    ui.label(regular("当前出口", 12.0).color(p.muted));
                    ui.add_space(2.0);
                    ui.label(bold(truncate_chars(&selected_name, 34), 20.0).color(p.text));
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if !selected_proto.is_empty() {
                            pill(ui, &selected_proto, p.accent, p.accent_soft);
                        }
                        if let Some(ms) = selected_latency {
                            if ms > 0 {
                                pill(ui, &format!("{ms} ms"), p.green, soft(p.green, p.card));
                            } else {
                                pill(ui, "超时", p.red, soft(p.red, p.card));
                            }
                        } else {
                            pill(ui, "未测速", p.muted, p.card2);
                        }
                        match (&self.exit_info, &self.exit_err) {
                            (Some(info), _) => pill(
                                ui,
                                &format!(
                                    "出口 {} · {}",
                                    info.ip,
                                    if info.country.is_empty() { "?".to_string() } else { info.country.clone() }
                                ),
                                p.text2,
                                p.card2,
                            ),
                            (None, Some(_)) => pill(ui, "出口检测失败", p.red, soft(p.red, p.card)),
                            _ => {}
                        }
                    });
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        let t = if running { "断开连接" } else { "启动连接" };
                        if accent_button(ui, &p, t, !starting) {
                            if running {
                                self.stop_engine();
                            } else {
                                self.start_engine();
                            }
                        }
                        if ghost_button(ui, &p, "测速并选最快") {
                            self.test_delays(true);
                        }
                        if ghost_button(ui, &p, if self.checking_exit { "检测中…" } else { "出口检测" }) {
                            self.check_exit();
                        }
                    });
                });
                // traffic chart
                ui.vertical(|ui| {
                    ui.set_min_width(270.0);
                    ui.horizontal(|ui| {
                        ui.label(regular("下载", 11.0).color(p.muted));
                        ui.label(bold(fmt_rate(self.down_rate), 13.0).color(p.accent));
                        ui.add_space(10.0);
                        ui.label(regular("上传", 11.0).color(p.muted));
                        ui.label(bold(fmt_rate(self.up_rate), 13.0).color(p.green));
                    });
                    ui.add_space(4.0);
                    let (rect, _) = ui.allocate_exact_size(
                        egui::vec2(ui.available_width(), 70.0),
                        Sense::hover(),
                    );
                    let painter = ui.painter();
                    painter.rect_filled(rect, Rounding::same(8.0), p.card2);
                    let hist = &self.rate_hist;
                    let max_val = hist
                        .iter()
                        .flat_map(|(d, u)| [*d, *u])
                        .fold(1.0f32, f32::max);
                    let n = hist.len().max(2);
                    let w = rect.width() - 12.0;
                    let draw_line = |idx: usize, color: Color32| {
                        let pts: Vec<egui::Pos2> = hist
                            .iter()
                            .enumerate()
                            .map(|(i, sample)| {
                                let v = if idx == 0 { sample.0 } else { sample.1 };
                                let x = rect.left() + 6.0 + w * (i as f32 / (n - 1) as f32);
                                let y = rect.bottom() - 6.0
                                    - (rect.height() - 12.0) * (v / max_val).clamp(0.0, 1.0);
                                egui::pos2(x, y)
                            })
                            .collect();
                        if pts.len() >= 2 {
                            painter.add(egui::Shape::line(pts, Stroke::new(1.6, color)));
                        }
                    };
                    draw_line(0, p.accent);
                    draw_line(1, p.green);
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.label(regular(format!("本次下载 {}", fmt_bytes(self.total_down)), 11.0).color(p.muted));
                        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                            ui.label(regular(format!("上传 {}", fmt_bytes(self.total_up)), 11.0).color(p.muted));
                        });
                    });
                });
            });
        });
        ui.add_space(10.0);

        // ---- stat cards ----
        let stats: [(String, String, Color32); 4] = [
            ("上传速度".into(), fmt_rate(self.up_rate), p.green),
            ("下载速度".into(), fmt_rate(self.down_rate), p.accent),
            (
                "可用节点".into(),
                if self.latency.is_empty() { "—".into() } else { format!("{}", self.alive_count()) },
                p.green,
            ),
            ("节点总数".into(), format!("{}", self.nodes.len()), p.warn),
        ];
        let gap = 10.0;
        let col_w = (ui.available_width() - gap * 3.0) / 4.0;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for (label, value, color) in &stats {
                let (rect, _) = ui.allocate_exact_size(egui::vec2(col_w, 62.0), Sense::hover());
                let painter = ui.painter();
                painter.rect_filled(rect, Rounding::same(12.0), p.card);
                painter.rect_stroke(rect, Rounding::same(12.0), Stroke::new(1.0, p.border));
                let circle = egui::pos2(rect.left() + 28.0, rect.center().y);
                painter.circle_filled(circle, 15.0, soft(*color, p.card));
                painter.circle_stroke(circle, 5.0, Stroke::new(2.0, *color));
                painter.text(
                    egui::pos2(rect.left() + 52.0, rect.center().y - 11.0),
                    Align2::LEFT_CENTER,
                    label,
                    FontId::new(11.5, FontFamily::Proportional),
                    p.muted,
                );
                painter.text(
                    egui::pos2(rect.left() + 52.0, rect.center().y + 8.0),
                    Align2::LEFT_CENTER,
                    value,
                    FontId::new(16.0, theme::bold_family()),
                    *color,
                );
            }
        });
        ui.add_space(10.0);

        // ---- two columns: mode / quick actions ----
        ui.columns(2, |cols| {
            full_card(&mut cols[0], &p, |ui| {
                ui.label(bold("代理模式", 15.0).color(p.text));
                ui.label(regular("规则模式按分流规则匹配，全局模式代理全部流量", 11.5).color(p.muted));
                ui.add_space(8.0);
                if let Some(pick) = segmented(
                    ui,
                    &p,
                    &[("rule", "规则"), ("global", "全局"), ("direct", "直连")],
                    &mode,
                ) {
                    self.set_mode(&pick);
                }
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(bold("代理网络（系统代理）", 13.0).color(p.text));
                        ui.label(
                            regular(
                                if sysproxy_on {
                                    "已把系统代理指向本地混合端口"
                                } else {
                                    "当前关闭：系统流量不经过代理"
                                },
                                11.0,
                            )
                            .color(p.muted),
                        );
                    });
                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                        if toggle(ui, &p, sysproxy_on) {
                            self.set_sysproxy(!sysproxy_on);
                        }
                    });
                });
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(bold("自动连接", 13.0).color(p.text));
                        ui.label(regular("启动 FluxTunnel 时自动启动引擎", 11.0).color(p.muted));
                    });
                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                        if toggle(ui, &p, auto_connect) {
                            self.store.settings.auto_connect = !auto_connect;
                            self.persist();
                        }
                    });
                });
            });

            full_card(&mut cols[1], &p, |ui| {
                ui.label(bold("快捷操作", 15.0).color(p.text));
                ui.add_space(8.0);
                ui.columns(2, |c2| {
                    let mut do_update = false;
                    if quick_action(&mut c2[0], &p, "⟳", "更新订阅", "重新拉取全部订阅") {
                        do_update = true;
                    }
                    let mut do_restart = false;
                    if quick_action(&mut c2[1], &p, "↻", "重启引擎", "应用最新配置") {
                        do_restart = true;
                    }
                    let mut go_nodes = false;
                    if quick_action(&mut c2[0], &p, "☰", "节点列表", "选择节点 / 测速") {
                        go_nodes = true;
                    }
                    let mut do_exit = false;
                    if quick_action(&mut c2[1], &p, "◎", "出口检测", "看真实出口 IP") {
                        do_exit = true;
                    }
                    if do_update {
                        if let Some(sub) = self.store.subscriptions.first() {
                            let id = sub.id.clone();
                            self.update_subscription(id);
                        } else {
                            self.toast_err("还没有订阅，请先到「订阅」页添加");
                        }
                    }
                    if do_restart {
                        self.restart_engine();
                    }
                    if go_nodes {
                        self.page = Page::Nodes;
                    }
                    if do_exit {
                        self.check_exit();
                    }
                });
                ui.add_space(6.0);
                let info = match (&self.engine.phase, uptime) {
                    (Phase::Running, Some(secs)) => format!(
                        "内核 {} · 已运行 {} · 混合端口 {}",
                        self.engine.version.clone().unwrap_or_default(),
                        fmt_uptime(secs),
                        self.engine.mixed_port
                    ),
                    (Phase::Starting, _) => "内核启动中，等待控制接口就绪…".to_string(),
                    (Phase::Failed(e), _) => e.clone(),
                    _ => "内核未运行".to_string(),
                };
                ui.label(regular(info, 11.0).color(p.muted));
            });
        });
    }

    fn page_nodes(&mut self, ui: &mut egui::Ui) {
        let p = self.p;
        let total = self.nodes.len();
        let shown = self.shown_indices();
        ui.horizontal(|ui| {
            ui.label(bold("代理节点", 22.0).color(p.text));
            ui.label(regular(format!("共 {total} 个，当前显示 {} 个", shown.len()), 12.0).color(p.muted));
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                let label = if self.testing {
                    format!("测速中 {}/{}", self.tested, self.test_total)
                } else {
                    "真连接测速".to_string()
                };
                if accent_button(ui, &p, &label, !self.testing) && !self.testing {
                    self.test_delays(false);
                }
            });
        });
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let search = egui::TextEdit::singleline(&mut self.query)
                .hint_text("搜索节点名 / 服务器 / 协议")
                .desired_width(280.0);
            egui::Frame::none()
                .fill(p.card)
                .rounding(Rounding::same(8.0))
                .stroke(Stroke::new(1.0, p.border))
                .inner_margin(Margin::symmetric(10.0, 6.0))
                .show(ui, |ui| {
                    ui.add(search);
                });
            let alive_label = if self.latency.is_empty() {
                "只看可用".to_string()
            } else {
                format!("只看可用 {}", self.alive_count())
            };
            if chip(ui, &p, &alive_label, self.only_alive) {
                self.only_alive = !self.only_alive;
            }
            if chip(ui, &p, "按延迟排序", self.sort_latency) {
                self.sort_latency = !self.sort_latency;
            }
            if !self.latency.is_empty() {
                ui.label(
                    regular(
                        format!("已测 {} 个，可用 {}", self.latency.len(), self.alive_count()),
                        11.5,
                    )
                    .color(p.muted),
                );
            }
        });
        ui.add_space(6.0);

        let full_w = ui.available_width();
        let rest_h = ui.available_height();
        egui::Frame::none()
            .fill(p.card)
            .rounding(Rounding::same(12.0))
            .stroke(Stroke::new(1.0, p.border))
            .inner_margin(Margin::symmetric(6.0, 6.0))
            .show(ui, |ui| {
                ui.set_min_width(full_w - 12.0);
                ui.set_max_width(full_w - 12.0);
                ui.set_min_height(rest_h - 12.0);
                let row_h = 42.0;
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show_rows(ui, row_h, shown.len(), |ui, range| {
                        for idx in range {
                            let node = &self.nodes[shown[idx]];
                            let selected = self.store.selected == Some(node.id);
                            let (rect, resp) = ui.allocate_exact_size(
                                egui::vec2(ui.available_width(), row_h - 2.0),
                                Sense::click(),
                            );
                            if resp.hovered() {
                                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                            }
                            let painter = ui.painter();
                            if selected {
                                painter.rect_filled(rect, Rounding::same(8.0), p.accent_soft);
                            } else if resp.hovered() {
                                painter.rect_filled(rect, Rounding::same(8.0), p.card2);
                            }
                            // latency pill
                            let lat_rect = egui::Rect::from_min_size(
                                egui::pos2(rect.left() + 8.0, rect.center().y - 11.0),
                                egui::vec2(58.0, 22.0),
                            );
                            let (ms_text, lat_fg, lat_bg) = match self.latency.get(&node.id) {
                                Some(&ms) if ms > 0 => (
                                    format!("{ms} ms"),
                                    if ms < 300 { p.green } else { p.warn },
                                    soft(if ms < 300 { p.green } else { p.warn }, p.card),
                                ),
                                Some(_) => ("超时".to_string(), p.red, soft(p.red, p.card)),
                                None => ("—".to_string(), p.muted, p.card2),
                            };
                            painter.rect_filled(lat_rect, Rounding::same(999.0), lat_bg);
                            painter.text(
                                lat_rect.center(),
                                Align2::CENTER_CENTER,
                                ms_text,
                                FontId::new(11.0, FontFamily::Proportional),
                                lat_fg,
                            );
                            // protocol pill on the right
                            let proto = proto_label(node);
                            let proto_w = 12.0 + proto.chars().count() as f32 * 7.0;
                            let proto_rect = egui::Rect::from_min_size(
                                egui::pos2(rect.right() - proto_w - 10.0, rect.center().y - 10.0),
                                egui::vec2(proto_w, 20.0),
                            );
                            painter.rect_filled(proto_rect, Rounding::same(999.0), p.card2);
                            painter.text(
                                proto_rect.center(),
                                Align2::CENTER_CENTER,
                                &proto,
                                FontId::new(10.5, FontFamily::Proportional),
                                p.text2,
                            );
                            // node name
                            let name_max = ((rect.width() - 58.0 - proto_w - 60.0) / 13.0) as usize;
                            painter.text(
                                egui::pos2(lat_rect.right() + 12.0, rect.center().y),
                                Align2::LEFT_CENTER,
                                truncate_chars(&node.name, name_max.max(8)),
                                FontId::new(13.5, FontFamily::Proportional),
                                p.text,
                            );
                            if selected {
                                painter.text(
                                    egui::pos2(proto_rect.left() - 10.0, rect.center().y),
                                    Align2::RIGHT_CENTER,
                                    "当前",
                                    FontId::new(11.0, theme::bold_family()),
                                    p.accent,
                                );
                            }
                            if resp.clicked() {
                                self.select_node(node.id, false);
                            }
                        }
                    });
            });
    }

    fn page_subs(&mut self, ui: &mut egui::Ui) {
        let p = self.p;
        ui.label(bold("订阅", 22.0).color(p.text));
        ui.add_space(4.0);

        let subs = self.store.subscriptions.clone();
        let updating = self.updating.load(Ordering::SeqCst);
        if subs.is_empty() {
            full_card(ui, &p, |ui| {
                ui.label(regular("还没有订阅。在下方添加一个 Clash / V2Ray 订阅链接。", 13.0).color(p.muted));
            });
            ui.add_space(8.0);
        }
        for sub in &subs {
            let mut do_update = false;
            let mut do_delete = false;
            full_card(ui, &p, |ui| {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(bold(sub.name.clone(), 15.0).color(p.text));
                        ui.label(regular(sub.url.clone(), 11.5).color(p.muted));
                    });
                    ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                        if ghost_button(ui, &p, "删除") {
                            do_delete = true;
                        }
                        if accent_button(ui, &p, if updating { "更新中…" } else { "更新" }, !updating) {
                            do_update = true;
                        }
                    });
                });
                ui.add_space(4.0);
                let count = self.nodes.iter().filter(|n| n.subscription_id == sub.id).count();
                ui.label(
                    regular(
                        format!(
                            "上次更新 {} · 当前 {} 个节点 · 每 {} 小时自动更新",
                            fmt_when(sub.last_updated),
                            count,
                            sub.auto_update_hours
                        ),
                        11.5,
                    )
                    .color(p.muted),
                );
                if let Some(err) = &sub.last_error {
                    ui.label(regular(format!("上次失败: {err}"), 11.5).color(p.red));
                }
            });
            ui.add_space(8.0);
            if do_update {
                let id = sub.id.clone();
                self.update_subscription(id);
            }
            if do_delete {
                let id = sub.id.clone();
                self.delete_subscription(&id);
            }
        }

        // add form
        full_card(ui, &p, |ui| {
            ui.label(bold("添加订阅", 15.0).color(p.text));
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let name_edit = egui::TextEdit::singleline(&mut self.sub_name_input)
                    .hint_text("名称（可留空）")
                    .desired_width(140.0);
                egui::Frame::none()
                    .fill(p.card2)
                    .rounding(Rounding::same(8.0))
                    .inner_margin(Margin::symmetric(8.0, 5.0))
                    .show(ui, |ui| {
                        ui.add(name_edit);
                    });
                let url_edit = egui::TextEdit::singleline(&mut self.sub_url_input)
                    .hint_text("https://… 订阅链接（Clash / V2Ray / 明文节点均可）")
                    .desired_width(ui.available_width() - 96.0);
                egui::Frame::none()
                    .fill(p.card2)
                    .rounding(Rounding::same(8.0))
                    .inner_margin(Margin::symmetric(8.0, 5.0))
                    .show(ui, |ui| {
                        ui.add(url_edit);
                    });
                if accent_button(ui, &p, "添加", true) {
                    self.add_subscription();
                }
            });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if toggle(ui, &p, self.via_proxy_sub) {
                    self.via_proxy_sub = !self.via_proxy_sub;
                }
                ui.label(regular("通过本地代理更新订阅（内核运行中时走 127.0.0.1 混合端口）", 11.5).color(p.muted));
            });
        });
        ui.add_space(8.0);

        // builtin fallback
        full_card(ui, &p, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(bold("内置备用节点", 15.0).color(p.text));
                    ui.label(regular("随软件附带的一小组测试节点，离线时可用", 11.5).color(p.muted));
                });
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    if ghost_button(ui, &p, "载入内置节点") {
                        self.load_builtin_nodes();
                    }
                });
            });
        });
    }

    fn page_connections(&mut self, ui: &mut egui::Ui) {
        let p = self.p;
        let running = self.engine.is_running();
        ui.horizontal(|ui| {
            ui.label(bold("连接", 22.0).color(p.text));
            ui.label(
                regular(
                    format!(
                        "活跃 {} 条 · 下载 {} · 上传 {}",
                        self.conns.len(),
                        fmt_bytes(self.total_down),
                        fmt_bytes(self.total_up)
                    ),
                    12.0,
                )
                .color(p.muted),
            );
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                if ghost_button(ui, &p, "全部关闭") && running {
                    let r = net::close_all_connections(self.engine.controller_port, &self.engine.secret);
                    match r {
                        Ok(()) => {
                            self.conns.clear();
                            self.toast("已关闭全部连接");
                        }
                        Err(e) => self.toast_err(e),
                    }
                }
            });
        });
        ui.add_space(4.0);
        if !running {
            full_card(ui, &p, |ui| {
                ui.label(regular("内核未运行，启动后这里会显示实时连接。", 13.0).color(p.muted));
            });
            return;
        }
        let mut close_id: Option<String> = None;
        full_card(ui, &p, |ui| {
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                egui::Grid::new("conn-grid")
                    .num_columns(6)
                    .spacing([14.0, 6.0])
                    .show(ui, |ui| {
                        for h in ["主机", "规则", "链路", "上传", "下载", "时长"] {
                            ui.label(regular(h, 11.5).color(p.muted));
                        }
                        ui.end_row();
                        for row in &self.conns {
                            if ui
                                .add_sized(
                                    [220.0, 18.0],
                                    egui::Label::new(regular(truncate_chars(&row.host, 26), 12.5).color(p.text))
                                        .truncate(),
                                )
                                .clicked()
                            {
                                close_id = Some(row.id.clone());
                            }
                            ui.allocate_ui_with_layout(egui::vec2(90.0, 18.0), egui::Layout::left_to_right(Align::Center), |ui| {
                                ui.add(egui::Label::new(regular(truncate_chars(&row.rule, 14), 12.0).color(p.text2))
                                    .truncate());
                            });
                            ui.allocate_ui_with_layout(egui::vec2(200.0, 18.0), egui::Layout::left_to_right(Align::Center), |ui| {
                                ui.add(egui::Label::new(regular(truncate_chars(&row.chain, 24), 12.0).color(p.text2))
                                    .truncate());
                            });
                            ui.label(regular(fmt_bytes(row.upload), 12.0).color(p.muted));
                            ui.label(regular(fmt_bytes(row.download), 12.0).color(p.muted));
                            ui.label(regular(fmt_duration(&row.start), 12.0).color(p.muted));
                            ui.end_row();
                        }
                    });
            });
        });
        if let Some(id) = close_id {
            let _ = net::close_connection(self.engine.controller_port, &self.engine.secret, &id);
            self.toast("已关闭该连接");
        }
    }

    fn page_rules(&mut self, ui: &mut egui::Ui) {
        let p = self.p;
        let running = self.engine.is_running();
        ui.horizontal(|ui| {
            ui.label(bold("规则", 22.0).color(p.text));
            ui.label(regular(format!("内核当前生效 {} 条", self.rules.len()), 12.0).color(p.muted));
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                if ghost_button(ui, &p, "刷新") {
                    self.refresh_rules();
                }
            });
        });
        ui.add_space(4.0);
        if !running {
            full_card(ui, &p, |ui| {
                ui.label(regular("内核未运行，启动后这里显示实际生效的分流规则。", 13.0).color(p.muted));
            });
            return;
        }
        full_card(ui, &p, |ui| {
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                egui::Grid::new("rule-grid")
                    .num_columns(3)
                    .spacing([14.0, 5.0])
                    .show(ui, |ui| {
                        for h in ["类型", "匹配内容", "出站"] {
                            ui.label(regular(h, 11.5).color(p.muted));
                        }
                        ui.end_row();
                        for (kind, payload, proxy) in &self.rules {
                            ui.label(regular(kind, 12.0).color(p.text2));
                            ui.allocate_ui_with_layout(egui::vec2(320.0, 18.0), egui::Layout::left_to_right(Align::Center), |ui| {
                                ui.add(egui::Label::new(regular(truncate_chars(payload, 40), 12.5).color(p.text))
                                    .truncate());
                            });
                            let color = match proxy.as_str() {
                                "DIRECT" => p.green,
                                "REJECT" | "REJECT-DROP" => p.red,
                                _ => p.accent,
                            };
                            ui.label(regular(proxy, 12.0).color(color));
                            ui.end_row();
                        }
                    });
            });
        });
    }

    fn page_logs(&mut self, ui: &mut egui::Ui) {
        let p = self.p;
        ui.horizontal(|ui| {
            ui.label(bold("日志", 22.0).color(p.text));
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                if ghost_button(ui, &p, "清空") {
                    if let Ok(mut q) = self.logs.lock() {
                        q.clear();
                    }
                }
            });
        });
        ui.add_space(4.0);
        let lines: Vec<LogLine> = self
            .logs
            .lock()
            .map(|q| q.iter().cloned().collect())
            .unwrap_or_default();
        full_card(ui, &p, |ui| {
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .stick_to_bottom(true)
                .show(ui, |ui| {
                    for line in &lines {
                        let color = if line.source == "error" || line.text.contains("error") {
                            p.red
                        } else if line.text.contains("warn") {
                            p.warn
                        } else if line.source == "mihomo" {
                            p.muted
                        } else {
                            p.text2
                        };
                        ui.label(
                            RichText::new(format!("{}  [{}]  {}", line.time, line.source, line.text))
                                .font(FontId::new(11.5, FontFamily::Monospace))
                                .color(color),
                        );
                    }
                    if lines.is_empty() {
                        ui.label(regular("暂无日志", 12.5).color(p.muted));
                    }
                });
        });
    }

    fn page_settings(&mut self, ui: &mut egui::Ui) {
        let p = self.p;
        ui.label(bold("设置", 22.0).color(p.text));
        ui.label(regular("改动即时保存；内核、路由相关项在重启引擎后生效", 12.0).color(p.muted));
        ui.add_space(4.0);

        let mut changed = false;
        let mut restart_needed = false;
        full_card(ui, &p, |ui| {
            ui.label(bold("内核与端口", 15.0).color(p.text));
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(regular("混合端口", 13.0));
                let before = self.store.settings.mixed_port;
                let mut port = before;
                ui.add(egui::DragValue::new(&mut port).range(1024..=65535).speed(1));
                if port != before {
                    self.store.settings.mixed_port = port;
                    changed = true;
                    restart_needed = true;
                }
                ui.add_space(14.0);
                ui.label(regular("控制端口", 13.0));
                let mut cport = self.store.settings.controller_port;
                ui.add(egui::DragValue::new(&mut cport).range(1024..=65535).speed(1));
                if cport != self.store.settings.controller_port {
                    self.store.settings.controller_port = cport;
                    changed = true;
                    restart_needed = true;
                }
                ui.add_space(14.0);
                ui.label(
                    regular(
                        if let Some(path) = self.paths.find_engine() {
                            format!("内核: {}", path.display())
                        } else {
                            "未找到 mihomo 内核".to_string()
                        },
                        11.5,
                    )
                    .color(p.muted),
                );
            });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.label(regular("日志级别", 13.0));
                let current = self.store.settings.log_level.clone();
                if let Some(pick) = segmented(
                    ui,
                    &p,
                    &[("silent", "静默"), ("error", "错误"), ("warning", "警告"), ("info", "信息"), ("debug", "调试")],
                    &current,
                ) {
                    self.store.settings.log_level = pick;
                    changed = true;
                    restart_needed = true;
                }
            });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.label(regular("允许局域网连接", 13.0));
                if toggle(ui, &p, self.store.settings.allow_lan) {
                    self.store.settings.allow_lan = !self.store.settings.allow_lan;
                    changed = true;
                    restart_needed = true;
                }
                ui.add_space(14.0);
                ui.label(regular("启用 IPv6", 13.0));
                if toggle(ui, &p, self.store.settings.ipv6) {
                    self.store.settings.ipv6 = !self.store.settings.ipv6;
                    changed = true;
                    restart_needed = true;
                }
            });
        });
        ui.add_space(8.0);

        full_card(ui, &p, |ui| {
            ui.label(bold("测速与出口检测", 15.0).color(p.text));
            ui.add_space(6.0);
            ui.label(regular("真连接测试 URL", 12.5).color(p.text2));
            let mut test_url = self.store.settings.test_url.clone();
            if ui
                .add(
                    egui::TextEdit::singleline(&mut test_url)
                        .desired_width(ui.available_width() - 8.0),
                )
                .changed()
            {
                self.store.settings.test_url = test_url;
                changed = true;
            }
            ui.add_space(4.0);
            ui.label(regular("连接信息测试网址（出口检测用，返回含 IP 的 JSON）", 12.5).color(p.text2));
            let mut info_url = self.store.settings.current_info_url.clone();
            if ui
                .add(
                    egui::TextEdit::singleline(&mut info_url)
                        .desired_width(ui.available_width() - 8.0),
                )
                .changed()
            {
                self.store.settings.current_info_url = info_url;
                changed = true;
            }
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(regular("测速超时", 12.5));
                let before = self.store.settings.test_timeout_ms;
                let mut t = before;
                ui.add(egui::DragValue::new(&mut t).range(1000..=20000).speed(100));
                if t != before {
                    self.store.settings.test_timeout_ms = t;
                    changed = true;
                }
                ui.label(regular("毫秒", 12.0).color(p.muted));
            });
        });
        ui.add_space(8.0);

        full_card(ui, &p, |ui| {
            ui.label(bold("路由", 15.0).color(p.text));
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(regular("路由预设", 13.0));
                let current = self.store.settings.route_profile.clone();
                if let Some(pick) = segmented(
                    ui,
                    &p,
                    &[("bypass", "绕过大陆"), ("blacklist", "黑名单"), ("global", "全局")],
                    &current,
                ) {
                    self.store.settings.route_profile = pick;
                    changed = true;
                    restart_needed = true;
                }
            });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(regular("广告拦截", 13.0));
                if toggle(ui, &p, self.store.settings.block_ads) {
                    self.store.settings.block_ads = !self.store.settings.block_ads;
                    changed = true;
                    restart_needed = true;
                }
                ui.add_space(14.0);
                ui.label(regular("屏蔽 AAAA 记录", 13.0));
                if toggle(ui, &p, self.store.settings.block_aaaa) {
                    self.store.settings.block_aaaa = !self.store.settings.block_aaaa;
                    changed = true;
                    restart_needed = true;
                }
            });
        });
        ui.add_space(8.0);

        full_card(ui, &p, |ui| {
            ui.label(bold("外观与系统", 15.0).color(p.text));
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(regular("主题", 13.0));
                let current = self.store.settings.theme.clone();
                if let Some(pick) = segmented(ui, &p, &[("light", "浅色"), ("dark", "深色")], &current) {
                    self.set_theme(pick == "dark");
                }
            });
            ui.add_space(6.0);
            ui.label(
                regular(
                    format!(
                        "数据目录: {}",
                        self.paths.config_dir.display()
                    ),
                    11.5,
                )
                .color(p.muted),
            );
            ui.add_space(4.0);
            if ghost_button(ui, &p, "打开数据目录") {
                let dir = self.paths.config_dir.clone();
                #[cfg(windows)]
                {
                    let _ = std::process::Command::new("explorer").arg(&dir).spawn();
                }
                #[cfg(not(windows))]
                {
                    let _ = std::process::Command::new("xdg-open").arg(&dir).spawn();
                }
            }
        });
        ui.add_space(8.0);

        full_card(ui, &p, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(bold("关于 FluxTunnel", 15.0).color(p.text));
                    ui.label(
                        regular(
                            format!(
                                "原生桌面版 v{APP_VERSION} · Rust + egui（非网页壳，无 WebView）",
                            ),
                            11.5,
                        )
                        .color(p.muted),
                    );
                });
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    ui.label(regular("与 Windows / Android 同版本 0.1.20", 11.5).color(p.muted));
                });
            });
        });

        if changed {
            self.persist();
            if restart_needed && self.engine.is_active() {
                self.toast("设置已保存，重启引擎后生效");
            }
        }
    }
}

fn chip(ui: &mut egui::Ui, p: &Palette, text: &str, active: bool) -> bool {
    let btn = egui::Button::new(
        regular(text, 12.0).color(if active { Color32::WHITE } else { p.text2 }),
    )
    .fill(if active { p.accent } else { p.card })
    .stroke(if active { Stroke::NONE } else { Stroke::new(1.0, p.border) })
    .rounding(Rounding::same(999.0))
    .min_size(egui::vec2(0.0, 28.0));
    ui.add(btn).clicked()
}

fn quick_action(ui: &mut egui::Ui, p: &Palette, glyph: &str, title: &str, sub: &str) -> bool {
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, 52.0), Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let painter = ui.painter();
    painter.rect_filled(rect, Rounding::same(10.0), if resp.hovered() { p.accent_soft } else { p.card2 });
    painter.text(
        egui::pos2(rect.left() + 20.0, rect.center().y),
        Align2::CENTER_CENTER,
        glyph,
        FontId::new(15.0, FontFamily::Proportional),
        p.accent,
    );
    painter.text(
        egui::pos2(rect.left() + 38.0, rect.center().y - 9.0),
        Align2::LEFT_CENTER,
        title,
        FontId::new(13.0, theme::bold_family()),
        p.text,
    );
    painter.text(
        egui::pos2(rect.left() + 38.0, rect.center().y + 9.0),
        Align2::LEFT_CENTER,
        sub,
        FontId::new(10.5, FontFamily::Proportional),
        p.muted,
    );
    resp.clicked()
}

impl eframe::App for FluxApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        ctx.request_repaint_after(Duration::from_millis(300));
        // theme sync
        let dark_now = self.store.settings.theme == "dark";
        if self.last_ui_theme_dark != Some(dark_now) {
            self.p = palette(dark_now);
            theme::apply_visuals(ctx, &self.p);
            self.last_ui_theme_dark = Some(dark_now);
        }
        if !self.started_auto {
            self.started_auto = true;
            if self.store.settings.auto_connect && !self.nodes.is_empty() && self.paths.find_engine().is_some() {
                self.start_engine();
            }
        }
        self.handle_messages();
        let just_ready = self.engine.tick(&self.logs);
        if just_ready {
            self.apply_preferred_node();
        }
        self.poll_engine();

        self.sidebar(ctx);
        let p = self.p;
        egui::CentralPanel::default()
            .frame(
                egui::Frame::none()
                    .fill(p.bg)
                    .inner_margin(Margin::symmetric(18.0, 14.0)),
            )
            .show(ctx, |ui| match self.page {
                Page::Home => {
                    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| self.page_home(ui));
                }
                Page::Nodes => self.page_nodes(ui),
                Page::Subs => {
                    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| self.page_subs(ui));
                }
                Page::Connections => self.page_connections(ui),
                Page::Rules => self.page_rules(ui),
                Page::Logs => self.page_logs(ui),
                Page::Settings => {
                    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| self.page_settings(ui));
                }
            });
        self.toast_view(ctx);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if self.store.settings.system_proxy_mode == "auto" {
            let _ = sysproxy::disable(&self.paths.proxy_backup_file());
            self.store.settings.system_proxy = false;
            self.store.settings.system_proxy_mode = "off".to_string();
            self.persist();
        }
        self.engine.stop(&self.logs);
    }
}
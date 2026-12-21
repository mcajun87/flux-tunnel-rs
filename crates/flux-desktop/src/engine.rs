//! mihomo engine lifecycle: generate the Clash config from flux-core, spawn the
//! bundled mihomo binary, capture its logs and track its readiness.

use crate::net;
use crate::state::Paths;
use flux_core::clash::{build_engine_config, EngineOptions};
use flux_core::model::Node;
use flux_core::Settings;
use std::collections::{HashMap, VecDeque};
use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub type LogQueue = Arc<Mutex<VecDeque<LogLine>>>;

#[derive(Clone, Debug)]
pub struct LogLine {
    pub time: String,
    pub source: String,
    pub text: String,
}

pub fn push_log(logs: &LogQueue, source: &str, text: impl Into<String>) {
    let line = LogLine {
        time: chrono::Local::now().format("%H:%M:%S").to_string(),
        source: source.to_string(),
        text: text.into(),
    };
    if let Ok(mut q) = logs.lock() {
        q.push_back(line);
        while q.len() > 800 {
            q.pop_front();
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Phase {
    Stopped,
    Starting,
    Running,
    Failed(String),
}

pub struct Engine {
    pub child: Option<Child>,
    pub phase: Phase,
    pub starting_since: Option<Instant>,
    pub mixed_port: u16,
    pub controller_port: u16,
    pub secret: String,
    /// node id → engine proxy name (what mihomo calls the proxy)
    pub mapping: HashMap<u64, String>,
    /// engine proxy name → node id
    pub by_name: HashMap<String, u64>,
    pub version: Option<String>,
    pub started_at: Option<Instant>,
    /// node id to select as soon as the controller is ready
    pub preferred: Option<u64>,
}

impl Default for Engine {
    fn default() -> Self {
        Self {
            child: None,
            phase: Phase::Stopped,
            starting_since: None,
            mixed_port: 10808,
            controller_port: 9090,
            secret: String::new(),
            mapping: HashMap::new(),
            by_name: HashMap::new(),
            version: None,
            started_at: None,
            preferred: None,
        }
    }
}

impl Engine {
    pub fn is_running(&self) -> bool {
        self.phase == Phase::Running
    }

    pub fn is_active(&self) -> bool {
        matches!(self.phase, Phase::Starting | Phase::Running)
    }

    pub fn uptime(&self) -> Option<u64> {
        self.started_at.map(|t| t.elapsed().as_secs())
    }

    /// Generate the config and spawn mihomo. Non-blocking: readiness is picked
    /// up by [`Engine::tick`].
    pub fn start(
        &mut self,
        paths: &Paths,
        settings: &Settings,
        nodes: &[Node],
        selected: Option<u64>,
        logs: &LogQueue,
    ) -> Result<(), String> {
        self.stop(logs);
        if nodes.is_empty() {
            return Err("还没有节点，请先到「订阅」页更新订阅".to_string());
        }
        let engine_path = paths
            .find_engine()
            .ok_or_else(|| "没有找到 mihomo 内核（应随软件附带，或放到应用目录）".to_string())?;
        push_log(logs, "app", format!("使用内核: {}", engine_path.display()));

        // Country.mmdb is needed by GEOIP rules; copy next to the runtime config.
        let mmdb_target = paths.runtime_dir.join("Country.mmdb");
        if !mmdb_target.is_file() {
            if let Some(src) = paths.geoip_candidates().into_iter().find(|p| p.is_file()) {
                let _ = std::fs::copy(&src, &mmdb_target);
            } else {
                push_log(logs, "warn", "未找到 Country.mmdb，GeoIP 规则可能不可用");
            }
        }
        let _ = std::fs::create_dir_all(paths.runtime_dir.join("rulesets"));

        let secret = format!(
            "flux-{:016x}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos() as u64)
                .unwrap_or(0)
        );
        let options = EngineOptions {
            mixed_port: settings.mixed_port,
            controller_port: settings.controller_port,
            secret: secret.clone(),
            mode: settings.mode.clone(),
            log_level: settings.log_level.clone(),
            allow_lan: settings.allow_lan,
            tun_enable: false,
            ipv6: settings.ipv6,
            dns_servers: settings.dns_servers.clone(),
            custom_rules: settings.custom_rules.clone(),
            rule_rows: settings.custom_rule_rows.clone(),
            max_nodes: settings.max_engine_nodes,
            dns_hosts: settings.dns_hosts.clone(),
            dns_direct: settings.dns_direct.clone(),
            dns_remote: settings.dns_remote.clone(),
            dns_bootstrap: settings.dns_bootstrap.clone(),
            block_aaaa: settings.block_aaaa,
            fake_ip: false,
            fake_ip_range: settings.fake_ip_range.clone(),
            fake_ip_filter: settings.fake_ip_filter.clone(),
            route_profile: settings.route_profile().to_string(),
            rule_sets: settings.rule_sets.clone(),
            rule_resolve: settings.rule_resolve.clone(),
            block_ads: settings.block_ads,
            xray: None,
        };
        let (config, mapping) = build_engine_config(nodes, &options);
        let yaml = serde_yaml::to_string(&config).map_err(|e| format!("序列化配置失败: {e}"))?;
        std::fs::write(paths.runtime_dir.join("config.yaml"), yaml)
            .map_err(|e| format!("写入配置失败: {e}"))?;
        push_log(
            logs,
            "app",
            format!(
                "引擎配置已生成（{} 个节点，混合端口 {}，控制端口 {}）",
                mapping.len(),
                settings.mixed_port,
                settings.controller_port
            ),
        );

        let mut command = Command::new(&engine_path);
        command
            .arg("-d")
            .arg(&paths.runtime_dir)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x0800_0000);
        }
        let mut child = command
            .spawn()
            .map_err(|e| format!("启动内核失败: {e}"))?;
        let stdout = child.stdout.take();
        let stderr = child.stderr.take();
        let log_out = logs.clone();
        if let Some(out) = stdout {
            std::thread::spawn(move || {
                for line in BufReader::new(out).lines().map_while(Result::ok) {
                    push_log(&log_out, "mihomo", line);
                }
            });
        }
        let log_err = logs.clone();
        if let Some(err) = stderr {
            std::thread::spawn(move || {
                for line in BufReader::new(err).lines().map_while(Result::ok) {
                    push_log(&log_err, "mihomo", line);
                }
            });
        }

        self.by_name = mapping.iter().map(|(id, name)| (name.clone(), *id)).collect();
        self.mapping = mapping;
        self.child = Some(child);
        self.phase = Phase::Starting;
        self.starting_since = Some(Instant::now());
        self.mixed_port = settings.mixed_port;
        self.controller_port = settings.controller_port;
        self.secret = secret;
        self.version = None;
        self.started_at = None;
        // remember the preferred node so tick() can apply it once ready
        self.preferred = selected;
        Ok(())
    }

    /// Poll the child process and the controller. Returns `true` when the
    /// engine just became ready (caller should now select the saved node).
    pub fn tick(&mut self, logs: &LogQueue) -> bool {
        if let Some(child) = self.child.as_mut() {
            match child.try_wait() {
                Ok(Some(status)) => {
                    let code = status.code();
                    self.child = None;
                    let was_starting = self.phase == Phase::Starting;
                    self.phase = Phase::Failed(if was_starting {
                        format!("内核启动即退出（退出码 {:?}），详情看「日志」", code)
                    } else {
                        format!("内核已退出（退出码 {:?}）", code)
                    });
                    self.started_at = None;
                    push_log(logs, "app", format!("内核进程结束，退出码 {:?}", code));
                }
                Err(_) => {}
                Ok(None) => {}
            }
        }
        if self.phase == Phase::Starting {
            if let Some(ver) = net::version(self.controller_port, &self.secret) {
                self.version = Some(ver);
                self.phase = Phase::Running;
                self.started_at = Some(Instant::now());
                push_log(logs, "app", "内核已就绪（控制接口可访问）");
                return true;
            }
            if let Some(since) = self.starting_since {
                if since.elapsed() > Duration::from_secs(15) {
                    self.phase = Phase::Failed("内核启动超时：控制接口 15 秒内没有响应".to_string());
                    push_log(logs, "error", "内核启动超时");
                }
            }
        }
        false
    }

    pub fn stop(&mut self, logs: &LogQueue) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
            push_log(logs, "app", "内核已停止");
        }
        self.phase = Phase::Stopped;
        self.starting_since = None;
        self.started_at = None;
        self.mapping.clear();
        self.by_name.clear();
    }

    /// One-shot "set phase back to stopped" without killing (for UI reset).
    pub fn clear_error(&mut self) {
        if matches!(self.phase, Phase::Failed(_)) {
            self.phase = Phase::Stopped;
        }
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}
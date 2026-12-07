//! Diagnostic helper: parse a subscription file and generate an engine config.
//!
//! Usage: cargo run -p flux-core --example parse_sub -- <path-to-subscription>

use flux_core::{build_engine_config, parse_subscription, EngineOptions};
use std::time::Instant;

fn main() {
    let path = std::env::args().nth(1).expect("usage: parse_sub <file>");
    let body = std::fs::read_to_string(&path).expect("read subscription");
    let started = Instant::now();
    let outcome = parse_subscription(&body, "diagnostic");
    let parse_ms = started.elapsed().as_millis();

    let mut protocols: std::collections::BTreeMap<&str, usize> = Default::default();
    for node in &outcome.nodes {
        *protocols.entry(node.protocol.as_str()).or_default() += 1;
    }

    let (config, mapping) = build_engine_config(&outcome.nodes, &EngineOptions::default());
    let encoded = serde_json::to_string(&config).expect("serialize config");
    let out_path = std::path::Path::new(&path).with_extension("engine.json");
    std::fs::write(&out_path, &encoded).expect("write config");

    println!("file: {path}");
    println!("chars: {}", body.len());
    println!("lines: {}  parsed: {}  unique: {}  duplicates: {}", outcome.total, outcome.nodes.len(), mapping.len(), outcome.duplicates);
    println!("parse time: {parse_ms} ms");
    println!("protocols: {protocols:?}");
    println!("parse errors: {:?}", outcome.errors);
    println!(
        "engine config: {} proxies, {:.2} MB -> {}",
        mapping.len(),
        encoded.len() as f64 / 1048576.0,
        out_path.display()
    );
}

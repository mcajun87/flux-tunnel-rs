//! FluxTunnel core: subscription decoding, node URI parsing, node model and
//! Clash-compatible configuration generation.
//!
//! The parser understands the URI formats emitted by the public aggregators
//! that v2rayN / Clash Verge Rev users commonly subscribe to:
//!
//! * `ss://` (SIP002 + legacy), `ssr://`, `vmess://`, `vless://`,
//!   `trojan://`, `hysteria2://` / `hy2://`, `tuic://`, `wireguard://`,
//!   `socks5://` and `http://` (HTTP proxy).
//! * Plain-text and Base64 subscription bodies, with or without line
//!   wrapping.
//!
//! Every parsed node carries a ready-to-use Clash proxy object (the subset
//! understood by the Rust engine used by this project), so the application can
//! regenerate the engine configuration without re-parsing the original
//! subscription.

pub mod clash;
pub mod merge;
pub mod model;
pub mod parser;
pub mod util;
pub mod xray_protocol;

pub use clash::{build_engine_config, EngineOptions};
pub use merge::{merge_subscription_nodes, MergeReport};
pub use model::{CoreKind, Node, Protocol, Settings, Subscription};
pub use parser::{parse_subscription, ParseOutcome};
pub use xray_protocol::{build_single_config, build_test_config, outbound_from_node};

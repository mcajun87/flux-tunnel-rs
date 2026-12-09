//! JNI bridge: exposes `flux-core` to the Android Compose front-end.
//!
//! The Kotlin side only ever passes raw subscription text in and gets JSON
//! back, so the parsing/merging/engine-config logic stays in Rust and the
//! Compose UI keeps no duplicate parser.

use jni::objects::{JClass, JString};
use jni::sys::jstring;
use jni::JNIEnv;
use serde_json::json;

fn reply(env: &mut JNIEnv, body: serde_json::Value) -> jstring {
    let text = body.to_string();
    match env.new_string(text) {
        Ok(s) => s.into_raw(),
        Err(_) => std::ptr::null_mut(),
    }
}

/// Version string of the Rust core actually loaded in the process.
#[no_mangle]
pub extern "system" fn Java_com_mcajun87_fluxtunnel_compose_NativeBridge_version<'l>(
    mut env: JNIEnv<'l>,
    _class: JClass<'l>,
) -> jstring {
    reply(
        &mut env,
        json!({
            "version": env!("CARGO_PKG_VERSION"),
            "core": "flux-core",
        }),
    )
}

/// Parse a subscription body (plain text or base64) and return its nodes.
///
/// Response shape:
/// `{"ok":true,"total":N,"duplicates":N,"nodes":[{"name":..,"protocol":..,"server":..,"port":..,"engine":true}]}`
#[no_mangle]
pub extern "system" fn Java_com_mcajun87_fluxtunnel_compose_NativeBridge_parseNodes<'l>(
    mut env: JNIEnv<'l>,
    _class: JClass<'l>,
    body: JString<'l>,
) -> jstring {
    let text: String = match env.get_string(&body) {
        Ok(s) => s.into(),
        Err(e) => {
            return reply(&mut env, json!({ "ok": false, "error": format!("bad string: {e}") }));
        }
    };
    let outcome = flux_core::parse_subscription(&text, "builtin");
    let nodes: Vec<serde_json::Value> = outcome
        .nodes
        .iter()
        .map(|n| {
            json!({
                "name": n.name,
                "protocol": n.protocol.as_str(),
                "server": n.server,
                "port": n.port,
                "engine": n.protocol.engine_supported(),
            })
        })
        .collect();
    reply(
        &mut env,
        json!({
            "ok": true,
            "total": outcome.total,
            "duplicates": outcome.duplicates,
            "nodes": nodes,
        }),
    )
}

/// How many nodes the Rust parser believes are dialable by the bundled engine.
#[no_mangle]
pub extern "system" fn Java_com_mcajun87_fluxtunnel_compose_NativeBridge_engineCount<'l>(
    mut env: JNIEnv<'l>,
    _class: JClass<'l>,
    body: JString<'l>,
) -> jstring {
    let text: String = match env.get_string(&body) {
        Ok(s) => s.into(),
        Err(_) => return reply(&mut env, json!({ "ok": false, "count": 0 })),
    };
    let outcome = flux_core::parse_subscription(&text, "builtin");
    let count = outcome
        .nodes
        .iter()
        .filter(|n| n.protocol.engine_supported())
        .count();
    reply(&mut env, json!({ "ok": true, "count": count }))
}

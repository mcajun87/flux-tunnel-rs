//! Merging a freshly parsed subscription into the stored node list.
//!
//! Node ids are content fingerprints, so a node that survives a refresh keeps
//! the same id. The old copy of a subscription therefore has to be removed
//! *before* the duplicate check is built, otherwise every unchanged node is
//! skipped and a refresh would empty the subscription.

use std::collections::{HashMap, HashSet};

use crate::model::Node;

#[derive(Debug, Default, PartialEq, Eq)]
pub struct MergeReport {
    /// Nodes taken from the new parse.
    pub added: usize,
    /// Nodes whose content already existed under another subscription. The
    /// stored copy is moved to this subscription instead of being skipped, so
    /// every subscription reports its real node count.
    pub duplicates: usize,
    /// Nodes that were already in this subscription and came back unchanged.
    pub kept: usize,
    /// Nodes of this subscription that are gone from the new parse.
    pub removed: usize,
}

pub fn merge_subscription_nodes(
    nodes: &mut Vec<Node>,
    subscription_id: &str,
    parsed: Vec<Node>,
    favorite_ids: &HashSet<u64>,
) -> MergeReport {
    let mut report = MergeReport::default();

    let preserved: HashMap<u64, (Option<u32>, Option<u64>, bool)> = nodes
        .iter()
        .filter(|node| node.subscription_id == subscription_id)
        .map(|node| (node.id, (node.latency_ms, node.speed_bps, node.favorite)))
        .collect();

    let before = nodes.len();
    nodes.retain(|node| node.subscription_id != subscription_id);
    report.removed = before - nodes.len();

    let existing_index: HashMap<u64, usize> = nodes
        .iter()
        .enumerate()
        .map(|(index, node)| (node.id, index))
        .collect();
    for mut node in parsed {
        if let Some(&index) = existing_index.get(&node.id) {
            // Same content already stored under another subscription: move the
            // single copy here instead of skipping it, otherwise the refreshed
            // subscription would report 0 nodes and the old one would keep
            // showing nodes that only exist in the new parse.
            nodes[index].subscription_id = subscription_id.to_string();
            report.duplicates += 1;
            continue;
        }
        if let Some((latency, speed, favorite)) = preserved.get(&node.id) {
            node.latency_ms = *latency;
            node.speed_bps = *speed;
            node.favorite = *favorite;
            report.kept += 1;
        }
        node.favorite = favorite_ids.contains(&node.id) || node.favorite;
        nodes.push(node);
        report.added += 1;
    }

    report
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Node, Protocol};
    use serde_json::json;

    fn node(id: u64, sub: &str, name: &str) -> Node {
        Node {
            id,
            name: name.to_string(),
            protocol: Protocol::Vless,
            server: "1.1.1.1".to_string(),
            port: 443,
            subscription_id: sub.to_string(),
            country: None,
            latency_ms: None,
            speed_bps: None,
            favorite: false,
            clash: Some(json!({})),
            raw: "vless://x".to_string(),
            tag: String::new(),
        }
    }

    #[test]
    fn refresh_keeps_unchanged_nodes() {
        let mut nodes = vec![
            node(1, "sub-a", "one"),
            node(2, "sub-a", "two"),
            node(3, "sub-b", "other"),
        ];
        nodes[0].latency_ms = Some(120);
        let report = merge_subscription_nodes(
            &mut nodes,
            "sub-a",
            vec![node(1, "sub-a", "one"), node(2, "sub-a", "two")],
            &HashSet::new(),
        );
        assert_eq!(nodes.len(), 3, "refresh must not drop existing nodes");
        assert_eq!(report.kept, 2);
        assert_eq!(report.added, 2);
        assert_eq!(report.duplicates, 0);
        let one = nodes.iter().find(|n| n.id == 1).unwrap();
        assert_eq!(one.latency_ms, Some(120), "latency survives a refresh");
    }

    #[test]
    fn refresh_drops_removed_nodes_and_keeps_other_subscriptions() {
        let mut nodes = vec![node(1, "sub-a", "one"), node(9, "sub-b", "other")];
        let report =
            merge_subscription_nodes(&mut nodes, "sub-a", vec![node(2, "sub-a", "two")], &HashSet::new());
        assert_eq!(nodes.len(), 2);
        assert!(nodes.iter().any(|n| n.id == 2));
        assert_eq!(report.removed, 1);
        assert_eq!(report.added, 1);
    }

    #[test]
    fn duplicate_across_subscriptions_moves_ownership() {
        let mut nodes = vec![node(5, "sub-b", "shared")];
        let report =
            merge_subscription_nodes(&mut nodes, "sub-a", vec![node(5, "sub-a", "shared")], &HashSet::new());
        assert_eq!(nodes.len(), 1, "a content duplicate must not duplicate storage");
        assert_eq!(nodes[0].subscription_id, "sub-a", "ownership follows the refresh");
        assert_eq!(report.duplicates, 1);
        assert_eq!(report.added, 0);
    }
}

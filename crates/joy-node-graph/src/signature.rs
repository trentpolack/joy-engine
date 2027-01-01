// Copyright (c) 2026 Trent Polack. All Rights Reserved.
// Licensed under the MIT License.

use crate::graph::Graph;
use crate::json;
use crate::params::resolve_params;
use crate::registry::NodeRegistry;
use indexmap::IndexMap;
use serde_json::Value;

/// A cache key per node that changes whenever the node's type, parameters, wiring, anything upstream of it, or the
/// host's `context` changes. A host keeps a node's last output while its signature is unchanged, so moving a slider
/// only recomputes that node and what's downstream.
///
/// `context` is the host state every node depends on (resolution, seed…), as a string. Nodes of unknown types sign by
/// their stored parameters. Returns a signature per node id in evaluation order, leaving out nodes caught in a cycle.
/// The same strings the retired TypeScript version computed.
pub fn compute_signatures<T>(graph: &Graph, registry: &NodeRegistry<T>, context: &str) -> IndexMap<String, String> {
    let mut signatures: IndexMap<String, String> = IndexMap::new();
    for node in graph.topological_order() {
        let definition = registry.get(&node.node_type);
        let params = match definition {
            Some(definition) => resolve_params(&definition.params, &node.params),
            None => node.params.clone(),
        };
        let inputs: Vec<Value> = definition
            .map(|definition| definition.inputs.as_slice())
            .unwrap_or_default()
            .iter()
            .map(|port| match graph.input_edge(&node.id, &port.id) {
                None => Value::from("-"),
                Some(edge) => {
                    let upstream = signatures.get(&edge.from.node).map_or("?", String::as_str);
                    Value::String(format!("{upstream}.{}", edge.from.port))
                }
            })
            .collect();
        let key = Value::Array(vec![
            Value::from(context),
            Value::from(node.node_type.as_str()),
            serde_json::to_value(&params).expect("parameter values are always valid JSON"),
            Value::Array(inputs),
        ]);
        signatures.insert(node.id.clone(), hash_string(&json::stringify(&key)));
    }
    signatures
}

/// A 53-bit string hash (cyrb53 over UTF-16 code units, as JavaScript strings hold them) as 14 hex digits. Not
/// cryptographic; collisions are rare enough for cache keys and content-addressed asset ids within one document. Gives
/// the retired TypeScript version's `hashString(text)` exactly, so asset ids in old documents stay valid.
pub fn hash_string(text: &str) -> String {
    let mut h1: u32 = 0xdead_beef;
    let mut h2: u32 = 0x41c6_ce57;
    for code in text.encode_utf16() {
        let code = u32::from(code);
        h1 = (h1 ^ code).wrapping_mul(2_654_435_761);
        h2 = (h2 ^ code).wrapping_mul(1_597_334_677);
    }
    h1 = (h1 ^ (h1 >> 16)).wrapping_mul(2_246_822_507);
    h1 ^= (h2 ^ (h2 >> 13)).wrapping_mul(3_266_489_909);
    h2 = (h2 ^ (h2 >> 16)).wrapping_mul(2_246_822_507);
    h2 ^= (h1 ^ (h1 >> 13)).wrapping_mul(3_266_489_909);
    let value = (u64::from(h2 & 0x1f_ffff) << 32) | u64::from(h1);
    format!("{value:014x}")
}

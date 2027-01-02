# Node Graphs
Node-graph tools share three pieces, all behind the facade's `authoring` feature: the graph model (`joy_engine::node_graph`, the `joy-node-graph` crate), GPU compute for what nodes evaluate (`joy_engine::compute`, `joy-compute`, native only), and the graph editor (`joy_engine::development::graph_editor`, in `joy-authoring`). They know how graphs work and nothing about what a tool's nodes do. [MATERIAL LAB](../tools/material-lab/README.md) is built on all three.

## Graph Model
| Piece | Purpose |
| --- | --- |
| `NodeRegistry<T>`, `NodeDefinition<T>`, `PortSpec`, `PortTypeInfo` | Port types, the conversions allowed between them, and node types: title, category, ports, parameters, and search keywords. A tool keeps its own data per node type (a kernel, an evaluate function) in `NodeDefinition::host`. |
| `param`, `ParamSpec`, `ParamValue`, `ParamReader` | Typed parameters (float, int, bool, option, seed, color, vector, color ramp, curve, asset, and string) with ranges, units, and visibility conditions. Stored values are coerced and clamped when read, so old and hand-edited files keep loading. |
| `Graph` | Nodes and wires as a plain value. Its methods are the only way to change it, and they keep ids unique, one wire per input, and no cycles. |
| `compute_signatures` | A cache key per node from its type, parameters, wiring, everything upstream, and the tool's context, so an edit reruns only that node and what follows it. |
| `GraphEvaluator`, `NodeRunner` | Runs each node once its inputs are ready, reuses unchanged results, stops between nodes when cancelled, and keeps one node's error from the rest. The tool implements `NodeRunner`. |
| `History<S>` | Snapshot undo and redo with coalescing, so one slider drag is one step. |
| `io` | PNG encoding at 8 and 16 bits, stored ZIP archives, CRC-32, base64, and whole-or-nothing file writes. |

```rust
use joy_engine::node_graph::{Graph, NodeDefinition, NodeRegistry, PortSpec, PortTypeInfo, param};

let mut registry: NodeRegistry<Kernel> = NodeRegistry::new();
registry.register_port_type(PortTypeInfo::new("height", "Height", 0xED6C39));
registry.register(
    NodeDefinition::new("terrain.noise", "Noise", "Generate", Kernel("noise.wgsl"))
        .outputs([PortSpec::new("out", "Out", "height")])
        .params([param::float("scale", 0.002, 4.0, 0.35).logarithmic(), param::seed()]),
)?;

let mut graph = Graph::new();
let noise = graph.add_node(registry.get("terrain.noise").unwrap(), (0.0, 0.0));
graph.set_node_param(&registry, &noise, "scale", 9.0); // Clamped to 4.
```

## Documents
`parse_graph_file` and `serialize_graph_file` read and write a document: UTF-8 JSON with sorted keys, two-space indents, and a trailing newline.

| Key | Contents |
| --- | --- |
| `format`, `version` | The tool's format name and version. A newer version is refused; an older one goes through the tool's `GraphFormat::migrate`. |
| `metadata` | Free-form strings, such as `name` and `description`. |
| `settings` | The tool's own settings, read through `GraphSettings`. |
| `graph` | `nodes` (`id`, `type`, `position`, `params`, and an optional `label`), `edges` (`from` and `to`, each a `node` and a `port`), and `next`, the id counter. |
| `assets` | Embedded files by id: `name`, `mime`, and base64 `data`. An id is the hash of its data, so an image is stored once. |

Reading repairs instead of failing. Nodes of unknown types are kept as stored, values out of range are clamped, and wires that lead nowhere, mismatch types, double up on an input, or close a loop are dropped. Each repair returns as a `GraphIssue` for the tool to report.

The format began in JavaScript, and its bytes are fixed: numbers print as `String(number)` prints them (`node_graph::js`, `node_graph::json`), and hashes run over UTF-16. Saving an unedited document keeps it byte for byte. The recorded fixtures in `crates/joy-node-graph/tests/fixtures/` hold that line; change one only for a deliberate format change.

## GPU Compute
`joy_engine::compute` is the layer between a graph of nodes and pixels from the GPU. It blocks on results, so it is native only.

| Piece | Purpose |
| --- | --- |
| `ComputeDevice` | A device of the tool's own, headless or on a renderer's adapter. It compiles each kernel once and remembers failures. |
| `KernelSpec`, `UniformWriter` | A WGSL entry point with the shape of its bindings, and its parameters as the bytes WGSL reads. |
| `Recorder` | Dispatches and copies in one command encoder, with the uniforms and tables they need. |
| `Pool`, `Pooled` | Buffers and textures that return for reuse when their last handle drops. |
| `readback` | Results on the CPU. |
| `HASH_LIBRARY` | The WGSL integer hash behind node noise. Its bits are fixed, because a change would rebuild every saved document differently. |

Give a tool its own `ComputeDevice` rather than the window's: wgpu will not reconfigure a surface while another thread submits to its device.

## Graph Editor
`development::graph_editor` draws and edits a graph with the kit's look, on the tool's [editor page](rust-authoring.md#editor-pages). `EditorSession<S, T>` owns the open document, selection, pinned preview node, clipboard, unsaved flag, and history; every edit is one labeled undo step. The panels borrow it each frame:

- `GraphCanvas`: pan and zoom, nodes with thumbnails and statuses, wiring with valid targets lit, marquee selection, the shortcuts, and quick-add (right-click, double-click, or Tab; a wire dropped on empty canvas opens it filtered to nodes that accept the wire). Set `wheel_zooms` for every wheel to zoom instead of pan. Images dropped on a native window become nodes of the host's `image_node`. Each node is an element named `graph:<node id>` in a layer that is scaled as a whole, so its text and thumbnail zoom with it.
- `LibraryPanel`: every node type by category, searchable; click to add, or drag onto the canvas.
- `NodeInspector`: the selected node's label, pin, parameters, and status. It returns `false` when no single node is selected, so the tool can draw its document's settings.
- `NodeGallery`: the thumbnails and statuses a tool shows on its nodes, from evaluation reports. Thumbnails are `PagePicture`s: pixels that pages hold only while they show them.
- `PageParams` and `param_row`: one control per parameter kind, and the titled row they sit in, for tools' own settings too.

A tool implements `EditorHost<S>` for what differs: category colors, thumbnails, unit hints, ramp presets, file requests, and extra inspector content. Every method has a default. Read `EditorSession::take_events()` after building the page to start evaluation and report repairs. `crates/joy-authoring/src/graph_editor/mod.test.rs` holds a small complete editor.

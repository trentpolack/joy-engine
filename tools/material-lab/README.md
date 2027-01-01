# MATERIAL LAB
MATERIAL LAB is a node-graph editor for seamless PBR materials, available as a native application, as a Joy Editor tab, and as the `materiallab` command line. Every node runs on the GPU as a compute shader, and the preview is drawn by the engine's renderer under FORM EDITOR's studio lighting, so a material looks here as it does in a game. It exports engine materials, FORM instances, PNG maps, and MaterialX.

```bash
npm run dev --workspace @joy-games/material-lab
npm run test --workspace @joy-games/material-lab
cargo run -p material-lab -- tools/material-lab/presets/lava-rock.materiallab
cargo run -p material-lab --bin materiallab -- tools/material-lab/presets/old-brick.materiallab --out build/old-brick
```

There is no browser build: materials are evaluated with blocking GPU readback on threads of their own, which browsers do not allow. WebAssembly builds of the crate are empty, and Joy Editor's browser build leaves the tool out.

## Ways Into a Material
- **Surfaces and layers.** Surface nodes make a whole material from a few sliders (bricks, tiles, planks, metal, stone, plaster, fabric, ground). Layer nodes weather any material (coat, edge wear, dirt, rust, moss, wetness, scratches), finding edges and cavities from its height, so nobody paints a mask.
- **Detailed graphs.** Noise, cells, patterns, levels, curves, blends, blurs, warps, gradient maps, and height tools work on single gray or color fields. Compose Material and Split Material move between fields and whole materials.
- **FORM scripts.** Pixel Script and Material Script take FORM's syntax (`param … meta(…)`, `let`, `if`, `repeat N as i`, and `wrangle pixels in … as p { }`) compiled to WGSL, with a control for every `param`. `noise` returns FORM's own values. Tileable `perlin`, `fbm`, `ridged`, `billow`, and `cells` are additions; **Reference** in the inspector lists everything.

Wires carry gray fields, color fields (converted automatically), or materials, which hold every channel at once. Everything tiles: noises are periodic, every sample wraps, and sizes are fractions of the tile.

```form
# Puddles: water fills the low ground below a level.
param level = 0.45 meta(min=0, max=1, step=0.01)

wrangle pixels in material as p {
  let shore = level + fbm(p.uv, 8, 3)*0.04
  let wet = 1 - smoothstep(shore - 0.06, shore, p.height)
  p.roughness = mix(p.roughness, 0.04, wet)
  p.height = mix(p.height, max(p.height, shore), wet)
}
```

| Category | Nodes |
| --- | --- |
| Surface | Basic, Bricks, Tiles, Planks, Metal, Stone, Plaster, Fabric, Ground |
| Layer | Blend Materials, Coat, Edge Wear, Dirt, Rust, Moss, Wetness, Scratches, Adjust Material, Transform Material |
| Material | Compose Material, Split Material |
| Script | Pixel Script, Material Script |
| Generate | Uniform Gray, Uniform Color, Noise, Cells, Gradient, Shape, Image |
| Pattern | Bricks, Tiles, Checker, Weave, Scratches, Splatter |
| Adjust | Levels, Curve, Histogram Scan, Invert, Blend, Blur, Slope Blur, Warp, Directional Warp, Transform |
| Color | Gradient Map, HSL, Grayscale, Split RGBA, Merge RGBA |
| Height | Normal, Occlusion, Curvature, Edge Detect |
| Output | Material Output |

## Editing and Files
The preview follows the selected node, or the one pinned with `P`, and otherwise shows the Material Output. Drag orbits, Shift-drag turns the lighting, the wheel zooms, and a double click or `0` resets. The channel strip shows each map flat. With no single node selected, the inspector edits the material: name, resolutions, tile size, and seed. **Shortcuts** lists the keys and gestures. A script that does not compile is never applied, so the graph keeps its last good result.

Documents are `.materiallab` files: JSON that diffs cleanly, described in [Node Graphs](../../docs/node-graphs.md#documents). Standalone, Save writes to the document's file, unsaved work is recovered after a crash or a forced quit, and replacing or closing unsaved work asks first. In Joy Editor the workspace owns the file, its saves, and its recovery.

Opening a Joy Material Gen `.joymat` converts it: each node becomes its closest MATERIAL LAB node, and a report lists every place the result can differ. Save writes a new `.materiallab` and never touches the `.joymat`. Joy Editor tabs refuse `.joymat` content, because the host would save the converted graph over the original.

## Exports
| File | Contents |
| --- | --- |
| `<name>.forminst` | A FORM instance: the material on a sphere and a ground tile at its real size. Scripts use the material with `material(geometry, "Name")`. |
| `<name>.material.json` | The engine's material record with its maps embedded, as a `.forminst` palette holds it. |
| `maps/<name>_*.png` | Base color, normal (OpenGL or DirectX), roughness, metallic, AO, packed ORM, 16-bit height, and emissive. |
| `<name>.mtlx` | A MaterialX 1.39 `gltf_pbr` surface over the PNG maps, for DCC tools. |
| `<name>.materiallab` | The editable graph. |

**Export ZIP** packs the chosen files. **Add to FORM instance…** puts the material into a `.forminst` that already exists, replacing one of the same name and keeping everything else. Channels that are the same everywhere become plain values instead of maps, and the dialog shows each embedded map against the engine's limits (4 MB each and 32 MB per document). Everything is checked with `joy_engine::form::read_materials` first; nothing is added to an instance the engine would then refuse.

`materiallab` does the same without a window, on a headless device: `--out`, `--resolution`, `--formats engine,forminst,maps,materialx,document`, `--encoding`, `--normals`, and `--add-to <file.forminst>` (repeatable). It exits with 2 for a usage mistake and 1 when the engine would reject the material. Run it without arguments for the full usage.

From `tools/material-lab`, `materiallab presets` rewrites `presets/` from `src/presets/generate.rs`, and `materiallab presets --check` lists files that differ. A bundled example edited in the tool needs its code updated to match.

## Structure
Model modules carry no UI: `document`, `import`, and `presets`; the node types in `nodes`; the script compiler in `script`; evaluation in `gpu` and `bake`; and `export`. `preview` is the scene the engine draws. `workbench` holds the panels and the evaluation thread, and `tool.rs` wraps them as an `App` and an `AuthoringTool`. The header, panels, and dialogs are page controls styled by `assets/material-lab.css`, built on a page of the tool's own or into its tab of Joy Editor's. The page leaves slots for the graph, the script editor, and the preview's picture and input, which egui and the renderer fill. The graph model, the GPU compute layer, and the graph editor are the engine's own ([Node Graphs](../../docs/node-graphs.md)).

Evaluation uses a device of its own on the renderer's adapter: wgpu will not reconfigure a window's surface while another thread submits to its device, and a long build should not hold up frames. Previewed maps reach the renderer through the CPU.

To add a node, write its kernel in `shaders/nodes/` and its definition in the category's file in `src/nodes/`, with an `evaluate` that packs parameters in the order the WGSL declares them. The GPU tests then compile it and evaluate it twice. Add it to `tests/fixtures/registry.json` as well.

## Validation
Tests cover documents, the script compiler, imports, exporters, the command line, and every node and example on the GPU against recorded statistics. Headless UI tests drive the workbench on the engine's shell, and `JOY_CAPTURE_DIR=<folder>` keeps their screenshots. GPU tests skip with a note when there is no adapter. The fixtures in `tests/fixtures/` are frozen: they keep saved documents and results the same, and nothing regenerates them, so update affected entries by hand when something changes on purpose.

## Known Limits
- Embedded WebP is lossless, so detailed maps at 2048 and above can exceed the engine's 4 MB per map.
- The layered shading model has no height input. **Displace** moves the preview's vertices instead, is off by default, and is not what a game shows.
- The engine reads occlusion, roughness, and metallic from separate maps, so an engine material embeds three maps where glTF's packing would use one.
- FORM EDITOR does not import textured MaterialX; the `.mtlx` file is for other tools.
- Recovery and Joy Editor assets have size limits (1 MiB and 6 MB) that a document with large embedded images can pass. The status bar says when work is not being recovered.

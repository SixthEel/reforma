# ReForma

**A fork of [Forma](https://github.com/wrong-nebula/sculta) (the engine since renamed *sculta*) that gives the modeller a skeleton: armatures, painted skin weights, and baked pose clips, exported as real glTF 2.0 skins and animations.**

<p align="center">
  <img src="assets/reforma_rig.png" alt="A humanoid artist's mannequin modelled in Forma-Pipe, rigged with 17 bones and skinned with per-vertex weights" width="100%" />
</p>

Forma models solids. It has no concept of a body that bends. ReForma keeps the whole Forma engine — the `Forma-Pipe` language, the watertight kernel, the renderer, the CLI/MCP surfaces — and adds one missing layer on top of the export path: **rigging**. Declare bones in the same file as the geometry, skin each part to a joint (rigidly, or with a painted weight ramp across a seam), and keyframe poses. The `.glb` that comes out carries `skins`, `JOINTS_0`/`WEIGHTS_0` and `animations`, so three.js, Babylon, Unity, Godot, and Blender all just load and animate it.

> **This is a fork.** Upstream is [**wrong-nebula/sculta**](https://github.com/wrong-nebula/sculta) (the project this forked from as `wrong-nebula/forma`) — all of the modelling engine, language, benchmarks, and documentation below come from there. ReForma adds the rigging layer, its docs and its example, and renames nothing an existing Forma user relies on: the binary is still `forma`, the language is still `Forma-Pipe`, `.forma` files still load. Licensed **GPL-3.0-or-later**, unchanged.

---

## What this fork adds

### An armature in the source file

```forma
units("mm")

# 1. geometry, exactly as before
head    = sphere(110) | scale(0.94, 1.02, 1.18) | move(0, 0, 1615)
neck    = cyl(52, 80, segs=32, z0=1430)
chest   = loft([...], segs=24)

# 2. skeleton: one joint per articulation, pivots in model space
bone("pelvis", head=(0, 0, 950))
bone("spine",  parent="pelvis", head=(0, 0, 1045))
bone("chest",  parent="spine",  head=(0, 0, 1210))
bone("neck",   parent="chest",  head=(0, 0, 1430))
bone("head",   parent="neck",   head=(0, 0, 1510))

# 3. skin: rigid where the part is rigid...
bind("head",  "head")
bind("chest", "chest", blend_to="spine", from=1200, to=1300, axis=z)   # ...painted where it bends
bind("neck",  "neck",  blend_to="chest",  from=1430, to=1480, axis=z)

# 4. motion: Euler-XYZ degrees per bone, seconds per key, one clip name
key("head", t=1.0, rot=(0, 12, 0), clip="Wave")
key("head", t=2.0, rot=(0, 0, 0),  clip="Wave")
```

```bash
forma eval --scene --strict --out mannequin.glb mannequin.forma
```

| Op | What it does |
|---|---|
| `bone(name, parent=, head=(x,y,z))` | Declares one joint. `head` is its pivot in model coordinates; parents must be declared first; exactly one root bone. |
| `bind(part, bone)` | Skins a named part rigidly to one joint at weight 1.0. |
| `bind(part, bone, blend_to=, from=, to=, axis=)` | **Weight painting.** Weight is 1.0 at/below `from` and 0.0 at/above `to`, linear across the seam — no more tearing at elbows, necks and waists. |
| `key(bone, t=, rot=(rx,ry,rz), clip="Name")` | One pose key in bone-local Euler degrees. Keys sharing a `clip` become one animation. |

Every exported file is plain glTF 2.0 — nothing proprietary, nothing to unwrap:

- `skins` with `inverseBindMatrices` (4 influences per vertex, `JOINTS_0` as bytes, `WEIGHTS_0` normalised to 1.0).
- `animations` with LINEAR-sampled `rotation` channels per keyed bone, so clips play at authored timing.
- Node-name collisions are resolved automatically: a joint that shares a part's name is emitted as `chest_joint`, while `key()` and `bind()` keep using `"chest"`.

### Worked example: a fully rigged humanoid

[`examples/rigged-mannequin/mannequin.forma`](examples/rigged-mannequin/mannequin.forma) is a 1800 mm artist's mannequin — lofted torso, ball joints, tapered limbs — built in one file with **17 joints**, **25 skinned parts**, two painted seams, and **two clips** (`Wave`, `Walk`):

```bash
cargo build --release
./target/release/forma eval --scene --strict \
  --out examples/rigged-mannequin/mannequin.glb \
  --render examples/rigged-mannequin/mannequin.png \
  examples/rigged-mannequin/mannequin.forma
```

Verified against the exported binary in a real glTF loader (three.js ≥ 0.160), not just by eyeballing the file:

| Check | Result |
|---|---|
| Skinned primitives / vertices | 1 mesh, 1 598 vertices, `JOINTS_0` + `WEIGHTS_0` (auto-painted) |
| Weight normalisation | every vertex sums to `1.000` (max error `< 1e-5`) |
| Joint indices | all within `skin.joints` (`0..16`), never raw node indices |
| Clips | `Wave` 2.00 s / 4 channels, `Walk` 1.00 s / 10 channels |
| Deformation | posing `upper_arm.R` by 70° moves the skinned hand verts ~0.81 m and returns exactly to rest |
| Clip playback | sampling the clip drives bones to authored angles (e.g. `−70°` at t=1.4 s) |

Agent surfaces learned the same ops: `forma spec --topic rig`, and MCP `inspect(topic: "rig")`.

Read the walkthrough: [How to rig and animate a model](docs/how-to/rig-and-animate.md).

---

## Inherited from Forma

Everything below is upstream [Forma / sculta](https://github.com/wrong-nebula/sculta) — a ~1.7 MB native / ~0.8 MB WASM pure-Rust headless 3D polyhedral modelling engine built for AI agents, with a CLI, WASM and MCP server. See the upstream README for the full benchmark suite (headless Blender comparisons, token-efficiency studies, 100-scene stress matrix).

<p align="center">
  <img src="assets/readme_hero.png" alt="Forma — Pure-Rust Rewrite of Headless Blender for AI Agents" width="100%" />
</p>

Forma replaces headless Blender's 3D mesh modeling, boolean, and studio-preview workflow for AI agents with a single pure-Rust binary—trading the 953 MB desktop stack and brittle `bpy` scripting for a compact declarative pipe language (`Forma-Pipe`), semantic edge/face selectors, strict-by-default manifold CSG booleans, transactional snapshots, and a built-in zero-GPU studio renderer.

| Metric | Stock Headless Blender 5.3 (`bpy`) | **Forma** | Improvement |
|---|---:|---:|---:|
| **Cold-Start Eval + GLB Export** | 1,306.8 ms | **15.3 ms** 8-model suite (`3.9 ms` batch flange) | **~77×–89× faster** |
| **Completion Tokens (12-model avg)** | 294,661 total | **84,551 total** | **3.49× fewer** (up to **15.5×**) |
| **Pass Rate (12 models / 9 labs)** | 79.1% (`bpy`) | **95.5% – 100%** | **+16.4 pp** |
| **Binary / Install Footprint** | 953 MB | **~1.7–1.8 MB** native (**~0.8–0.99 MB** WASM) | **~530× smaller** |
| **Peak Memory RSS** | 223 MB | **~6–14 MB** (`6.1 MB` macOS / `13.5 MB` Linux) | **~16×–36× less RAM** |
| **MCP Tool Schema Budget** | — | **900 `o200k` tokens** (4 tools, Native = WASM) | Fused 1-turn `eval+out[]` |

## Features

- **Declarative `Forma-Pipe` Language:** Chain primitives and ops cleanly (`box | bevel | shell | cut`) with semantic selectors (`vertical`, `top_rim`, `bottom_rim`, `outer_rim`, `top`, `sides`)—zero fragile integer vertex indices.
- **Fast, Watertight Pure-Rust Kernel:** Double-precision polyhedral mesh kernel (watertight manifold polygons/triangles), BVH-localized booleans with automatic batch chunking & fallback for multi-hole patterns, Link-Condition coplanar mesh simplification, ring-preserving bevels, shell/solidify, crease-aware Catmull-Clark subsurf, `pipe`, `loft` (`segs` 8..128), helical `thread`, `sweep`, `text3d`, and `pattern_linear`/`pattern_radial`.
- **Armature, Skinning & Clips (this fork):** `bone` / `bind` / `key` write glTF `skins`, `JOINTS_0`/`WEIGHTS_0` and `animations`, with a painted linear weight ramp for seams.
- **Spatial Constraints, Feature Queries & Deterministic Craftsmanship Lint:** Relational placement (`| on(base)`, `| align(axis, min|center|max, val)`), BVH-accelerated 3D `clearance(a, b)`, 2D `section(part, z)` loop/area queries, deterministic `features(part)` geometric fact extraction (planes, bores/bosses, symmetry, `min`/`p01`/`med` wall thickness — cached lazily per part and available via `forma inspect <mesh>` or MCP `inspect(part=...)`), Euler genus (`g`) diagnostics, and `forma lint` / `--critique` / MCP `inspect({ lint: true })` (zero-ML-weight craftsmanship checks + pairwise assembly contact graph: `INTERSECTING`, `CONTACT`, `NEAR_GAP`, `DISJOINT`; emits 0 extra tokens on clean builds).
- **Zero-GPU Rendering & Blueprints:** Built-in 4-view (`quad`) or single-view (`front|back|right|left|top|iso`) studio PNG renderer with branchless SSAO-lite + depth silhouettes + L1-streaming pure-Rust Deflate compression (`~20–75 KB` PNG in ~2.8 ms), plus dimensioned 1200×900 vector SVG technical blueprints (`forma draw`).
- **Universal Import, Decimation & Export:** Pure-Rust `.glb` (glTF 2.0 Y-up), `.obj`, and `.stl` importers (`load("item.glb")`), topology-preserving QEM mesh decimation (`| decimate(0.5)`), native `.glb` (PBR + LSCM/triplanar UVs), analytic B-Rep ISO 10303-21 `.step` AP214 (lifts `PLANE`, `CYLINDRICAL_SURFACE`, `CONICAL_SURFACE`, `SPHERICAL_SURFACE`, and `TOROIDAL_SURFACE` with exact `LINE`/`CIRCLE`/`ELLIPSE`/C¹ `B_SPLINE_CURVE` edges, verified against OpenCASCADE 8.0, with automatic watertight planar-facet stitching for deformed/imported meshes), `.3mf`, `.stl`, `.obj`, `.svg`, `.png`, and `.blend` (via optional Blender bridge). Declare your model unit with `units("mm")` (or `forma eval --unit mm`; default metres) and `.3mf`/`.step` carry it, `.glb` is scaled to metres.
- **Optional Headless Server (`forma-server`):** Separate opt-in HTTP/1.1 worker crate (`cargo build --release -p forma-server`, compact static binary, `< 5 MB` scratch `Dockerfile`) with zero impact on the core `forma` CLI, `forma-mcp`, or the npm/WASM bundle.

## Quickstart

### Option 1 — Zero-Install via npm (Cross-Platform WASM, upstream package — no rigging ops)

```bash
npx -y forma-3d eval --strict --out flange.glb --render flange.png --draw flange.svg <<'EOF'
flange = box(4, 2, 0.4)
  | mat("brushed_steel", color=(0.55, 0.68, 0.85), metallic=0.9, roughness=0.25)
  | cut(cyl(0.5, 1))
  | cut(cyl(0.25, 1), at=[(-1.4,-0.5,0), (-1.4,0.5,0), (1.4,-0.5,0), (1.4,0.5,0)])
section(flange, 0.0)
EOF
```

### Option 2 — Build Native Rust Binary (~1.7–1.8 MB)

```bash
git clone https://github.com/SixthEel/reforma.git
cd reforma
cargo build --release
./target/release/forma eval --strict --out flange.glb --render flange.png --draw flange.svg <<'EOF'
flange = box(4, 2, 0.4)
  | mat("brushed_steel", color=(0.55, 0.68, 0.85), metallic=0.9, roughness=0.25)
  | cut(cyl(0.5, 1))
  | cut(cyl(0.25, 1), at=[(-1.4,-0.5,0), (-1.4,0.5,0), (1.4,-0.5,0), (1.4,0.5,0)])
section(flange, 0.0)
EOF
```

<p align="center">
  <img src="assets/readme_quad_views.png" alt="Built-In Pure-Rust 4-View Studio Renders" width="100%">
</p>

---

## For AI Agents

ReForma is designed for drop-in agent use via **MCP**, **CLI**, **Agent Skills**, or **GBNF constrained decoding**:

- **Agent setup runbook:** [`docs/agent-setup.md`](docs/agent-setup.md).
- **LLM Agent Skill:** [`SKILL.md`](SKILL.md).
- **Machine-readable index:** [`llms.txt`](llms.txt).
- **Full agent integration guide:** [`AGENTS.md`](AGENTS.md).
- **Rigging reference for agents:** `forma spec --topic rig` / MCP `inspect({ topic: "rig" })`.
- **Export an assembly:** [Keep two named parts in one GLB with the CLI or MCP](AGENTS.md#export-two-named-parts-in-one-glb).
- **Constrained-decoding grammar:** [`grammar/forma_pipe.gbnf`](grammar/forma_pipe.gbnf) (`forma spec --gbnf`).

### MCP Server Setup (`forma-mcp` / `npx -p forma-3d forma-3d-mcp`)

Add the MCP server (4 tools: `eval`, `inspect`, `tx`, `export` — **900 `o200k` tokens** total, with fused `eval(out=[])`, batched `export(paths=[])`, named `view`, `inspect(part/lint)`, delta-first `observe()`, staleness `sync:`, and opt-in `--log` JSONL session journaling across native & WASM) to any MCP client:

```json
{
  "mcpServers": {
    "forma": {
      "command": "npx",
      "args": ["-y", "-p", "forma-3d", "forma-3d-mcp"]
    }
  }
}
```

Or invoke directly from any shell-capable agent:
```bash
forma spec                                                # ~485-token language reference
forma spec --topic rig                                    # armature, weights, clips
forma eval --strict --critique --out out.glb script.forma # transactional eval + 0-tok clean critique
forma inspect part.stl                                    # invariants + compiled CAD facts (planes, bores, wall thickness)
forma lint --json script.forma                            # Layer A geometric lint + contact graph
forma render --out preview.png script.forma               # 4-view studio PNG (~2.8 ms, zero GPU)
forma draw --out blueprint.svg script.forma               # dimensioned vector engineering blueprint
```

---

## npm Package (`forma-3d`, upstream)

> The `forma-3d` package on npm is published by upstream and tracks upstream releases, so it has **no `bone`/`bind`/`key`**. For rigging, build this repo (`cargo build --release`) or build the WASM target in [`crates/forma-wasm`](crates/forma-wasm).

[![npm version](https://img.shields.io/npm/v/forma-3d?color=7ae08c&label=npm%20forma-3d)](https://www.npmjs.com/package/forma-3d)

Install or run the zero-dependency WebAssembly engine directly from npm ([**npmjs.com/package/forma-3d**](https://www.npmjs.com/package/forma-3d)) on macOS, Linux, Windows, or in JavaScript/TypeScript:

```bash
npm install forma-3d          # JS/TS ESM + WASM library + CLI + MCP server
npx -y forma-3d eval --strict --out part.glb script.forma
npx -y -p forma-3d forma-3d-mcp  # stdio MCP server
```

```js
import { evalPipe, exportMesh, renderPng } from "forma-3d";

const obs = await evalPipe(`flange = box(4, 2, 0.4) | cut(cyl(0.5, 1))`, { strict: true });
const glb = await exportMesh(`flange = box(4, 2, 0.4) | cut(cyl(0.5, 1))`, "glb");
const png = await renderPng(`flange = box(4, 2, 0.4) | cut(cyl(0.5, 1))`, 512);
```

---

## Where ReForma Runs

The rigging pass is pure Rust over the `.glb` bytes the scene writer already produced, so it costs nothing at runtime and works everywhere the engine does — native, WASM, edge, and offline sandboxes. Because `wasm/forma.wasm` is a **~0.8 MB zero-import WebAssembly module** (zero WASI, zero top-level `node:*` imports) and the static Linux builds are **~1.3 MB LTO `musl` binaries** (no GPU, ~6–14 MB RAM):

| Environment | Providers / Runtimes | How to Run |
|---|---|---|
| **Edge & Browsers** | Cloudflare Workers, Vercel Edge, Netlify Edge, Deno Deploy, Supabase Edge Functions, Fastly Compute, Chrome/Safari/Firefox | Zero-boilerplate on Cloudflare Workers (`workerd` auto-imports `forma.wasm`); `forma-3d/edge` + `forma-3d/forma.wasm` (or `fetch()`) everywhere else |
| **Serverless & Containers** | AWS Lambda (`x86_64` & Graviton `aarch64`), ECS/Fargate, App Runner, Cloudflare Containers, Google Cloud Run, Fly.io, Azure, Railway, Render | `npm install forma-3d` on Node runtimes, static `musl` binary, or the `< 5 MB` `FROM scratch` [`Dockerfile`](Dockerfile) (`forma-server`) |
| **Agent VMs & Notebooks** | `boat.dev`, Modal, E2B, Daytona, Google Colab, Kaggle, Codespaces, Gitpod | `npx -y forma-3d`, `cargo build --release`, or static Linux binary |
| **No-Network Sandboxes** | ChatGPT VM (Code Interpreter / Custom GPTs), air-gapped AWS Lambda & containers | Upload `forma-sandbox-linux-x86_64.zip` from releases (static `forma` + zero-dep [`sandbox/forma.py`](sandbox/forma.py) + `SKILL.md`) |

---

## Documentation

Start from the [**Documentation Hub (`docs/README.md`)**](docs/README.md) or jump straight to a guide:

| Goal | Guide |
|---|---|
| **Rig a model, paint weights, bake clips** | [**How to rig and animate a model**](docs/how-to/rig-and-animate.md) |
| Build your first watertight 3D part step by step | [Tutorial: Build your first watertight 3D part](docs/tutorials/first-part.md) |
| Connect Claude Code, Cursor, Codex, ChatGPT VM, or local LLMs | [How to connect AI agents (MCP, CLI, GBNF & Sandboxes)](docs/how-to/connect-ai-agents.md) |
| Embed `forma-3d` in Node.js, Cloudflare Workers, Edge, or browsers | [How to embed forma-3d in JS, Edge, and Browsers](docs/how-to/embed-wasm-js.md) |
| Deploy `forma-server`, Docker, AWS Lambda, or offline sandboxes | [How to deploy Forma (HTTP, Docker, Cloud & Sandboxes)](docs/how-to/deploy-http-server.md) |
| Author in `mm`/`in` or heal & decimate existing meshes | [How to work with units and process existing meshes](docs/how-to/units-and-mesh-processing.md) |
| CLI flags, exit codes, and native vs WASM parity | [Reference: CLI (`forma` and `forma-3d`)](docs/reference/cli.md) |
| `Forma-Pipe`, `Forma-DSL`, units, and format matrix | [Reference: Language, units, and formats](docs/reference/language-and-formats.md) |
| MCP schemas, JS/TS/Edge API, and HTTP endpoints & limits | [Reference: MCP, JS/TS/Edge, and HTTP APIs](docs/reference/apis.md) |
| Design rationale, crate workspace, and transactional kernel | [Why Forma exists](docs/explanation/why-forma.md) · [Architecture](docs/explanation/architecture.md) |

---

## Contributing

- **Contributor Guide:** [`CONTRIBUTING.md`](CONTRIBUTING.md) — build/test commands, crate layout, non-negotiable binary/token/manifold budgets, and design-review process.
- **Public Roadmap:** [`ROADMAP.md`](ROADMAP.md).
- **Upstream:** [wrong-nebula/sculta](https://github.com/wrong-nebula/sculta) (formerly `forma`) — engine bugs and modelling-language work belong there; rigging belongs here.

Scope for this fork is deliberately small: keep the rig pass a post-process on the exported glTF, add no runtime dependency to the core, and keep the token budget flat. Next on the list: per-vertex weight painting from a mask, dual-quaternion skinning, and clip blending metadata in `extras`.

---

## License

GNU General Public License v3.0 or later (`GPL-3.0-or-later`) — see [`LICENSE`](LICENSE). This is a fork of [Forma](https://github.com/wrong-nebula/sculta) by [wrong-nebula](https://github.com/wrong-nebula), also GPL-3.0-or-later; the same license is kept here, and all upstream copyright notices remain intact.

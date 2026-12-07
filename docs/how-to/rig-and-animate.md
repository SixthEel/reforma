# How to rig and animate a model

Forma models solids; it does not have a skeleton. ReForma adds one as a **post-pass over the exported glTF**: you declare bones, skin each part to a bone, and keyframe poses in the same `.forma` file as the geometry, and the `.glb` writer emits standard glTF 2.0 `skins`, `JOINTS_0`/`WEIGHTS_0` and `animations`.

Nothing else changes: the mesh kernel, vertex packing, materials and node hierarchy are exactly what the scene writer already produced. Any glTF 2.0 consumer — three.js, Babylon, Unity, Godot, Blender, model viewers — loads and animates the result without plugins.

## The three ops

### `bone(name, parent=, head=(x, y, z))`

Declares one joint. `head` is its pivot in **model space** (the same coordinates as the geometry, i.e. Z-up in the declared `units()`), and the joint's local transform is derived from its parent's world position, so the exported hierarchy is a plain glTF node tree.

- Parents must be declared **before** children — the rig is built in file order.
- There must be exactly **one root bone** (a bone with no parent). Multiple roots are an error, because a glTF skin needs a single skeleton root.
- Bone names are used by `bind()` and `key()`, not by the glTF node names when they would collide with a part: a joint named `chest` in a scene that already has a part called `chest` is emitted as `chest_joint`, so name-based lookups in engines stay unambiguous.

### `bind(part, bone)` — rigid skinning

Skins one named part to one joint at weight `1.0`. Use it for every segment that does not bend: a forearm, a foot, a hand, a helmet.

### `bind(part, bone, blend_to=, from=, to=, axis=)` — painted weights

Skins a part across **two** joints with a linear ramp along one model axis:

```forma
bind("waist", "spine", blend_to="pelvis", from=1000, to=1120, axis=z)
```

Weight on the bound bone is `1.0` at or below `from` (in the ramp axis) and `0.0` at or above `to`, linear in between; the `blend_to` bone gets the remainder. That single line removes the seam you would otherwise see at a waist, neck, or elbow without any weight-painting UI.

Rules of thumb:

- `from < to` and both inside the part's extent along `axis`, or the ramp degenerates into a rigid bind.
- Keep ramps narrow — 10–20 % of the part's length. Wider ramps turn a limb into rubber.
- Weights are normalised per vertex, so a part can be split across exactly two joints. Four influences are supported by the format, two are used by the ramp.

### `key(bone, t=, rot=(rx, ry, rz), clip="Name")`

One pose key on one bone at `t` seconds, `rot` in **Euler XYZ degrees in bone-local space**. Keys sharing a `clip` name become one animation; three-valued keys are sampled and emitted as LINEAR rotation channels, so timelines land on the authored times.

A clip whose first and last key match is a loop, which is what every runtime expects for a repeating cycle. Clips do not have to start at `t=0`, but starting at zero keeps playback predictable.

## Worked example

[`examples/rigged-mannequin/mannequin.forma`](../../examples/rigged-mannequin/mannequin.forma) builds a 1800 mm artist's mannequin and rigs it in one file. The shape of it:

```forma
units("mm")

hip_z = 950
shoulder_z = 1415

# --- geometry (unchanged Forma) -------------------------------------------------
pelvis = loft([(hip_z - 55, ellipse(150, 92)), (hip_z + 30, ellipse(138, 88))], segs=24)
waist  = loft([(hip_z + 92, ellipse(126, 84)), (hip_z + 180, ellipse(116, 76))], segs=24)
hand_l = box(150, 82, 52, at=(wrist_x + 72, 0, shoulder_z)) | bevel(vertical, 16, segs=2)

# --- armature: parents first, one root -------------------------------------------
bone("pelvis",    head=(0, 0, hip_z))
bone("spine",     parent="pelvis", head=(0, 0, 1045))
bone("chest",     parent="spine",  head=(0, 0, 1210))
bone("upper_arm.L", parent="chest", head=(185, 0, shoulder_z))
bone("forearm.L",   parent="upper_arm.L", head=(505, 0, shoulder_z))
bone("hand.L",      parent="forearm.L",   head=(765, 0, shoulder_z))

# --- skin: rigid segments, painted seams -----------------------------------------
bind("pelvis", "pelvis")
bind("waist",  "spine", blend_to="pelvis", from=1000, to=1120, axis=z)
bind("upper_arm_l", "upper_arm.L")
bind("hand_l",      "hand.L")

# --- clips ----------------------------------------------------------------------
key("forearm.R", t=0.6, rot=(0, 75, 0), clip="Wave")
key("forearm.R", t=1.0, rot=(0, 95, 0), clip="Wave")
key("thigh.L",   t=0.0, rot=(22, 0, 0), clip="Walk")
key("thigh.L",   t=0.5, rot=(-22, 0, 0), clip="Walk")
```

Export it with the scene flag so all named parts land in one file:

```bash
cargo build --release
./target/release/forma eval --scene --strict \
  --out mannequin.glb --render mannequin.png mannequin.forma
```

Both clips ride along inside the one `.glb` (`Wave`, `Walk`), and the render still comes out of the same zero-GPU studio renderer.

## Verify the result

Never trust "it exported". Check the binary, then check a loader.

```python
import json, struct
b = open("mannequin.glb", "rb").read()
json_len = struct.unpack("<I", b[12:16])[0]
gltf = json.loads(b[20:20 + json_len])
print(gltf["skins"][0]["joints"])                     # node indices of the skeleton
print([a["name"] for a in gltf["animations"]])        # clips
for mesh in gltf["meshes"]:
    for prim in mesh["primitives"]:
        assert "JOINTS_0" in prim["attributes"], "part was never bound"
```

In a browser, load it with three.js and drive one bone — the mesh should follow because it is skinned, not rebuilt:

```js
new GLTFLoader().load("mannequin.glb", (gltf) => {
  const bones = {};
  gltf.scene.traverse((o) => { if (o.isBone) bones[o.name] = o; });
  // three.js strips dots from node names, so `upper_arm.R` is `upper_armR` here.
  bones.upper_armR.rotation.z = THREE.MathUtils.degToRad(-70);
  const mixer = new THREE.AnimationMixer(gltf.scene);
  mixer.clipAction(gltf.animations.find((c) => c.name === "Wave")).play();
});
```

The checks that actually catch bugs:

| Symptom | Cause |
|---|---|
| Mesh explodes / collapses to origin | `JOINTS_0` holding node indices instead of indices into `skin.joints` |
| Part does not move at all | the part was never bound, or its name does not match a `bind()` |
| Limit at every seam | a rigid `bind()` where a `blend_to` ramp was needed |
| Wrong axis bends | bone-local Euler axes do not match world axes; arms along ±X bend about `y` to drop, `z` to swing |

## Limits (on purpose)

- **No IK, constraints, or drivers.** Clips are baked rotations; solve IK in your engine or bake it before export.
- **Two joints per painted part.** The ramp is a single axis, not a weight table. For a shoulder with three-way influence, split the mesh into two parts.
- **No morph targets, no skinning of instances.** `inst()` prototypes are shared meshes; bind the prototype's part instead.
- **One skeleton per export.** Multiple characters need multiple exports (or an `extras` merge downstream).

## See also

- `forma spec --topic rig` (or MCP `inspect({ topic: "rig" })`) — the same reference in ~200 tokens, for agents.
- [Reference: language, units and formats](reference/language-and-formats.md) — where rigging sits in the op table.
- [Upstream Forma](https://github.com/wrong-nebula/forma) — the modelling engine underneath.

//! Rigging: armature, skin bindings and pose clips.
//!
//! Forma models solids, so a rig here is scene metadata rather than geometry: bones with a
//! parent chain, per-part bindings (rigid, or a painted weight ramp between two bones), and
//! keyframed poses. [`apply_rig`] writes that metadata into an exported glTF 2.0 binary using
//! the standard skinning and animation structures (`skins`, `JOINTS_0`, `WEIGHTS_0`,
//! `animations`), so any glTF consumer can pose or animate the result.
//!
//! The rest of the pipeline is untouched: rigging is a post-pass over the `.glb` bytes that
//! the scene writer already produces, which keeps the vertex packing, materials and node
//! hierarchy exactly as they were.

use serde_json::{json, Value};

/// Axis used by a painted weight ramp.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Axis {
    X,
    Y,
    Z,
}

impl Axis {
    pub fn parse(name: &str) -> Result<Self, String> {
        match name.trim().trim_matches('"').to_ascii_lowercase().as_str() {
            "x" => Ok(Axis::X),
            "y" => Ok(Axis::Y),
            "z" => Ok(Axis::Z),
            other => Err(format!("unknown axis '{other}' (expected x, y or z)")),
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            Axis::X => "x",
            Axis::Y => "y",
            Axis::Z => "z",
        }
    }
}

/// Linear weight ramp between the bound bone and a second bone along one model axis.
///
/// Weight on the bound bone is 1.0 at or before `from` and 0.0 at or after `to`, so the seam
/// between two rigid segments (an elbow, a wrist) can be smoothed without hand-editing weights.
#[derive(Debug, Clone)]
pub struct Blend {
    pub to: String,
    pub from: f64,
    pub to_coord: f64,
    pub axis: Axis,
}

/// A part's skin binding.
#[derive(Debug, Clone)]
pub struct Bind {
    pub part: String,
    /// "*" means auto-skin every vertex to its nearest declared bone.
    pub bone: String,
    pub blend: Option<Blend>,
    pub auto: bool,
}

/// One joint. `head` is its pivot in model space (same coordinates as the geometry).
#[derive(Debug, Clone)]
pub struct Bone {
    pub name: String,
    pub parent: Option<String>,
    pub head: [f64; 3],
}

/// One pose key on one bone.
#[derive(Debug, Clone)]
pub struct Key {
    pub bone: String,
    pub time: f64,
    /// Euler XYZ degrees.
    pub rotation: [f64; 3],
    pub translation: Option<[f64; 3]>,
}

/// A named animation: keys sharing a clip name, sampled per bone.
#[derive(Debug, Clone, Default)]
pub struct Clip {
    pub name: String,
    pub keys: Vec<Key>,
}

/// Bones + bindings + clips.
#[derive(Debug, Clone, Default)]
pub struct Rig {
    pub bones: Vec<Bone>,
    pub binds: Vec<Bind>,
    pub clips: Vec<Clip>,
}

impl Rig {
    pub fn is_empty(&self) -> bool {
        self.bones.is_empty() && self.binds.is_empty() && self.clips.is_empty()
    }

    pub fn has_skin(&self) -> bool {
        !self.bones.is_empty() && !self.binds.is_empty()
    }

    pub fn bone(&self, name: &str) -> Option<&Bone> {
        self.bones.iter().find(|b| b.name == name)
    }

    /// Declare a joint. Parents must be declared first so the chain is well founded.
    pub fn add_bone(&mut self, name: &str, parent: Option<&str>, head: [f64; 3]) -> Result<(), String> {
        if name.trim().is_empty() {
            return Err("bone needs a name".into());
        }
        if self.bone(name).is_some() {
            return Err(format!("bone '{name}' already exists"));
        }
        if let Some(parent) = parent {
            if self.bone(parent).is_none() {
                return Err(format!(
                    "bone '{name}': parent '{parent}' is not declared yet (declare parents first)"
                ));
            }
        }
        if !head.iter().all(|c| c.is_finite()) {
            return Err(format!("bone '{name}': head must be finite numbers"));
        }
        self.bones.push(Bone {
            name: name.trim().to_string(),
            parent: parent.map(|p| p.trim().to_string()),
            head,
        });
        Ok(())
    }

    pub fn bind(&mut self, part: &str, bone: &str, blend: Option<Blend>) -> Result<(), String> {
        let auto = bone.trim() == "*";
        if !auto && self.bone(bone).is_none() {
            return Err(format!(
                "bind '{part}': bone '{bone}' is not declared (call bone(\"{bone}\", ...) first)"
            ));
        }
        if let Some(blend) = &blend {
            if self.bone(&blend.to).is_none() {
                return Err(format!(
                    "bind '{part}': blend bone '{}' is not declared",
                    blend.to
                ));
            }
            if !(blend.from.is_finite() && blend.to_coord.is_finite()) {
                return Err(format!("bind '{part}': blend range must be finite"));
            }
            if (blend.to_coord - blend.from).abs() < 1e-12 {
                return Err(format!(
                    "bind '{part}': blend needs from != to on {} (got {}..{})",
                    blend.axis.as_str(),
                    blend.from,
                    blend.to_coord
                ));
            }
        }
        // Allow multiple binds per part so a single mesh can accumulate weights from several bones.
        self.binds.push(Bind {
            part: part.trim().to_string(),
            bone: bone.trim().to_string(),
            blend,
            auto,
        });
        Ok(())
    }

    pub fn key(
        &mut self,
        clip: &str,
        bone: &str,
        time: f64,
        rotation: [f64; 3],
        translation: Option<[f64; 3]>,
    ) -> Result<(), String> {
        if self.bone(bone).is_none() {
            return Err(format!("key: bone '{bone}' is not declared"));
        }
        if !time.is_finite() || time < 0.0 {
            return Err(format!("key('{bone}'): t must be >= 0 (got {time})"));
        }
        if !rotation.iter().all(|c| c.is_finite()) {
            return Err(format!("key('{bone}'): rotation must be finite degrees"));
        }
        let clip_name = if clip.trim().is_empty() { "Action" } else { clip.trim() };
        let entry = match self.clips.iter_mut().find(|c| c.name == clip_name) {
            Some(c) => c,
            None => {
                self.clips.push(Clip { name: clip_name.to_string(), keys: Vec::new() });
                self.clips.last_mut().expect("just pushed")
            }
        };
        entry.keys.push(Key {
            bone: bone.trim().to_string(),
            time,
            rotation,
            translation,
        });
        Ok(())
    }

    /// Number of unique (clip, bone) channels that will be exported.
    pub fn channel_count(&self) -> usize {
        self.clips
            .iter()
            .map(|c| {
                let mut bones: Vec<&str> = c.keys.iter().map(|k| k.bone.as_str()).collect();
                bones.sort_unstable();
                bones.dedup();
                bones.len()
            })
            .sum()
    }
}

fn to_gltf(p: [f64; 3], k: f64, yup: bool) -> [f64; 3] {
    let [x, y, z] = p;
    if yup {
        [x * k, z * k, -y * k]
    } else {
        [x * k, y * k, z * k]
    }
}

/// Model-space coordinate of a glTF-space position along `axis`.
fn model_coord(gltf: [f64; 3], axis: Axis, k: f64, yup: bool) -> f64 {
    let [gx, gy, gz] = gltf;
    if !yup {
        return match axis {
            Axis::X => gx / k,
            Axis::Y => gy / k,
            Axis::Z => gz / k,
        };
    }
    match axis {
        Axis::X => gx / k,
        Axis::Y => -gz / k,
        Axis::Z => gy / k,
    }
}



fn point_segment_distance(p: [f64; 3], a: [f64; 3], b: [f64; 3]) -> f64 {
    let ab = [b[0]-a[0], b[1]-a[1], b[2]-a[2]];
    let ap = [p[0]-a[0], p[1]-a[1], p[2]-a[2]];
    let ab2 = ab[0]*ab[0]+ab[1]*ab[1]+ab[2]*ab[2];
    let t = if ab2 < 1e-24 { 0.0 } else { (ap[0]*ab[0]+ap[1]*ab[1]+ap[2]*ab[2]) / ab2 }.clamp(0.0, 1.0);
    let closest = [a[0]+t*ab[0], a[1]+t*ab[1], a[2]+t*ab[2]];
    let d = [p[0]-closest[0], p[1]-closest[1], p[2]-closest[2]];
    (d[0]*d[0]+d[1]*d[1]+d[2]*d[2]).sqrt()
}

fn quat_xyz_deg(e: [f64; 3]) -> [f64; 4] {
    let (rx, ry, rz) = (
        e[0].to_radians() / 2.0,
        e[1].to_radians() / 2.0,
        e[2].to_radians() / 2.0,
    );
    let (cx, sx) = (rx.cos(), rx.sin());
    let (cy, sy) = (ry.cos(), ry.sin());
    let (cz, sz) = (rz.cos(), rz.sin());
    [
        sx * cy * cz + cx * sy * sz,
        cx * sy * cz - sx * cy * sz,
        cx * cy * sz + sx * sy * cz,
        cx * cy * cz - sx * sy * sz,
    ]
}

/// Little-endian reads that stay in bounds: `None` instead of a panic on a truncated file.
fn le_u32(bytes: &[u8], at: usize) -> Option<u32> {
    bytes.get(at..at + 4)?.try_into().ok().map(u32::from_le_bytes)
}

fn le_f32(bytes: &[u8], at: usize) -> Option<f32> {
    bytes.get(at..at + 4)?.try_into().ok().map(f32::from_le_bytes)
}

fn read_glb(glb: &[u8]) -> Result<(Value, Vec<u8>), String> {
    if glb.len() < 12 {
        return Err("glb: file too short".into());
    }
    let magic = le_u32(glb, 0).ok_or("glb: truncated header")?;
    if magic != 0x4654_6C67 {
        return Err("glb: bad magic (not a glTF binary)".into());
    }
    let total = le_u32(glb, 8).ok_or("glb: truncated header")? as usize;
    let total = total.min(glb.len());
    let mut offset = 12usize;
    let mut json_chunk: Option<Value> = None;
    let mut bin: Vec<u8> = Vec::new();
    while offset + 8 <= total {
        let len = le_u32(glb, offset).ok_or("glb: truncated chunk header")? as usize;
        let kind = le_u32(glb, offset + 4).ok_or("glb: truncated chunk header")?;
        let start = offset + 8;
        let end = start.saturating_add(len).min(total);
        match kind {
            0x4E4F_534A => {
                let text = std::str::from_utf8(&glb[start..end])
                    .map_err(|e| format!("glb: JSON chunk is not utf-8: {e}"))?;
                json_chunk = Some(
                    serde_json::from_str(text).map_err(|e| format!("glb: invalid JSON: {e}"))?,
                );
            }
            0x004E_4942 => bin = glb[start..end].to_vec(),
            _ => {}
        }
        offset = start + len;
        if len % 4 != 0 {
            offset += 4 - (len % 4);
        }
    }
    let json = json_chunk.ok_or("glb: no JSON chunk")?;
    Ok((json, bin))
}

fn write_glb(json: &Value, bin: &[u8]) -> Result<Vec<u8>, String> {
    let mut text = serde_json::to_string(json).map_err(|e| format!("glb: {e}"))?.into_bytes();
    while text.len() % 4 != 0 {
        text.push(b' ');
    }
    let mut bin = bin.to_vec();
    while bin.len() % 4 != 0 {
        bin.push(0);
    }
    let total = 12 + 8 + text.len() + 8 + bin.len();
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(&0x4654_6C67u32.to_le_bytes());
    out.extend_from_slice(&2u32.to_le_bytes());
    out.extend_from_slice(&(total as u32).to_le_bytes());
    out.extend_from_slice(&(text.len() as u32).to_le_bytes());
    out.extend_from_slice(&0x4E4F_534Au32.to_le_bytes());
    out.extend_from_slice(&text);
    out.extend_from_slice(&(bin.len() as u32).to_le_bytes());
    out.extend_from_slice(&0x004E_4942u32.to_le_bytes());
    out.extend_from_slice(&bin);
    Ok(out)
}

fn accessor_vec3_f64(
    accessors: &[Value],
    views: &[Value],
    bin: &[u8],
    index: usize,
) -> Result<Vec<[f64; 3]>, String> {
    let acc = accessors
        .get(index)
        .ok_or_else(|| format!("accessor {index} missing"))?;
    let count = acc["count"].as_u64().unwrap_or(0) as usize;
    let ctype = acc["componentType"].as_u64().unwrap_or(0);
    if ctype != 5126 {
        return Err(format!("accessor {index}: expected float positions"));
    }
    let view_idx = acc["bufferView"].as_u64().ok_or("accessor without bufferView")? as usize;
    let view = views
        .get(view_idx)
        .ok_or_else(|| format!("bufferView {view_idx} missing"))?;
    let base = view["byteOffset"].as_u64().unwrap_or(0) as usize
        + acc["byteOffset"].as_u64().unwrap_or(0) as usize;
    let stride = view["byteStride"].as_u64().unwrap_or(12) as usize;
    let mut out = Vec::with_capacity(count);
    for i in 0..count {
        let at = base + i * stride;
        if at + 12 > bin.len() {
            return Err(format!("accessor {index}: read past end of buffer"));
        }
        let x = le_f32(bin, at).ok_or_else(|| format!("accessor {index}: truncated"))? as f64;
        let y = le_f32(bin, at + 4).ok_or_else(|| format!("accessor {index}: truncated"))? as f64;
        let z = le_f32(bin, at + 8).ok_or_else(|| format!("accessor {index}: truncated"))? as f64;
        out.push([x, y, z]);
    }
    Ok(out)
}

/// Write `rig` into an exported glTF binary.
///
/// `meters_per_unit` is the scene's unit scale (the same factor the exporter applied to the
/// vertices), and `yup` says whether the geometry was converted Z-up to Y-up.
pub fn apply_rig(glb: &[u8], rig: &Rig, meters_per_unit: f64, yup: bool) -> Result<Vec<u8>, String> {
    if rig.is_empty() {
        return Ok(glb.to_vec());
    }
    if !meters_per_unit.is_finite() || meters_per_unit <= 0.0 {
        return Err("rig: invalid unit scale".into());
    }
    let (mut json, mut bin) = read_glb(glb)?;
    if json.get("skins").is_some() {
        return Err("rig: glb already carries a skin".into());
    }

    let mut views: Vec<Value> = json["bufferViews"].as_array().cloned().unwrap_or_default();
    let mut accessors: Vec<Value> = json["accessors"].as_array().cloned().unwrap_or_default();
    let mut nodes: Vec<Value> = json["nodes"].as_array().cloned().unwrap_or_default();

    // ---- joints ----
    // Two different indices matter and mixing them up silently breaks every consumer:
    // `joint_of` is the glTF *node* index (for animation targets), `slot_of` is the position
    // inside `skin.joints` (what JOINTS_0 stores).
    let slot_of: std::collections::BTreeMap<&str, usize> = rig
        .bones
        .iter()
        .enumerate()
        .map(|(i, b)| (b.name.as_str(), i))
        .collect();
    let mut joint_of: std::collections::BTreeMap<String, usize> = Default::default();
    let mut world: std::collections::BTreeMap<String, [f64; 3]> = Default::default();
    // Bones frequently share a name with the part they drive ("head", "chest"). glTF itself
    // allows duplicate node names, but loaders deduplicate them (`chest` -> `chest_1`), which
    // silently breaks any name-based lookup. Suffix the joint instead so both stay addressable.
    let mut taken: std::collections::BTreeSet<String> = nodes
        .iter()
        .filter_map(|n| n["name"].as_str().map(str::to_string))
        .collect();
    for bone in &rig.bones {
        let g = to_gltf(bone.head, meters_per_unit, yup);
        let translation = match &bone.parent {
            Some(parent) => {
                let pg = *world
                    .get(parent)
                    .ok_or_else(|| format!("bone '{}': parent '{parent}' missing", bone.name))?;
                [g[0] - pg[0], g[1] - pg[1], g[2] - pg[2]]
            }
            None => g,
        };
        let node_name = if taken.contains(&bone.name) {
            format!("{}_joint", bone.name)
        } else {
            bone.name.clone()
        };
        taken.insert(node_name.clone());
        let node = json!({ "name": node_name, "translation": translation });
        if let Some(parent) = &bone.parent {
            let pidx = *joint_of
                .get(parent)
                .ok_or_else(|| format!("bone '{}': parent '{parent}' missing", bone.name))?;
            let mut children = nodes[pidx]["children"]
                .as_array()
                .cloned()
                .unwrap_or_default();
            children.push(json!(nodes.len()));
            nodes[pidx]["children"] = Value::Array(children);
        }
        joint_of.insert(bone.name.clone(), nodes.len());
        world.insert(bone.name.clone(), g);
        nodes.push(node);
    }
    let roots: Vec<usize> = rig
        .bones
        .iter()
        .filter(|b| b.parent.is_none())
        .filter_map(|b| joint_of.get(&b.name).copied())
        .collect();
    if roots.len() != 1 {
        return Err(format!(
            "rig: expected exactly one root bone, found {} ({:?})",
            roots.len(),
            rig.bones.iter().filter(|b| b.parent.is_none()).map(|b| b.name.as_str()).collect::<Vec<_>>()
        ));
    }

    // ---- inverse bind matrices (bones are translation-only, so the inverse is -head) ----
    let mut ibm = Vec::with_capacity(rig.bones.len() * 64);
    for bone in &rig.bones {
        let [hx, hy, hz] = world[&bone.name];
        for v in [1.0f32, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, -hx as f32, -hy as f32, -hz as f32, 1.0] {
            ibm.extend_from_slice(&v.to_le_bytes());
        }
    }
    while bin.len() % 4 != 0 {
        bin.push(0);
    }
    let ibm_offset = bin.len();
    bin.extend_from_slice(&ibm);
    views.push(json!({"buffer": 0, "byteOffset": ibm_offset, "byteLength": ibm.len()}));
    let ibm_view = views.len() - 1;
    accessors.push(json!({
        "bufferView": ibm_view,
        "componentType": 5126,
        "count": rig.bones.len(),
        "type": "MAT4"
    }));
    let ibm_acc = accessors.len() - 1;

    let scene_nodes = json["scenes"][0]["nodes"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    json["skins"] = json!([{
        "name": "forma_rig",
        "joints": rig.bones.iter().map(|b| joint_of[&b.name]).collect::<Vec<_>>(),
        "inverseBindMatrices": ibm_acc,
        "skeleton": roots[0],
    }]);
    let mut scene_nodes = scene_nodes;
    scene_nodes.push(json!(roots[0]));
    json["scenes"][0]["nodes"] = Value::Array(scene_nodes);

    // ---- bindings: accumulate JOINTS_0/WEIGHTS_0 per mesh across all binds ----
    // Group binds by part so a single mesh can carry weights from multiple bones.
    let mut parts_with_binds: Vec<String> = Vec::new();
    let mut seen_parts: std::collections::BTreeSet<String> = Default::default();
    for b in &rig.binds {
        if seen_parts.insert(b.part.clone()) {
            parts_with_binds.push(b.part.clone());
        }
    }

    // Precompute each bone's segment endpoints in glTF space for auto-skinning.
    let bone_seg_ends: Vec<([f64; 3], [f64; 3])> = rig
        .bones
        .iter()
        .map(|bone| {
            let head = *world.get(&bone.name).expect("bone world");
            let parent_head = bone
                .parent
                .as_ref()
                .and_then(|p| world.get(p).copied())
                .unwrap_or(head);
            (parent_head, head)
        })
        .collect();

    for part in &parts_with_binds {
        let binds_for_part: Vec<&Bind> = rig.binds.iter().filter(|b| &b.part == part).collect();
        let node_idx = nodes
            .iter()
            .position(|n| n["name"].as_str() == Some(part.as_str()))
            .ok_or_else(|| {
                format!(
                    "bind '{}': no such part in the scene (parts in file: {})",
                    part,
                    nodes
                        .iter()
                        .filter_map(|n| n["name"].as_str())
                        .take(12)
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            })?;
        let mesh_idx = nodes[node_idx]["mesh"]
            .as_u64()
            .ok_or_else(|| format!("bind '{}': node has no mesh", part))?
            as usize;
        nodes[node_idx]["skin"] = json!(0);

        let prim_count = json["meshes"][mesh_idx]["primitives"]
            .as_array()
            .map(|a| a.len())
            .unwrap_or(0);
        for pi in 0..prim_count {
            let pos_acc = json["meshes"][mesh_idx]["primitives"][pi]["attributes"]["POSITION"]
                .as_u64()
                .ok_or_else(|| format!("bind '{}': primitive without POSITION", part))?
                as usize;
            let positions = accessor_vec3_f64(&accessors, &views, &bin, pos_acc)?;
            let count = positions.len();

            // Accumulate per-vertex (bone slot -> weight).
            let mut acc: Vec<std::collections::BTreeMap<usize, f64>> =
                vec![Default::default(); count];

            for bind in &binds_for_part {
                if bind.auto {
                    for (vi, p) in positions.iter().enumerate() {
                        let mut raw: Vec<(usize, f64)> = Vec::with_capacity(rig.bones.len());
                        for (si, seg) in bone_seg_ends.iter().enumerate() {
                            let (a, b) = *seg;
                            let d = point_segment_distance(*p, a, b);
                            let w = 1.0 / (d * d + 1e-4);
                            raw.push((si, w));
                        }
                        let sum: f64 = raw.iter().map(|x| x.1).sum();
                        if sum > 0.0 {
                            for (si, w) in raw {
                                *acc[vi].entry(si).or_insert(0.0) += w / sum;
                            }
                        }
                    }
                } else {
                    let joint_a = slot_of[bind.bone.as_str()];
                    for (vi, p) in positions.iter().enumerate() {
                        let (ja, wa, jb, wb) = match &bind.blend {
                            Some(blend) => {
                                let c = model_coord(*p, blend.axis, meters_per_unit, yup);
                                let span = blend.to_coord - blend.from;
                                let t = ((c - blend.from) / span).clamp(0.0, 1.0);
                                (joint_a, 1.0 - t, slot_of[blend.to.as_str()], t)
                            }
                            None => (joint_a, 1.0, joint_a, 0.0),
                        };
                        *acc[vi].entry(ja).or_insert(0.0) += wa;
                        if wb > 0.0 {
                            *acc[vi].entry(jb).or_insert(0.0) += wb;
                        }
                    }
                }
            }

            // Normalize each vertex and write top-4 influences.
            let mut joints_bytes = Vec::with_capacity(count * 4);
            let mut weights_bytes = Vec::with_capacity(count * 16);
            for acc_vi in acc.iter_mut().take(count) {
                let sum: f64 = acc_vi.values().sum();
                if sum > 0.0 {
                    for val in acc_vi.values_mut() {
                        *val /= sum;
                    }
                }
                let mut v: Vec<(usize, f64)> = acc_vi.iter().map(|(k, val)| (*k, *val)).collect();
                v.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
                v.truncate(4);
                while v.len() < 4 {
                    v.push((0, 0.0));
                }
                let s2: f64 = v.iter().map(|x| x.1).sum();
                if s2 > 0.0 {
                    for x in v.iter_mut() {
                        x.1 /= s2;
                    }
                }
                joints_bytes.extend_from_slice(&[v[0].0 as u8, v[1].0 as u8, v[2].0 as u8, v[3].0 as u8]);
                for x in &v {
                    weights_bytes.extend_from_slice(&(x.1 as f32).to_le_bytes());
                }
            }

            while bin.len() % 4 != 0 {
                bin.push(0);
            }
            let j_offset = bin.len();
            bin.extend_from_slice(&joints_bytes);
            views.push(json!({"buffer": 0, "byteOffset": j_offset, "byteLength": joints_bytes.len(), "target": 34962}));
            let j_view = views.len() - 1;
            accessors.push(json!({
                "bufferView": j_view, "componentType": 5121, "count": count, "type": "VEC4"
            }));
            let j_acc = accessors.len() - 1;

            let w_offset = bin.len();
            bin.extend_from_slice(&weights_bytes);
            views.push(json!({"buffer": 0, "byteOffset": w_offset, "byteLength": weights_bytes.len(), "target": 34962}));
            let w_view = views.len() - 1;
            accessors.push(json!({
                "bufferView": w_view, "componentType": 5126, "count": count, "type": "VEC4"
            }));
            let w_acc = accessors.len() - 1;

            if let Some(attrs) = json["meshes"][mesh_idx]["primitives"][pi]["attributes"].as_object_mut() {
                attrs.insert("JOINTS_0".into(), json!(j_acc));
                attrs.insert("WEIGHTS_0".into(), json!(w_acc));
            }
        }
    }

    // ---- clips ----
    if !rig.clips.is_empty() {
        let mut animations: Vec<Value> = Vec::new();
        for clip in &rig.clips {
            let mut per_bone: std::collections::BTreeMap<&str, Vec<&Key>> = Default::default();
            for key in &clip.keys {
                per_bone.entry(key.bone.as_str()).or_default().push(key);
            }
            let mut samplers: Vec<Value> = Vec::new();
            let mut channels: Vec<Value> = Vec::new();
            for (bone, mut keys) in per_bone {
                keys.sort_by(|a, b| a.time.partial_cmp(&b.time).unwrap_or(std::cmp::Ordering::Equal));

                let times: Vec<f32> = keys.iter().map(|k| k.time as f32).collect();
                let mut t_bytes = Vec::with_capacity(times.len() * 4);
                for t in &times {
                    t_bytes.extend_from_slice(&t.to_le_bytes());
                }
                while bin.len() % 4 != 0 {
                    bin.push(0);
                }
                let t_offset = bin.len();
                bin.extend_from_slice(&t_bytes);
                views.push(json!({"buffer": 0, "byteOffset": t_offset, "byteLength": t_bytes.len()}));
                let t_view = views.len() - 1;
                accessors.push(json!({
                    "bufferView": t_view, "componentType": 5126, "count": times.len(), "type": "SCALAR",
                    "min": [times[0]], "max": [times[times.len() - 1]]
                }));
                let t_acc = accessors.len() - 1;

                let quats: Vec<[f32; 4]> = keys
                    .iter()
                    .map(|k| {
                        let q = quat_xyz_deg(k.rotation);
                        [q[0] as f32, q[1] as f32, q[2] as f32, q[3] as f32]
                    })
                    .collect();
                let mut q_bytes = Vec::with_capacity(quats.len() * 16);
                for q in &quats {
                    for c in q {
                        q_bytes.extend_from_slice(&c.to_le_bytes());
                    }
                }
                let q_offset = bin.len();
                bin.extend_from_slice(&q_bytes);
                views.push(json!({"buffer": 0, "byteOffset": q_offset, "byteLength": q_bytes.len()}));
                let q_view = views.len() - 1;
                accessors.push(json!({
                    "bufferView": q_view, "componentType": 5126, "count": quats.len(), "type": "VEC4"
                }));
                let q_acc = accessors.len() - 1;

                let node = joint_of[bone];
                samplers.push(json!({"input": t_acc, "output": q_acc, "interpolation": "LINEAR"}));
                channels.push(json!({
                    "sampler": samplers.len() - 1,
                    "target": {"node": node, "path": "rotation"}
                }));

                if keys.iter().any(|k| k.translation.is_some()) {
                    let mut tr_bytes = Vec::with_capacity(keys.len() * 12);
                    for key in &keys {
                        let t = key.translation.unwrap_or([0.0, 0.0, 0.0]);
                        let g = to_gltf(t, meters_per_unit, yup);
                        for c in g {
                            tr_bytes.extend_from_slice(&(c as f32).to_le_bytes());
                        }
                    }
                    while bin.len() % 4 != 0 {
                        bin.push(0);
                    }
                    let tr_offset = bin.len();
                    bin.extend_from_slice(&tr_bytes);
                    views.push(json!({"buffer": 0, "byteOffset": tr_offset, "byteLength": tr_bytes.len()}));
                    let tr_view = views.len() - 1;
                    accessors.push(json!({
                        "bufferView": tr_view, "componentType": 5126, "count": keys.len(), "type": "VEC3"
                    }));
                    let tr_acc = accessors.len() - 1;
                    samplers.push(json!({"input": t_acc, "output": tr_acc, "interpolation": "LINEAR"}));
                    channels.push(json!({
                        "sampler": samplers.len() - 1,
                        "target": {"node": node, "path": "translation"}
                    }));
                }
            }
            animations.push(json!({
                "name": clip.name,
                "samplers": samplers,
                "channels": channels
            }));
        }
        json["animations"] = Value::Array(animations);
    }

    json["nodes"] = Value::Array(nodes);
    json["accessors"] = Value::Array(accessors);
    json["bufferViews"] = Value::Array(views);
    json["buffers"] = json!([{"byteLength": bin.len()}]);
    if let Some(asset) = json.get_mut("asset").and_then(|a| a.as_object_mut()) {
        let extras = asset.entry("extras").or_insert_with(|| json!({}));
        if let Some(extras) = extras.as_object_mut() {
            extras.insert(
                "forma_rig".into(),
                json!({
                    "bones": rig.bones.len(),
                    "skinned_parts": rig.binds.len(),
                    "clips": rig.clips.iter().map(|c| c.name.clone()).collect::<Vec<_>>(),
                }),
            );
        }
    }
    write_glb(&json, &bin)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(glb: &[u8]) -> Value {
        let (json, _) = read_glb(glb).expect("parse glb");
        json
    }

    fn tiny_scene_glb() -> Vec<u8> {
        use crate::primitives::{make_box, make_cylinder};
        use crate::scene::Scene;
        let mut scene = Scene::new();
        scene
            .set_part("base", make_box(1.0, 1.0, 0.2, 1))
            .expect("base part");
        scene
            .set_part("rod", make_cylinder(0.2, 1.0, 16, 2))
            .expect("rod part");
        scene.export_scene_glb_bytes(true).expect("scene glb")
    }

    #[test]
    fn rigid_bind_writes_skin_and_weights() {
        let glb = tiny_scene_glb();
        let mut rig = Rig::default();
        rig.add_bone("root", None, [0.0, 0.0, 0.0]).unwrap();
        rig.add_bone("top", Some("root"), [0.0, 0.0, 1.0]).unwrap();
        rig.bind("base", "root", None).unwrap();
        rig.bind("rod", "top", None).unwrap();
        let out = apply_rig(&glb, &rig, 1.0, true).unwrap();
        let json = parse(&out);
        assert_eq!(json["skins"][0]["joints"].as_array().unwrap().len(), 2);
        assert_eq!(json["nodes"].as_array().unwrap().len(), 4, "2 parts + 2 joints");
        let base = json["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|n| n["name"] == "base")
            .unwrap();
        assert_eq!(base["skin"], 0);
        let prim = &json["meshes"][base["mesh"].as_u64().unwrap() as usize]["primitives"][0];
        let j = prim["attributes"]["JOINTS_0"].as_u64().expect("JOINTS_0");
        let w = prim["attributes"]["WEIGHTS_0"].as_u64().expect("WEIGHTS_0");
        assert_eq!(json["accessors"][j as usize]["count"], json["accessors"][w as usize]["count"]);
        assert_eq!(json["accessors"][w as usize]["componentType"], 5126);
        assert_eq!(json["asset"]["extras"]["forma_rig"]["bones"], 2);

        // JOINTS_0 must index skin.joints (0..n-1), never the glTF node index.
        let joints_acc = json["accessors"][j as usize]["bufferView"].as_u64().unwrap() as usize;
        let view = &json["bufferViews"][joints_acc];
        let (_, bin) = read_glb(&out).unwrap();
        let base = view["byteOffset"].as_u64().unwrap() as usize;
        let n = json["accessors"][j as usize]["count"].as_u64().unwrap() as usize;
        let mut max_joint = 0u8;
        for i in 0..n {
            for k in 0..4 {
                max_joint = max_joint.max(bin[base + i * 4 + k]);
            }
        }
        let joint_count = json["skins"][0]["joints"].as_array().unwrap().len();
        assert!(
            (max_joint as usize) < joint_count,
            "JOINTS_0 value {max_joint} exceeds skin joint count {joint_count}"
        );
    }

    #[test]
    fn blend_bind_ramps_weights_along_axis() {
        let glb = tiny_scene_glb();
        let mut rig = Rig::default();
        rig.add_bone("low", None, [0.0, 0.0, 0.0]).unwrap();
        rig.add_bone("high", Some("low"), [0.0, 0.0, 1.0]).unwrap();
        // The test box spans z = -0.1..0.1, so a -0.2..0.2 ramp puts both faces mid-gradient.
        rig.bind(
            "base",
            "low",
            Some(Blend { to: "high".into(), from: -0.2, to_coord: 0.2, axis: Axis::Z }),
        )
        .unwrap();
        let out = apply_rig(&glb, &rig, 1.0, true).unwrap();
        let json = parse(&out);
        let node = json["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|n| n["name"] == "base")
            .unwrap();
        let prim = &json["meshes"][node["mesh"].as_u64().unwrap() as usize]["primitives"][0];
        let w_acc = prim["attributes"]["WEIGHTS_0"].as_u64().unwrap() as usize;
        let view_idx = json["accessors"][w_acc]["bufferView"].as_u64().unwrap() as usize;
        let view = &json["bufferViews"][view_idx];
        let (_, bin) = read_glb(&out).unwrap();
        let offset = view["byteOffset"].as_u64().unwrap() as usize;
        let count = json["accessors"][w_acc]["count"].as_u64().unwrap() as usize;
        let mut saw_mixed = false;
        for i in 0..count {
            let at = offset + i * 16;
            let wa = f32::from_le_bytes(bin[at..at + 4].try_into().unwrap());
            let wb = f32::from_le_bytes(bin[at + 4..at + 8].try_into().unwrap());
            assert!((wa + wb - 1.0).abs() < 1e-5, "weights must sum to 1 (got {wa}+{wb})");
            if wa > 0.05 && wa < 0.95 {
                saw_mixed = true;
            }
        }
        assert!(saw_mixed, "a blend ramp should produce partial weights");
    }

    #[test]
    fn clip_writes_animation_channels() {
        let glb = tiny_scene_glb();
        let mut rig = Rig::default();
        rig.add_bone("root", None, [0.0, 0.0, 0.0]).unwrap();
        rig.add_bone("arm", Some("root"), [0.0, 0.0, 1.0]).unwrap();
        rig.bind("rod", "arm", None).unwrap();
        rig.key("Wave", "arm", 0.0, [0.0, 0.0, 0.0], None).unwrap();
        rig.key("Wave", "arm", 1.0, [0.0, 0.0, 90.0], None).unwrap();
        let out = apply_rig(&glb, &rig, 1.0, true).unwrap();
        let json = parse(&out);
        assert_eq!(json["animations"][0]["name"], "Wave");
        assert_eq!(json["animations"][0]["channels"].as_array().unwrap().len(), 1);
        let input = json["animations"][0]["samplers"][0]["input"].as_u64().unwrap();
        assert_eq!(json["accessors"][input as usize]["max"][0], 1.0);
    }

    #[test]
    fn joint_nodes_stay_uniquely_named_when_a_part_shares_the_name() {
        let glb = tiny_scene_glb();
        let mut rig = Rig::default();
        rig.add_bone("base", None, [0.0, 0.0, 0.0]).unwrap();
        rig.add_bone("top", Some("base"), [0.0, 0.0, 1.0]).unwrap();
        rig.bind("base", "base", None).unwrap();
        rig.bind("rod", "top", None).unwrap();
        let out = apply_rig(&glb, &rig, 1.0, true).unwrap();
        let json = parse(&out);
        let names: Vec<&str> = json["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|n| n["name"].as_str())
            .collect();
        let mut sorted = names.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), names.len(), "node names must be unique: {names:?}");
        assert!(names.contains(&"base"), "the part keeps its own name");
        assert!(names.contains(&"base_joint"), "the clashing joint is suffixed");
    }

    #[test]
    fn undeclared_bone_and_missing_part_are_errors() {
        let glb = tiny_scene_glb();
        let mut rig = Rig::default();
        rig.add_bone("root", None, [0.0, 0.0, 0.0]).unwrap();
        assert!(rig.bind("base", "ghost", None).is_err());
        rig.bind("ghost_part", "root", None).unwrap();
        let out = apply_rig(&glb, &rig, 1.0, true);
        assert!(out.is_err(), "binding a part that is not in the scene must fail");
    }
}

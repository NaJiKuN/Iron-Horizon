#![forbid(unsafe_code)]

use std::collections::BTreeMap;

/// MagicaVoxel `.vox` binary RIFF format (`ephtracy/voxel-model` MIT spec) reader & writer.
pub const VOX_MAGIC: [u8; 4] = *b"VOX ";
pub const VOX_VERSION_150: u32 = 150;
pub const VOX_VERSION_200: u32 = 200;

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct VoxPoint {
    pub x: u8,
    pub y: u8,
    pub z: u8,
    pub color_index: u8,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VoxModel {
    pub size: [u32; 3],
    pub voxels: Vec<VoxPoint>,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum VoxMatlType {
    Diffuse,
    Metal,
    Emit,
    Glass,
    Blend,
    Media,
}

impl VoxMatlType {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Diffuse => "_diffuse",
            Self::Metal => "_metal",
            Self::Emit => "_emit",
            Self::Glass => "_glass",
            Self::Blend => "_blend",
            Self::Media => "_media",
        }
    }

    pub fn from_vox_str(s: &str) -> Self {
        match s {
            "_metal" => Self::Metal,
            "_emit" => Self::Emit,
            "_glass" => Self::Glass,
            "_blend" => Self::Blend,
            "_media" => Self::Media,
            _ => Self::Diffuse,
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct VoxMaterial {
    pub matl_type: VoxMatlType,
    pub rough_milli: u16,
    pub metal_milli: u16,
    pub emit_milli: u16,
    pub flux: u8,
}

impl Default for VoxMaterial {
    fn default() -> Self {
        Self {
            matl_type: VoxMatlType::Diffuse,
            rough_milli: 820,
            metal_milli: 0,
            emit_milli: 0,
            flux: 0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VoxTrnFrame {
    pub translation: [i32; 3],
    /// Raw MagicaVoxel `_r` packed rotation byte (`4` = identity).
    pub rotation_byte: u8,
    pub extra_attrs: BTreeMap<String, String>,
}

impl Default for VoxTrnFrame {
    fn default() -> Self {
        Self {
            translation: [0, 0, 0],
            rotation_byte: 4,
            extra_attrs: BTreeMap::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VoxTransformNode {
    pub node_id: u32,
    pub name: Option<String>,
    pub attrs: BTreeMap<String, String>,
    pub child_node_id: u32,
    pub reserved_id: i32,
    pub layer_id: i32,
    pub frames: Vec<VoxTrnFrame>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VoxGroupNode {
    pub node_id: u32,
    pub attrs: BTreeMap<String, String>,
    pub child_node_ids: Vec<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VoxShapeModelRef {
    pub model_id: u32,
    pub attrs: BTreeMap<String, String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VoxShapeNode {
    pub node_id: u32,
    pub attrs: BTreeMap<String, String>,
    pub models: Vec<VoxShapeModelRef>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VoxSceneNode {
    Transform(VoxTransformNode),
    Group(VoxGroupNode),
    Shape(VoxShapeNode),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorldVoxel {
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub color_index: u8,
    pub branch_name: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FlattenedVoxScene {
    pub voxels: Vec<WorldVoxel>,
    pub branch_pivots_vox: BTreeMap<String, [i32; 3]>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VoxFormatError {
    UnexpectedEof,
    InvalidMagic,
    UnsupportedVersion(u32),
    MissingMainChunk,
    MalformedChunk { chunk_id: String, detail: String },
    InvalidRotationByte(u8),
    NoModelsInFile,
}

impl std::fmt::Display for VoxFormatError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::UnexpectedEof => write!(f, "unexpected EOF while reading .vox stream"),
            Self::InvalidMagic => write!(f, "invalid .vox magic header (expected 'VOX ')"),
            Self::UnsupportedVersion(v) => write!(f, "unsupported .vox version {v}"),
            Self::MissingMainChunk => write!(f, "missing root MAIN chunk in .vox file"),
            Self::MalformedChunk { chunk_id, detail } => {
                write!(f, "malformed .vox chunk '{chunk_id}': {detail}")
            }
            Self::InvalidRotationByte(b) => write!(f, "invalid MagicaVoxel _r byte 0x{b:02x}"),
            Self::NoModelsInFile => write!(f, ".vox file contains zero SIZE/XYZI models"),
        }
    }
}

impl std::error::Error for VoxFormatError {}

#[derive(Clone, Debug)]
pub struct VoxFile {
    pub version: u32,
    pub models: Vec<VoxModel>,
    /// `palette[color_index - 1]` for `color_index in 1..=255` (`RGBA[0..254]`).
    pub palette: [[u8; 4]; 255],
    /// Material properties keyed by `color_index` (`1..=255`).
    pub materials: BTreeMap<u8, VoxMaterial>,
    /// Scene graph nodes keyed by `node_id`. Empty for legacy v150 single-model `.vox`.
    pub scene_nodes: BTreeMap<u32, VoxSceneNode>,
}

impl Default for VoxFile {
    fn default() -> Self {
        Self {
            version: VOX_VERSION_200,
            models: Vec::new(),
            palette: default_palette_255(),
            materials: BTreeMap::new(),
            scene_nodes: BTreeMap::new(),
        }
    }
}

pub fn default_palette_255() -> [[u8; 4]; 255] {
    let mut out = [[120_u8, 124, 132, 255]; 255];
    for idx in 1_u16..=255 {
        let i = (idx - 1) as usize;
        let ci = idx as u8;
        out[i] = if (240..=247).contains(&ci) {
            let lum = 158_u8.saturating_add((ci - 240) * 9);
            [lum, lum, lum, 255]
        } else if (224..=239).contains(&ci) {
            match ci {
                224..=228 => [0x38, 0xBD, 0xF8, 255],
                229..=232 => [0xF9, 0x73, 0x16, 255],
                233..=235 => [0xEA, 0xB3, 0x08, 255],
                _ => [0x7C, 0xF5, 0xFF, 255],
            }
        } else if (200..=223).contains(&ci) {
            let base = 92_u8.saturating_add((ci - 200) * 4);
            [base, base.saturating_add(4), base.saturating_add(10), 255]
        } else if (32..=63).contains(&ci) {
            let v = 132_u8.saturating_sub((ci - 32).saturating_mul(2));
            [v.saturating_sub(8), v, v.saturating_add(14), 255]
        } else if (64..=95).contains(&ci) {
            let v = 112_u8.saturating_sub((ci - 64).saturating_mul(2));
            [
                v.saturating_add(6),
                v.saturating_add(4),
                v.saturating_sub(4),
                255,
            ]
        } else if (96..=127).contains(&ci) {
            let v = 148_u8.saturating_sub((ci - 96).saturating_mul(2));
            [
                v.saturating_add(14),
                v.saturating_add(4),
                v.saturating_sub(18),
                255,
            ]
        } else if (160..=175).contains(&ci) {
            [0x4A, 0xB8, 0x9E, 255]
        } else {
            let v = 88_u8.saturating_add((ci % 32).saturating_mul(4));
            [v, v.saturating_add(2), v.saturating_add(4), 255]
        };
    }
    out
}

/// Decodes MagicaVoxel `_r` packed rotation byte (`row0 = idx0`, `row1 = idx1`, `row2 = 3 - idx0 - idx1`).
pub fn decode_rotation_matrix(r: u8) -> Result<[[i32; 3]; 3], VoxFormatError> {
    let idx0 = (r & 0x03) as usize;
    let idx1 = ((r >> 2) & 0x03) as usize;
    if idx0 >= 3 || idx1 >= 3 || idx0 == idx1 {
        return Err(VoxFormatError::InvalidRotationByte(r));
    }
    let idx2 = 3 - idx0 - idx1;
    let s0 = if (r & 0x10) != 0 { -1 } else { 1 };
    let s1 = if (r & 0x20) != 0 { -1 } else { 1 };
    let s2 = if (r & 0x40) != 0 { -1 } else { 1 };

    let mut mat = [[0_i32; 3]; 3];
    mat[0][idx0] = s0;
    mat[1][idx1] = s1;
    mat[2][idx2] = s2;
    Ok(mat)
}

#[inline]
fn mul_mat3_vec3(m: &[[i32; 3]; 3], v: [i32; 3]) -> [i32; 3] {
    [
        m[0][0] * v[0] + m[0][1] * v[1] + m[0][2] * v[2],
        m[1][0] * v[0] + m[1][1] * v[1] + m[1][2] * v[2],
        m[2][0] * v[0] + m[2][1] * v[1] + m[2][2] * v[2],
    ]
}

#[inline]
fn mul_mat3_mat3(a: &[[i32; 3]; 3], b: &[[i32; 3]; 3]) -> [[i32; 3]; 3] {
    let mut out = [[0_i32; 3]; 3];
    for r in 0..3 {
        for c in 0..3 {
            out[r][c] = a[r][0] * b[0][c] + a[r][1] * b[1][c] + a[r][2] * b[2][c];
        }
    }
    out
}

impl VoxFile {
    /// Looks up the RGBA color for a `.vox` voxel `color_index` (`1..=255`) using `RGBA[color_index - 1]`.
    pub fn rgba_for_color_index(&self, color_index: u8) -> [u8; 4] {
        if color_index == 0 {
            return [0, 0, 0, 0];
        }
        self.palette[(color_index - 1) as usize]
    }

    pub fn material_for_color_index(&self, color_index: u8) -> VoxMaterial {
        if let Some(m) = self.materials.get(&color_index) {
            return *m;
        }
        if (224..=239).contains(&color_index) {
            VoxMaterial {
                matl_type: VoxMatlType::Emit,
                rough_milli: 200,
                metal_milli: 0,
                emit_milli: 1000,
                flux: 2,
            }
        } else if (200..=223).contains(&color_index) {
            VoxMaterial {
                matl_type: VoxMatlType::Metal,
                rough_milli: 320,
                metal_milli: 850,
                emit_milli: 0,
                flux: 0,
            }
        } else {
            VoxMaterial::default()
        }
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self, VoxFormatError> {
        let mut cursor = ByteCursor::new(bytes);
        let magic = cursor.read_array4()?;
        if magic != VOX_MAGIC {
            return Err(VoxFormatError::InvalidMagic);
        }
        let version = cursor.read_u32_le()?;
        if version != VOX_VERSION_150 && version != VOX_VERSION_200 {
            return Err(VoxFormatError::UnsupportedVersion(version));
        }

        let main_id = cursor.read_array4()?;
        if &main_id != b"MAIN" {
            return Err(VoxFormatError::MissingMainChunk);
        }
        let main_content_sz = cursor.read_u32_le()? as usize;
        let main_children_sz = cursor.read_u32_le()? as usize;
        cursor.skip(main_content_sz)?;
        let children_bytes = cursor.read_slice(main_children_sz)?;

        let mut vox = Self {
            version,
            models: Vec::new(),
            palette: default_palette_255(),
            materials: BTreeMap::new(),
            scene_nodes: BTreeMap::new(),
        };

        let mut pending_size: Option<[u32; 3]> = None;
        let mut child_cursor = ByteCursor::new(children_bytes);

        while !child_cursor.is_eof() {
            let chunk_id = child_cursor.read_array4()?;
            let content_sz = child_cursor.read_u32_le()? as usize;
            let chunk_children_sz = child_cursor.read_u32_le()? as usize;
            let content = child_cursor.read_slice(content_sz)?;
            let _nested_children = child_cursor.read_slice(chunk_children_sz)?;

            match &chunk_id {
                b"SIZE" => {
                    let mut c = ByteCursor::new(content);
                    if content.len() < 12 {
                        return Err(VoxFormatError::MalformedChunk {
                            chunk_id: "SIZE".to_string(),
                            detail: "expected 12 bytes".to_string(),
                        });
                    }
                    let sx = c.read_u32_le()?;
                    let sy = c.read_u32_le()?;
                    let sz = c.read_u32_le()?;
                    pending_size = Some([sx, sy, sz]);
                }
                b"XYZI" => {
                    let size =
                        pending_size
                            .take()
                            .ok_or_else(|| VoxFormatError::MalformedChunk {
                                chunk_id: "XYZI".to_string(),
                                detail: "XYZI without preceding SIZE".to_string(),
                            })?;
                    let mut c = ByteCursor::new(content);
                    let num_voxels = c.read_u32_le()? as usize;
                    if c.remaining() < num_voxels * 4 {
                        return Err(VoxFormatError::MalformedChunk {
                            chunk_id: "XYZI".to_string(),
                            detail: "truncated voxel array".to_string(),
                        });
                    }
                    let mut voxels = Vec::with_capacity(num_voxels);
                    for _ in 0..num_voxels {
                        let [x, y, z, color_index] = c.read_array4()?;
                        if color_index != 0 {
                            voxels.push(VoxPoint {
                                x,
                                y,
                                z,
                                color_index,
                            });
                        }
                    }
                    vox.models.push(VoxModel { size, voxels });
                }
                b"RGBA" => {
                    if content.len() < 256 * 4 {
                        return Err(VoxFormatError::MalformedChunk {
                            chunk_id: "RGBA".to_string(),
                            detail: "expected 1024 bytes".to_string(),
                        });
                    }
                    for (i, slot) in vox.palette.iter_mut().enumerate() {
                        let p = i * 4;
                        *slot = [content[p], content[p + 1], content[p + 2], content[p + 3]];
                    }
                }
                b"MATL" => {
                    let mut c = ByteCursor::new(content);
                    let mat_id = c.read_u32_le()?;
                    let dict = read_vox_dict(&mut c, "MATL")?;
                    if (1..=255).contains(&mat_id) {
                        let mat = parse_matl_dict(&dict);
                        vox.materials.insert(mat_id as u8, mat);
                    }
                }
                b"nTRN" => {
                    let mut c = ByteCursor::new(content);
                    let node_id = c.read_u32_le()?;
                    let attrs = read_vox_dict(&mut c, "nTRN")?;
                    let child_node_id = c.read_u32_le()?;
                    let reserved_id = c.read_i32_le()?;
                    let layer_id = c.read_i32_le()?;
                    let num_frames = c.read_u32_le()?;
                    let mut frames = Vec::with_capacity(num_frames as usize);
                    for _ in 0..num_frames {
                        let fdict = read_vox_dict(&mut c, "nTRN.frame")?;
                        frames.push(parse_trn_frame_dict(fdict)?);
                    }
                    let name = attrs.get("_name").cloned();
                    vox.scene_nodes.insert(
                        node_id,
                        VoxSceneNode::Transform(VoxTransformNode {
                            node_id,
                            name,
                            attrs,
                            child_node_id,
                            reserved_id,
                            layer_id,
                            frames,
                        }),
                    );
                }
                b"nGRP" => {
                    let mut c = ByteCursor::new(content);
                    let node_id = c.read_u32_le()?;
                    let attrs = read_vox_dict(&mut c, "nGRP")?;
                    let num_children = c.read_u32_le()?;
                    let mut child_node_ids = Vec::with_capacity(num_children as usize);
                    for _ in 0..num_children {
                        child_node_ids.push(c.read_u32_le()?);
                    }
                    vox.scene_nodes.insert(
                        node_id,
                        VoxSceneNode::Group(VoxGroupNode {
                            node_id,
                            attrs,
                            child_node_ids,
                        }),
                    );
                }
                b"nSHP" => {
                    let mut c = ByteCursor::new(content);
                    let node_id = c.read_u32_le()?;
                    let attrs = read_vox_dict(&mut c, "nSHP")?;
                    let num_models = c.read_u32_le()?;
                    let mut models = Vec::with_capacity(num_models as usize);
                    for _ in 0..num_models {
                        let model_id = c.read_u32_le()?;
                        let mattrs = read_vox_dict(&mut c, "nSHP.model")?;
                        models.push(VoxShapeModelRef {
                            model_id,
                            attrs: mattrs,
                        });
                    }
                    vox.scene_nodes.insert(
                        node_id,
                        VoxSceneNode::Shape(VoxShapeNode {
                            node_id,
                            attrs,
                            models,
                        }),
                    );
                }
                _ => {
                    // Ignore auxiliary chunks (PACK, LAYR, rOBJ, rCAM, NOTE, IMAP)
                }
            }
        }

        if vox.models.is_empty() {
            return Err(VoxFormatError::NoModelsInFile);
        }

        Ok(vox)
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut children = Vec::new();

        for model in &self.models {
            let mut size_buf = Vec::with_capacity(12);
            size_buf.extend_from_slice(&model.size[0].to_le_bytes());
            size_buf.extend_from_slice(&model.size[1].to_le_bytes());
            size_buf.extend_from_slice(&model.size[2].to_le_bytes());
            write_chunk(&mut children, b"SIZE", &size_buf, &[]);

            let mut xyzi_buf = Vec::with_capacity(4 + model.voxels.len() * 4);
            xyzi_buf.extend_from_slice(&(model.voxels.len() as u32).to_le_bytes());
            for v in &model.voxels {
                xyzi_buf.push(v.x);
                xyzi_buf.push(v.y);
                xyzi_buf.push(v.z);
                xyzi_buf.push(v.color_index);
            }
            write_chunk(&mut children, b"XYZI", &xyzi_buf, &[]);
        }

        for node in self.scene_nodes.values() {
            match node {
                VoxSceneNode::Transform(t) => {
                    let mut buf = Vec::new();
                    buf.extend_from_slice(&t.node_id.to_le_bytes());
                    let mut attrs = t.attrs.clone();
                    if let Some(name) = &t.name {
                        attrs.insert("_name".to_string(), name.clone());
                    }
                    write_vox_dict(&mut buf, &attrs);
                    buf.extend_from_slice(&t.child_node_id.to_le_bytes());
                    buf.extend_from_slice(&t.reserved_id.to_le_bytes());
                    buf.extend_from_slice(&t.layer_id.to_le_bytes());
                    let frames: &[VoxTrnFrame] = if t.frames.is_empty() { &[] } else { &t.frames };
                    if frames.is_empty() {
                        buf.extend_from_slice(&1_u32.to_le_bytes());
                        write_vox_dict(&mut buf, &BTreeMap::new());
                    } else {
                        buf.extend_from_slice(&(frames.len() as u32).to_le_bytes());
                        for f in frames {
                            let mut fdict = f.extra_attrs.clone();
                            if f.translation != [0, 0, 0] {
                                fdict.insert(
                                    "_t".to_string(),
                                    format!(
                                        "{} {} {}",
                                        f.translation[0], f.translation[1], f.translation[2]
                                    ),
                                );
                            }
                            if f.rotation_byte != 4 {
                                fdict.insert("_r".to_string(), f.rotation_byte.to_string());
                            }
                            write_vox_dict(&mut buf, &fdict);
                        }
                    }
                    write_chunk(&mut children, b"nTRN", &buf, &[]);
                }
                VoxSceneNode::Group(g) => {
                    let mut buf = Vec::new();
                    buf.extend_from_slice(&g.node_id.to_le_bytes());
                    write_vox_dict(&mut buf, &g.attrs);
                    buf.extend_from_slice(&(g.child_node_ids.len() as u32).to_le_bytes());
                    for &cid in &g.child_node_ids {
                        buf.extend_from_slice(&cid.to_le_bytes());
                    }
                    write_chunk(&mut children, b"nGRP", &buf, &[]);
                }
                VoxSceneNode::Shape(s) => {
                    let mut buf = Vec::new();
                    buf.extend_from_slice(&s.node_id.to_le_bytes());
                    write_vox_dict(&mut buf, &s.attrs);
                    buf.extend_from_slice(&(s.models.len() as u32).to_le_bytes());
                    for m in &s.models {
                        buf.extend_from_slice(&m.model_id.to_le_bytes());
                        write_vox_dict(&mut buf, &m.attrs);
                    }
                    write_chunk(&mut children, b"nSHP", &buf, &[]);
                }
            }
        }

        let mut rgba_buf = Vec::with_capacity(256 * 4);
        for rgba in &self.palette {
            rgba_buf.extend_from_slice(rgba);
        }
        rgba_buf.extend_from_slice(&[0, 0, 0, 0]);
        write_chunk(&mut children, b"RGBA", &rgba_buf, &[]);

        for (&mat_id, mat) in &self.materials {
            let mut buf = Vec::new();
            buf.extend_from_slice(&(mat_id as u32).to_le_bytes());
            let mut dict = BTreeMap::new();
            dict.insert("_type".to_string(), mat.matl_type.as_str().to_string());
            dict.insert("_rough".to_string(), format_milli(mat.rough_milli));
            if mat.metal_milli > 0 || mat.matl_type == VoxMatlType::Metal {
                dict.insert("_metal".to_string(), format_milli(mat.metal_milli));
            }
            if mat.emit_milli > 0 || mat.matl_type == VoxMatlType::Emit {
                dict.insert("_emit".to_string(), format_milli(mat.emit_milli));
            }
            if mat.flux > 0 {
                dict.insert("_flux".to_string(), mat.flux.to_string());
            }
            write_vox_dict(&mut buf, &dict);
            write_chunk(&mut children, b"MATL", &buf, &[]);
        }

        let mut out = Vec::with_capacity(20 + children.len());
        out.extend_from_slice(&VOX_MAGIC);
        let ver = if self.scene_nodes.is_empty() && self.models.len() <= 1 {
            self.version
        } else {
            VOX_VERSION_200
        };
        out.extend_from_slice(&ver.to_le_bytes());
        write_chunk(&mut out, b"MAIN", &[], &children);
        out
    }

    /// Flattens the `.vox` scene graph (`nTRN -> nGRP -> nSHP` with `world_vox = R * (local_xyz - floor(size/2)) + _t`)
    /// OR falls back to legacy v150 single-model centering `(vx - sx/2, vy - sy/2, vz)`.
    pub fn flatten_scene_to_world_voxels(&self) -> Result<FlattenedVoxScene, VoxFormatError> {
        if self.models.is_empty() {
            return Err(VoxFormatError::NoModelsInFile);
        }

        let mut voxels = Vec::new();
        let mut branch_pivots_vox = BTreeMap::new();

        if self.scene_nodes.is_empty() {
            // Legacy v150 single-model fallback: `(vx - sx/2, vy - sy/2, vz)`
            let m = &self.models[0];
            let hx = (m.size[0] / 2) as i32;
            let hy = (m.size[1] / 2) as i32;
            for p in &m.voxels {
                voxels.push(WorldVoxel {
                    x: (p.x as i32) - hx,
                    y: (p.y as i32) - hy,
                    z: p.z as i32,
                    color_index: p.color_index,
                    branch_name: Some("hull".to_string()),
                });
            }
            return Ok(FlattenedVoxScene {
                voxels,
                branch_pivots_vox,
            });
        }

        let root_id = if self.scene_nodes.contains_key(&0) {
            0
        } else {
            let mut referenced = std::collections::BTreeSet::new();
            for node in self.scene_nodes.values() {
                match node {
                    VoxSceneNode::Transform(t) => {
                        referenced.insert(t.child_node_id);
                    }
                    VoxSceneNode::Group(g) => {
                        for &cid in &g.child_node_ids {
                            referenced.insert(cid);
                        }
                    }
                    VoxSceneNode::Shape(_) => {}
                }
            }
            self.scene_nodes
                .keys()
                .copied()
                .find(|id| !referenced.contains(id))
                .unwrap_or_else(|| *self.scene_nodes.keys().next().unwrap_or(&0))
        };

        let identity_rot = [[1, 0, 0], [0, 1, 0], [0, 0, 1]];
        self.traverse_scene_node(
            root_id,
            identity_rot,
            [0, 0, 0],
            None,
            &mut voxels,
            &mut branch_pivots_vox,
        )?;

        Ok(FlattenedVoxScene {
            voxels,
            branch_pivots_vox,
        })
    }

    fn traverse_scene_node(
        &self,
        node_id: u32,
        parent_rot: [[i32; 3]; 3],
        parent_trans: [i32; 3],
        current_branch: Option<String>,
        out_voxels: &mut Vec<WorldVoxel>,
        branch_pivots_vox: &mut BTreeMap<String, [i32; 3]>,
    ) -> Result<(), VoxFormatError> {
        let Some(node) = self.scene_nodes.get(&node_id) else {
            return Err(VoxFormatError::MalformedChunk {
                chunk_id: "SCENE".to_string(),
                detail: format!("missing scene node id {node_id}"),
            });
        };

        match node {
            VoxSceneNode::Transform(trn) => {
                let frame = trn.frames.first().cloned().unwrap_or_default();
                let local_rot = decode_rotation_matrix(frame.rotation_byte)?;
                let total_rot = mul_mat3_mat3(&parent_rot, &local_rot);
                let rotated_t = mul_mat3_vec3(&parent_rot, frame.translation);
                let total_trans = [
                    parent_trans[0] + rotated_t[0],
                    parent_trans[1] + rotated_t[1],
                    parent_trans[2] + rotated_t[2],
                ];
                let next_branch = trn.name.clone().or(current_branch);

                if let Some(bname) = &trn.name {
                    // Per SPEC.md §3.1: `pivot_vox == _t` on `nTRN -> nGRP` OR `(tx, ty, tz - floor(sz/2))` on direct `nTRN -> nSHP`
                    let pivot = match self.scene_nodes.get(&trn.child_node_id) {
                        Some(VoxSceneNode::Shape(shp)) => {
                            let sz_half = shp
                                .models
                                .first()
                                .and_then(|mr| self.models.get(mr.model_id as usize))
                                .map(|m| (m.size[2] / 2) as i32)
                                .unwrap_or(0);
                            [total_trans[0], total_trans[1], total_trans[2] - sz_half]
                        }
                        _ => total_trans,
                    };
                    branch_pivots_vox.insert(bname.clone(), pivot);
                }

                self.traverse_scene_node(
                    trn.child_node_id,
                    total_rot,
                    total_trans,
                    next_branch,
                    out_voxels,
                    branch_pivots_vox,
                )
            }
            VoxSceneNode::Group(grp) => {
                let grp_name = grp.attrs.get("_name").cloned();
                if let Some(bname) = &grp_name {
                    branch_pivots_vox
                        .entry(bname.clone())
                        .or_insert(parent_trans);
                }
                let next_branch = grp_name.or(current_branch);
                for &cid in &grp.child_node_ids {
                    self.traverse_scene_node(
                        cid,
                        parent_rot,
                        parent_trans,
                        next_branch.clone(),
                        out_voxels,
                        branch_pivots_vox,
                    )?;
                }
                Ok(())
            }
            VoxSceneNode::Shape(shp) => {
                let shape_branch = shp.attrs.get("_name").cloned().or(current_branch);
                if let Some(mref) = shp.models.first() {
                    let Some(model) = self.models.get(mref.model_id as usize) else {
                        return Err(VoxFormatError::MalformedChunk {
                            chunk_id: "nSHP".to_string(),
                            detail: format!("model_id {} out of range", mref.model_id),
                        });
                    };
                    if let Some(bname) = &shape_branch {
                        branch_pivots_vox.entry(bname.clone()).or_insert_with(|| {
                            [
                                parent_trans[0],
                                parent_trans[1],
                                parent_trans[2] - ((model.size[2] / 2) as i32),
                            ]
                        });
                    }
                    let hx = (model.size[0] / 2) as i32;
                    let hy = (model.size[1] / 2) as i32;
                    let hz = (model.size[2] / 2) as i32;
                    for v in &model.voxels {
                        let local = [(v.x as i32) - hx, (v.y as i32) - hy, (v.z as i32) - hz];
                        let rot = mul_mat3_vec3(&parent_rot, local);
                        out_voxels.push(WorldVoxel {
                            x: rot[0] + parent_trans[0],
                            y: rot[1] + parent_trans[1],
                            z: rot[2] + parent_trans[2],
                            color_index: v.color_index,
                            branch_name: shape_branch.clone(),
                        });
                    }
                }
                Ok(())
            }
        }
    }
}

struct ByteCursor<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> ByteCursor<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }

    fn is_eof(&self) -> bool {
        self.pos >= self.data.len()
    }

    fn remaining(&self) -> usize {
        self.data.len().saturating_sub(self.pos)
    }

    fn skip(&mut self, n: usize) -> Result<(), VoxFormatError> {
        if self.pos + n > self.data.len() {
            return Err(VoxFormatError::UnexpectedEof);
        }
        self.pos += n;
        Ok(())
    }

    fn read_slice(&mut self, n: usize) -> Result<&'a [u8], VoxFormatError> {
        if self.pos + n > self.data.len() {
            return Err(VoxFormatError::UnexpectedEof);
        }
        let s = &self.data[self.pos..self.pos + n];
        self.pos += n;
        Ok(s)
    }

    fn read_array4(&mut self) -> Result<[u8; 4], VoxFormatError> {
        let s = self.read_slice(4)?;
        Ok([s[0], s[1], s[2], s[3]])
    }

    fn read_u32_le(&mut self) -> Result<u32, VoxFormatError> {
        Ok(u32::from_le_bytes(self.read_array4()?))
    }

    fn read_i32_le(&mut self) -> Result<i32, VoxFormatError> {
        Ok(i32::from_le_bytes(self.read_array4()?))
    }
}

fn read_vox_string(c: &mut ByteCursor<'_>, ctx: &str) -> Result<String, VoxFormatError> {
    let len = c.read_u32_le()? as usize;
    let raw = c.read_slice(len)?;
    String::from_utf8(raw.to_vec()).map_err(|e| VoxFormatError::MalformedChunk {
        chunk_id: ctx.to_string(),
        detail: format!("invalid UTF-8 string: {e}"),
    })
}

fn read_vox_dict(
    c: &mut ByteCursor<'_>,
    ctx: &str,
) -> Result<BTreeMap<String, String>, VoxFormatError> {
    let count = c.read_u32_le()?;
    let mut map = BTreeMap::new();
    for _ in 0..count {
        let k = read_vox_string(c, ctx)?;
        let v = read_vox_string(c, ctx)?;
        map.insert(k, v);
    }
    Ok(map)
}

fn write_vox_string(out: &mut Vec<u8>, s: &str) {
    let bytes = s.as_bytes();
    out.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
    out.extend_from_slice(bytes);
}

fn write_vox_dict(out: &mut Vec<u8>, dict: &BTreeMap<String, String>) {
    out.extend_from_slice(&(dict.len() as u32).to_le_bytes());
    for (k, v) in dict {
        write_vox_string(out, k);
        write_vox_string(out, v);
    }
}

fn write_chunk(out: &mut Vec<u8>, id: &[u8; 4], content: &[u8], children: &[u8]) {
    out.extend_from_slice(id);
    out.extend_from_slice(&(content.len() as u32).to_le_bytes());
    out.extend_from_slice(&(children.len() as u32).to_le_bytes());
    out.extend_from_slice(content);
    out.extend_from_slice(children);
}

fn parse_trn_frame_dict(mut dict: BTreeMap<String, String>) -> Result<VoxTrnFrame, VoxFormatError> {
    let mut translation = [0_i32; 3];
    if let Some(t_str) = dict.remove("_t") {
        let parts: Vec<&str> = t_str.split_whitespace().collect();
        if parts.len() != 3 {
            return Err(VoxFormatError::MalformedChunk {
                chunk_id: "nTRN".to_string(),
                detail: format!("invalid _t '{t_str}'"),
            });
        }
        for (i, p) in parts.iter().enumerate() {
            translation[i] = p
                .parse::<i32>()
                .map_err(|_| VoxFormatError::MalformedChunk {
                    chunk_id: "nTRN".to_string(),
                    detail: format!("non-integer _t component '{p}'"),
                })?;
        }
    }

    let rotation_byte = if let Some(r_str) = dict.remove("_r") {
        let r = r_str
            .trim()
            .parse::<u8>()
            .map_err(|_| VoxFormatError::MalformedChunk {
                chunk_id: "nTRN".to_string(),
                detail: format!("invalid _r byte '{r_str}'"),
            })?;
        let _ = decode_rotation_matrix(r)?;
        r
    } else {
        4
    };

    Ok(VoxTrnFrame {
        translation,
        rotation_byte,
        extra_attrs: dict,
    })
}

fn parse_matl_dict(dict: &BTreeMap<String, String>) -> VoxMaterial {
    let matl_type = dict
        .get("_type")
        .map(|s| VoxMatlType::from_vox_str(s))
        .unwrap_or(VoxMatlType::Diffuse);
    let rough_milli = dict
        .get("_rough")
        .and_then(|s| parse_decimal_milli(s))
        .unwrap_or(820);
    let metal_milli = dict
        .get("_metal")
        .and_then(|s| parse_decimal_milli(s))
        .unwrap_or(if matl_type == VoxMatlType::Metal {
            850
        } else {
            0
        });
    let emit_milli = dict
        .get("_emit")
        .and_then(|s| parse_decimal_milli(s))
        .unwrap_or(if matl_type == VoxMatlType::Emit {
            1000
        } else {
            0
        });
    let flux = dict
        .get("_flux")
        .and_then(|s| parse_flux_u8(s))
        .unwrap_or(if matl_type == VoxMatlType::Emit { 2 } else { 0 });
    VoxMaterial {
        matl_type,
        rough_milli,
        metal_milli,
        emit_milli,
        flux,
    }
}

fn parse_flux_u8(s: &str) -> Option<u8> {
    let trimmed = s.trim().trim_start_matches('+');
    if let Some((whole, frac)) = trimmed.split_once('.') {
        if !frac.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let mut w = if whole.is_empty() {
            0_u32
        } else {
            whole.parse::<u32>().ok()?
        };
        if frac.as_bytes().first().copied().is_some_and(|b| b >= b'5') {
            w = w.saturating_add(1);
        }
        Some(w.min(u8::MAX as u32) as u8)
    } else {
        trimmed.parse::<u8>().ok()
    }
}

fn parse_decimal_milli(s: &str) -> Option<u16> {
    let trimmed = s.trim().trim_start_matches('+');
    if let Some((whole, frac)) = trimmed.split_once('.') {
        if !frac.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        let w = if whole.is_empty() {
            0_u32
        } else {
            whole.parse::<u32>().ok()?
        };
        let mut f_val = 0_u32;
        let mut scale = 100_u32;
        for b in frac.bytes().take(3) {
            f_val += ((b - b'0') as u32) * scale;
            scale /= 10;
        }
        Some((w * 1000 + f_val).min(u16::MAX as u32) as u16)
    } else {
        let w = trimmed.parse::<u32>().ok()?;
        if w > 1 && w <= 1000 {
            Some(w as u16)
        } else {
            Some((w * 1000).min(u16::MAX as u32) as u16)
        }
    }
}

fn format_milli(m: u16) -> String {
    let whole = m / 1000;
    let frac = m % 1000;
    format!("{whole}.{frac:03}")
}

//! Peek 3D model viewer: pure-Rust parser & studio-lit z-buffered software rasterizer
//! for OBJ, STL (binary & ASCII), PLY (ASCII), OFF, GLB (embedded POSITION buffer),
//! plus metadata inspection for GLTF, FBX, 3MF, and DAE.
//!
//! Controls: Arrow keys to orbit, `W` to toggle wireframe, `R` to reset camera.

use std::sync::Arc;

use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::*;

use crate::look::viewer::{Prepared, Probe, ThemeChoice, Viewer};

pub const EXTENSIONS: &[&str] = &["obj", "stl", "ply", "off", "glb", "gltf", "fbx", "3mf", "dae"];

const W: usize = 680;
const H: usize = 460;
const MAX_TRIS: usize = 120_000;

#[derive(Clone, Copy, Debug)]
struct Vec3(f32, f32, f32);

impl Vec3 {
    fn sub(self, o: Self) -> Self { Self(self.0 - o.0, self.1 - o.1, self.2 - o.2) }
    fn cross(self, o: Self) -> Self {
        Self(
            self.1 * o.2 - self.2 * o.1,
            self.2 * o.0 - self.0 * o.2,
            self.0 * o.1 - self.1 * o.0,
        )
    }
    fn dot(self, o: Self) -> f32 { self.0 * o.0 + self.1 * o.1 + self.2 * o.2 }
    fn norm(self) -> Self {
        let l = (self.0 * self.0 + self.1 * self.1 + self.2 * self.2).sqrt();
        if l > 1e-7 { Self(self.0 / l, self.1 / l, self.2 / l) } else { Self(0.0, 1.0, 0.0) }
    }
}

#[derive(Clone)]
struct Mesh {
    verts: Vec<Vec3>,
    tris: Vec<[usize; 3]>,
    format: String,
    dims: (f32, f32, f32),
    note: Option<String>,
}

fn normalize_mesh(mut verts: Vec<Vec3>, tris: Vec<[usize; 3]>, format: &str, note: Option<String>) -> Mesh {
    if verts.is_empty() {
        return Mesh { verts, tris, format: format.into(), dims: (0.0, 0.0, 0.0), note };
    }
    let (mut min, mut max) = (verts[0], verts[0]);
    for &v in &verts {
        min.0 = min.0.min(v.0); min.1 = min.1.min(v.1); min.2 = min.2.min(v.2);
        max.0 = max.0.max(v.0); max.1 = max.1.max(v.1); max.2 = max.2.max(v.2);
    }
    let dx = max.0 - min.0;
    let dy = max.1 - min.1;
    let dz = max.2 - min.2;
    let cx = (min.0 + max.0) * 0.5;
    let cy = (min.1 + max.1) * 0.5;
    let cz = (min.2 + max.2) * 0.5;
    let scale = 1.85 / dx.max(dy).max(dz).max(1e-6);
    for v in &mut verts {
        v.0 = (v.0 - cx) * scale;
        v.1 = (v.1 - cy) * scale;
        v.2 = (v.2 - cz) * scale;
    }
    Mesh { verts, tris, format: format.into(), dims: (dx, dy, dz), note }
}

fn parse_obj(bytes: &[u8]) -> Mesh {
    let text = String::from_utf8_lossy(bytes);
    let mut verts = Vec::new();
    let mut tris = Vec::new();
    for line in text.lines() {
        let l = line.trim();
        if let Some(rest) = l.strip_prefix("v ") {
            let mut it = rest.split_whitespace().filter_map(|s| s.parse::<f32>().ok());
            if let (Some(x), Some(y), Some(z)) = (it.next(), it.next(), it.next()) {
                verts.push(Vec3(x, y, z));
            }
        } else if let Some(rest) = l.strip_prefix("f ") {
            let mut idx = Vec::new();
            for tok in rest.split_whitespace() {
                let first = tok.split('/').next().unwrap_or("");
                if let Ok(i) = first.parse::<isize>() {
                    let resolved = if i < 0 { verts.len() as isize + i } else { i - 1 };
                    if resolved >= 0 && (resolved as usize) < verts.len() {
                        idx.push(resolved as usize);
                    }
                }
            }
            for k in 1..idx.len().saturating_sub(1) {
                if tris.len() < MAX_TRIS {
                    tris.push([idx[0], idx[k], idx[k + 1]]);
                }
            }
        }
    }
    normalize_mesh(verts, tris, "OBJ", None)
}

fn parse_stl(bytes: &[u8]) -> Mesh {
    // Binary STL: 80-byte header + u32 triangle count + 50 bytes per triangle.
    if bytes.len() >= 84 {
        let count = u32::from_le_bytes([bytes[80], bytes[81], bytes[82], bytes[83]]) as usize;
        if count > 0 && 84 + count.saturating_mul(50) == bytes.len() {
            let take = count.min(MAX_TRIS);
            let mut verts = Vec::with_capacity(take * 3);
            let mut tris = Vec::with_capacity(take);
            for i in 0..take {
                let off = 84 + i * 50 + 12; // skip normal
                let mut f = |o: usize| f32::from_le_bytes([bytes[o], bytes[o + 1], bytes[o + 2], bytes[o + 3]]);
                let base = verts.len();
                verts.push(Vec3(f(off), f(off + 4), f(off + 8)));
                verts.push(Vec3(f(off + 12), f(off + 16), f(off + 20)));
                verts.push(Vec3(f(off + 24), f(off + 28), f(off + 32)));
                tris.push([base, base + 1, base + 2]);
            }
            return normalize_mesh(verts, tris, "STL (Binary)", None);
        }
    }
    // ASCII STL fallback
    let text = String::from_utf8_lossy(bytes);
    let mut verts = Vec::new();
    let mut tris = Vec::new();
    for line in text.lines() {
        let l = line.trim();
        if let Some(rest) = l.strip_prefix("vertex ") {
            let mut it = rest.split_whitespace().filter_map(|s| s.parse::<f32>().ok());
            if let (Some(x), Some(y), Some(z)) = (it.next(), it.next(), it.next()) {
                verts.push(Vec3(x, y, z));
                if verts.len() % 3 == 0 && tris.len() < MAX_TRIS {
                    let n = verts.len();
                    tris.push([n - 3, n - 2, n - 1]);
                }
            }
        }
    }
    normalize_mesh(verts, tris, "STL (ASCII)", None)
}

fn parse_ply(bytes: &[u8]) -> Mesh {
    let text = String::from_utf8_lossy(bytes);
    let mut v_count = 0usize;
    let mut f_count = 0usize;
    let mut ascii = false;
    let mut lines = text.lines();
    for line in &mut lines {
        let l = line.trim();
        if l.starts_with("format ascii") { ascii = true; }
        else if let Some(r) = l.strip_prefix("element vertex ") { v_count = r.parse().unwrap_or(0); }
        else if let Some(r) = l.strip_prefix("element face ") { f_count = r.parse().unwrap_or(0); }
        else if l == "end_header" { break; }
    }
    if !ascii {
        return Mesh {
            verts: vec![],
            tris: vec![],
            format: "PLY (Binary)".into(),
            dims: (0.0, 0.0, 0.0),
            note: Some(format!("{v_count} köşe · {f_count} yüzey")),
        };
    }
    let mut verts = Vec::with_capacity(v_count.min(MAX_TRIS));
    let mut tris = Vec::new();
    for line in (&mut lines).take(v_count) {
        let mut it = line.split_whitespace().filter_map(|s| s.parse::<f32>().ok());
        if let (Some(x), Some(y), Some(z)) = (it.next(), it.next(), it.next()) {
            verts.push(Vec3(x, y, z));
        }
    }
    for line in lines.take(f_count) {
        let mut it = line.split_whitespace().filter_map(|s| s.parse::<usize>().ok());
        let n = it.next().unwrap_or(0);
        let idx: Vec<usize> = it.take(n).filter(|&i| i < verts.len()).collect();
        for k in 1..idx.len().saturating_sub(1) {
            if tris.len() < MAX_TRIS {
                tris.push([idx[0], idx[k], idx[k + 1]]);
            }
        }
    }
    normalize_mesh(verts, tris, "PLY", None)
}

fn parse_off(bytes: &[u8]) -> Mesh {
    let text = String::from_utf8_lossy(bytes);
    let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#'));
    let Some(first) = lines.next() else { return normalize_mesh(vec![], vec![], "OFF", None); };
    let header = first.strip_prefix("OFF").map(str::trim).filter(|s| !s.is_empty()).or_else(|| lines.next()).unwrap_or("");
    let mut h = header.split_whitespace().filter_map(|s| s.parse::<usize>().ok());
    let vc = h.next().unwrap_or(0);
    let fc = h.next().unwrap_or(0);
    let mut verts = Vec::with_capacity(vc.min(MAX_TRIS));
    let mut tris = Vec::new();
    for line in (&mut lines).take(vc) {
        let mut it = line.split_whitespace().filter_map(|s| s.parse::<f32>().ok());
        if let (Some(x), Some(y), Some(z)) = (it.next(), it.next(), it.next()) {
            verts.push(Vec3(x, y, z));
        }
    }
    for line in lines.take(fc) {
        let mut it = line.split_whitespace().filter_map(|s| s.parse::<usize>().ok());
        let n = it.next().unwrap_or(0);
        let idx: Vec<usize> = it.take(n).filter(|&i| i < verts.len()).collect();
        for k in 1..idx.len().saturating_sub(1) {
            if tris.len() < MAX_TRIS { tris.push([idx[0], idx[k], idx[k + 1]]); }
        }
    }
    normalize_mesh(verts, tris, "OFF", None)
}

fn parse_glb(bytes: &[u8]) -> Mesh {
    // GLB header: magic "glTF" (4), version (4), length (4), then chunks [len(4), type(4), data].
    if bytes.len() < 20 || &bytes[0..4] != b"glTF" {
        return Mesh { verts: vec![], tris: vec![], format: "GLB".into(), dims: (0.0, 0.0, 0.0), note: Some("Geçersiz GLB başlığı".into()) };
    }
    let jlen = u32::from_le_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]) as usize;
    let jend = (20 + jlen).min(bytes.len());
    let json_val: serde_json::Value = serde_json::from_slice(&bytes[20..jend]).unwrap_or_default();
    let bin = if jend + 8 <= bytes.len() && &bytes[jend + 4..jend + 8] == b"BIN\0" {
        let blen = u32::from_le_bytes([bytes[jend], bytes[jend + 1], bytes[jend + 2], bytes[jend + 3]]) as usize;
        &bytes[jend + 8..(jend + 8 + blen).min(bytes.len())]
    } else {
        &[][..]
    };

    let mut verts = Vec::new();
    let mut tris = Vec::new();
    let accessors = json_val["accessors"].as_array();
    let views = json_val["bufferViews"].as_array();
    if let (Some(meshes), Some(accs), Some(bvs)) = (json_val["meshes"].as_array(), accessors, views) {
        for m in meshes {
            let Some(prims) = m["primitives"].as_array() else { continue };
            for p in prims {
                let Some(pos_i) = p["attributes"]["POSITION"].as_u64().map(|v| v as usize) else { continue };
                let Some(acc) = accs.get(pos_i) else { continue };
                if acc["componentType"].as_u64() != Some(5126) || acc["type"].as_str() != Some("VEC3") { continue; }
                let count = acc["count"].as_u64().unwrap_or(0) as usize;
                let bv_i = acc["bufferView"].as_u64().unwrap_or(0) as usize;
                let Some(bv) = bvs.get(bv_i) else { continue };
                let off = bv["byteOffset"].as_u64().unwrap_or(0) as usize + acc["byteOffset"].as_u64().unwrap_or(0) as usize;
                let stride = bv["byteStride"].as_u64().unwrap_or(12) as usize;
                if stride < 12 { continue; }
                let base = verts.len();
                for i in 0..count {
                    let o = off + i * stride;
                    if o + 12 > bin.len() { break; }
                    let f = |k: usize| f32::from_le_bytes([bin[k], bin[k + 1], bin[k + 2], bin[k + 3]]);
                    verts.push(Vec3(f(o), f(o + 4), f(o + 8)));
                }
                let added = verts.len() - base;
                if let Some(ind_i) = p["indices"].as_u64().map(|v| v as usize) {
                    if let Some(iacc) = accs.get(ind_i) {
                        let icount = iacc["count"].as_u64().unwrap_or(0) as usize;
                        let ict = iacc["componentType"].as_u64().unwrap_or(0);
                        let ibv_i = iacc["bufferView"].as_u64().unwrap_or(0) as usize;
                        if let Some(ibv) = bvs.get(ibv_i) {
                            let ioff = ibv["byteOffset"].as_u64().unwrap_or(0) as usize + iacc["byteOffset"].as_u64().unwrap_or(0) as usize;
                            let read_idx = |k: usize| -> Option<usize> {
                                match ict {
                                    5123 if ioff + k * 2 + 2 <= bin.len() => Some(u16::from_le_bytes([bin[ioff + k * 2], bin[ioff + k * 2 + 1]]) as usize),
                                    5125 if ioff + k * 4 + 4 <= bin.len() => Some(u32::from_le_bytes([bin[ioff + k * 4], bin[ioff + k * 4 + 1], bin[ioff + k * 4 + 2], bin[ioff + k * 4 + 3]]) as usize),
                                    5121 if ioff + k < bin.len() => Some(bin[ioff + k] as usize),
                                    _ => None,
                                }
                            };
                            for k in (0..icount).step_by(3) {
                                if tris.len() >= MAX_TRIS { break; }
                                if let (Some(a), Some(b), Some(c)) = (read_idx(k), read_idx(k + 1), read_idx(k + 2)) {
                                    if a < added && b < added && c < added {
                                        tris.push([base + a, base + b, base + c]);
                                    }
                                }
                            }
                        }
                    }
                } else {
                    for k in (0..added).step_by(3) {
                        if k + 2 < added && tris.len() < MAX_TRIS {
                            tris.push([base + k, base + k + 1, base + k + 2]);
                        }
                    }
                }
            }
        }
    }
    let mesh_n = json_val["meshes"].as_array().map_or(0, Vec::len);
    let mat_n = json_val["materials"].as_array().map_or(0, Vec::len);
    let note = if tris.is_empty() { Some(format!("glTF 2.0 · {mesh_n} mesh · {mat_n} materyal")) } else { None };
    normalize_mesh(verts, tris, "GLB (glTF 2.0)", note)
}

fn load_mesh(f: &Probe) -> Mesh {
    let bytes = std::fs::read(&f.path).unwrap_or_default();
    match f.ext.as_str() {
        "obj" => parse_obj(&bytes),
        "stl" => parse_stl(&bytes),
        "ply" => parse_ply(&bytes),
        "off" => parse_off(&bytes),
        "glb" => parse_glb(&bytes),
        "gltf" => {
            let v: serde_json::Value = serde_json::from_slice(&bytes).unwrap_or_default();
            let mn = v["meshes"].as_array().map_or(0, Vec::len);
            let nn = v["nodes"].as_array().map_or(0, Vec::len);
            let mat = v["materials"].as_array().map_or(0, Vec::len);
            Mesh { verts: vec![], tris: vec![], format: "GLTF 2.0".into(), dims: (0.0, 0.0, 0.0), note: Some(format!("{mn} mesh · {nn} düğüm · {mat} materyal")) }
        }
        other => Mesh {
            verts: vec![],
            tris: vec![],
            format: other.to_ascii_uppercase(),
            dims: (0.0, 0.0, 0.0),
            note: Some(format!("3B Sahne · {:.1} KB", bytes.len() as f64 / 1024.0)),
        },
    }
}

fn rasterize(mesh: &Mesh, yaw: f32, pitch: f32, wireframe: bool, light_bg: bool) -> Arc<RenderImage> {
    let mut bgra = vec![0u8; W * H * 4];
    let mut zbuf = vec![f32::NEG_INFINITY; W * H];

    // Subtle studio gradient background (BGRA order for GPUI RenderImage on Windows).
    for y in 0..H {
        let t = y as f32 / H as f32;
        let (r, g, b) = if light_bg {
            (239.0 - t * 14.0, 232.0 - t * 14.0, 218.0 - t * 14.0)
        } else {
            (24.0 - t * 10.0, 21.0 - t * 9.0, 23.0 - t * 10.0)
        };
        for x in 0..W {
            let i = (y * W + x) * 4;
            bgra[i] = b as u8;
            bgra[i + 1] = g as u8;
            bgra[i + 2] = r as u8;
            bgra[i + 3] = 255;
        }
    }

    let (cy, sy) = (yaw.cos(), yaw.sin());
    let (cp, sp) = (pitch.cos(), pitch.sin());
    let rot = |v: Vec3| -> Vec3 {
        let x1 = v.0 * cy + v.2 * sy;
        let z1 = -v.0 * sy + v.2 * cy;
        let y2 = v.1 * cp - z1 * sp;
        let z2 = v.1 * sp + z1 * cp;
        Vec3(x1, y2, z2)
    };
    let proj = |v: Vec3| -> (f32, f32, f32) {
        let fov = 3.2;
        let dist = 4.2;
        let z = (dist - v.2).max(0.25);
        let s = (H as f32 * 0.42) * fov / z;
        (W as f32 * 0.5 + v.0 * s, H as f32 * 0.5 - v.1 * s, v.2)
    };

    let l_key = Vec3(0.55, 0.72, 0.42).norm();
    let l_rim = Vec3(-0.6, 0.25, -0.75).norm();

    fn draw_line(bgra: &mut [u8], x0: f32, y0: f32, x1: f32, y1: f32, col: [u8; 3]) {
        let steps = (x1 - x0).abs().max((y1 - y0).abs()).min(1200.0) as i32;
        if steps <= 0 { return; }
        for s in 0..=steps {
            let t = s as f32 / steps as f32;
            let x = (x0 + (x1 - x0) * t) as i32;
            let y = (y0 + (y1 - y0) * t) as i32;
            if x >= 0 && x < W as i32 && y >= 0 && y < H as i32 {
                let i = (y as usize * W + x as usize) * 4;
                bgra[i] = col[2]; bgra[i + 1] = col[1]; bgra[i + 2] = col[0]; bgra[i + 3] = 255;
            }
        }
    }

    let step = if mesh.tris.len() > 60_000 { 2 } else { 1 };
    for tri in mesh.tris.iter().step_by(step) {
        let a = rot(mesh.verts[tri[0]]);
        let b = rot(mesh.verts[tri[1]]);
        let c = rot(mesh.verts[tri[2]]);
        let n = b.sub(a).cross(c.sub(a)).norm();
        let pa = proj(a);
        let pb = proj(b);
        let pc = proj(c);

        if wireframe {
            let col = if light_bg { [145, 58, 42] } else { [229, 95, 98] };
            draw_line(&mut bgra, pa.0, pa.1, pb.0, pb.1, col);
            draw_line(&mut bgra, pb.0, pb.1, pc.0, pc.1, col);
            draw_line(&mut bgra, pc.0, pc.1, pa.0, pa.1, col);
            continue;
        }

        let min_x = pa.0.min(pb.0).min(pc.0).floor().max(0.0) as usize;
        let max_x = pa.0.max(pb.0).max(pc.0).ceil().min((W - 1) as f32) as usize;
        let min_y = pa.1.min(pb.1).min(pc.1).floor().max(0.0) as usize;
        let max_y = pa.1.max(pb.1).max(pc.1).ceil().min((H - 1) as f32) as usize;
        if min_x > max_x || min_y > max_y { continue; }

        let area = (pb.0 - pa.0) * (pc.1 - pa.1) - (pb.1 - pa.1) * (pc.0 - pa.0);
        if area.abs() < 1e-4 { continue; }

        let ndl = n.dot(l_key).abs();
        let rim = n.dot(l_rim).max(0.0).powf(2.0);
        let shade = (0.22 + 0.68 * ndl + 0.22 * rim).clamp(0.0, 1.0);
        let (cr, cg, cb) = if light_bg {
            ((65.0 + 145.0 * shade) as u8, (56.0 + 132.0 * shade) as u8, (52.0 + 122.0 * shade) as u8)
        } else {
            ((54.0 + 188.0 * shade) as u8, (50.0 + 178.0 * shade) as u8, (54.0 + 180.0 * shade) as u8)
        };

        for y in min_y..=max_y {
            let py = y as f32 + 0.5;
            for x in min_x..=max_x {
                let px = x as f32 + 0.5;
                let w0 = ((pb.0 - px) * (pc.1 - py) - (pb.1 - py) * (pc.0 - px)) / area;
                let w1 = ((pc.0 - px) * (pa.1 - py) - (pc.1 - py) * (pa.0 - px)) / area;
                let w2 = 1.0 - w0 - w1;
                if w0 >= 0.0 && w1 >= 0.0 && w2 >= 0.0 {
                    let z = w0 * pa.2 + w1 * pb.2 + w2 * pc.2;
                    let idx = y * W + x;
                    if z > zbuf[idx] {
                        zbuf[idx] = z;
                        let i = idx * 4;
                        bgra[i] = cb; bgra[i + 1] = cg; bgra[i + 2] = cr; bgra[i + 3] = 255;
                    }
                }
            }
        }
    }

    let img = image::RgbaImage::from_raw(W as u32, H as u32, bgra).expect("model3d image");
    Arc::new(RenderImage::new(vec![image::Frame::new(img)]))
}

pub struct Model3dViewer {
    mesh: Option<Mesh>,
    frame: Option<Arc<RenderImage>>,
    yaw: f32,
    pitch: f32,
    wireframe: bool,
    light: bool,
}

impl Default for Model3dViewer {
    fn default() -> Self {
        Self { mesh: None, frame: None, yaw: 0.65, pitch: 0.38, wireframe: false, light: false }
    }
}

impl Model3dViewer {
    fn rerender(&mut self) {
        if let Some(m) = &self.mesh {
            if !m.tris.is_empty() {
                self.frame = Some(rasterize(m, self.yaw, self.pitch, self.wireframe, self.light));
            }
        }
    }
}

impl Viewer for Model3dViewer {
    fn name(&self) -> &'static str { "model3d" }
    fn priority(&self) -> i32 { 2 }
    fn can_handle(&self, f: &Probe) -> bool {
        f.is_file() && EXTENSIONS.contains(&f.ext.as_str())
    }
    fn prepare(&mut self, f: &Probe, _cx: &mut App) -> Prepared {
        let m = load_mesh(f);
        let title = if m.tris.is_empty() {
            format!("{} · {}", m.format, super::file_name(&f.path))
        } else {
            format!("{} ({} △) · {}", m.format, m.tris.len(), super::file_name(&f.path))
        };
        self.yaw = 0.65;
        self.pitch = 0.38;
        self.wireframe = false;
        self.light = false;
        self.frame = if m.tris.is_empty() { None } else { Some(rasterize(&m, self.yaw, self.pitch, false, false)) };
        self.mesh = Some(m);
        let mut p = Prepared::new((W as f32, H as f32 + 44.0), title);
        p.theme = Some(ThemeChoice::Dark);
        p.overlay_titlebar = false;
        p
    }
    fn render(&mut self, _window: &mut Window, _cx: &mut App) -> AnyElement {
        let Some(m) = &self.mesh else {
            return div().into_any_element();
        };
        let meta = if let Some(n) = &m.note {
            format!("{} · {n}", m.format)
        } else {
            format!(
                "{} · {} köşe · {} üçgen · {:.1}×{:.1}×{:.1}   [Oklar: döndür · W: tel kafes · R: sıfırla]",
                m.format, m.verts.len(), m.tris.len(), m.dims.0, m.dims.1, m.dims.2
            )
        };
        let body = if let Some(img) = &self.frame {
            gpui_kit::img(img.clone()).w_full().flex_1().object_fit(ObjectFit::Contain).into_any_element()
        } else {
            v_flex()
                .flex_1()
                .items_center()
                .justify_center()
                .gap(px(8.0))
                .child(div().text_size(px(28.0)).font_weight(FontWeight::SEMIBOLD).text_color(rgb(0xE5383B)).child(m.format.clone()))
                .child(div().text_size(px(13.0)).text_color(rgb(0xC8C0BA)).child(m.note.clone().unwrap_or_default()))
                .into_any_element()
        };
        v_flex()
            .size_full()
            .bg(rgb(0x141113))
            .child(body)
            .child(
                h_flex()
                    .h(px(40.0))
                    .px(px(14.0))
                    .items_center()
                    .justify_between()
                    .bg(rgb(0x1B1719))
                    .border_t_1()
                    .border_color(rgba(0xFFFFFF18))
                    .child(div().text_size(px(12.0)).text_color(rgb(0xCFC7C2)).child(meta)),
            )
            .into_any_element()
    }
    fn on_key(&mut self, key: &str, _mods: &Modifiers, window: &mut Window, _cx: &mut App) -> bool {
        let changed = match key {
            "left" => { self.yaw -= 0.24; true }
            "right" => { self.yaw += 0.24; true }
            "up" => { self.pitch = (self.pitch + 0.20).clamp(-1.4, 1.4); true }
            "down" => { self.pitch = (self.pitch - 0.20).clamp(-1.4, 1.4); true }
            "w" | "W" => { self.wireframe = !self.wireframe; true }
            "r" | "R" => { self.yaw = 0.65; self.pitch = 0.38; self.wireframe = false; true }
            _ => false,
        };
        if changed {
            self.rerender();
            window.refresh();
        }
        changed
    }
    fn cleanup(&mut self) {
        self.mesh = None;
        self.frame = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_obj_cube_and_ascii_stl() {
        let obj = b"v 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nf 1 2 3 4\n";
        let m = parse_obj(obj);
        assert_eq!(m.verts.len(), 4);
        assert_eq!(m.tris.len(), 2);

        let stl = b"solid tri\nfacet normal 0 0 1\nouter loop\nvertex 0 0 0\nvertex 1 0 0\nvertex 0 1 0\nendloop\nendfacet\nendsolid tri\n";
        let s = parse_stl(stl);
        assert_eq!(s.verts.len(), 3);
        assert_eq!(s.tris.len(), 1);
    }
}

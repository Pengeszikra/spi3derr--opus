// The 3D view in software: a perspective camera, faces clipped at the near plane, a depth buffer, one colour a face
// with a key light from the upper left of the eye, glass and see-through objects blended over, a dark outline at the
// silhouette and at folds (the terminal's stand-in for the GPU's light play), and a sky drawn as points. The picture is
// drawn `ss` times finer and averaged down, then shown two pixels a character cell (▀: upper pixel on the lower).
use crate::math::*;
use crate::scene::{Material, Scene, SkyPoint};
use std::collections::HashMap;

pub const GROUND: [u8; 3] = [17, 17, 15];

#[derive(Clone, Copy, Debug)]
pub struct Camera {
    pub eye: V3,
    pub f: V3,
    pub r: V3,
    pub u: V3,
    /// pixels per unit at depth 1
    pub k: f64,
    pub cx: f64,
    pub cy: f64,
    pub near: f64,
}

impl Camera {
    /// `fov`: across the shorter side of a `w` × `h` picture
    pub fn new(eye: V3, yaw: f64, pitch: f64, fov: f64, w: usize, h: usize, near: f64) -> Camera {
        let f = forward(yaw, pitch);
        let r = norm(cross(f, [0.0, 1.0, 0.0]));
        let r = if len(r) < 0.5 { [yaw.cos(), 0.0, yaw.sin()] } else { r };
        let u = cross(r, f);
        let size = w.min(h) as f64;
        Camera { eye, f, r, u, k: size / 2.0 / (fov / 2.0).tan(), cx: w as f64 / 2.0, cy: h as f64 / 2.0, near }
    }
    pub fn to_view(&self, p: V3) -> V3 {
        let d = sub(p, self.eye);
        [dot(d, self.r), dot(d, self.u), dot(d, self.f)]
    }
    /// world -> (x, y, depth) in pixels (y down)
    pub fn project(&self, p: V3) -> (f64, f64, f64) {
        let v = self.to_view(p);
        (self.cx + v[0] / v[2] * self.k, self.cy - v[1] / v[2] * self.k, v[2])
    }
    /// the unit ray from the eye through pixel (x, y)
    pub fn ray(&self, x: f64, y: f64) -> V3 {
        let nx = (x - self.cx) / self.k;
        let ny = -(y - self.cy) / self.k;
        norm(add(add(self.f, mul(self.r, nx)), mul(self.u, ny)))
    }
    pub fn scaled(&self, s: f64) -> Camera {
        Camera { k: self.k * s, cx: self.cx * s, cy: self.cy * s, ..*self }
    }
}

/// A picture: colours, which pixels hold something, and what is seen at each (object, face; -1: nothing).
#[derive(Clone)]
pub struct Image {
    pub w: usize,
    pub h: usize,
    pub rgb: Vec<[u8; 3]>,
    pub obj: Vec<i32>,
    pub face: Vec<i32>,
    pub depth: Vec<f32>,
}

impl Image {
    pub fn new(w: usize, h: usize, bg: [u8; 3]) -> Image {
        let n = w * h;
        Image { w, h, rgb: vec![bg; n], obj: vec![-1; n], face: vec![-1; n], depth: vec![f32::INFINITY; n] }
    }
    pub fn at(&self, x: usize, y: usize) -> (i32, i32) {
        if x >= self.w || y >= self.h {
            return (-1, -1);
        }
        let k = y * self.w + x;
        (self.obj[k], self.face[k])
    }
}

/// How the scene is drawn this frame.
#[derive(Clone, Default)]
pub struct Look {
    pub outline: bool,
    /// objects drawn lighter (hover, target)
    pub lit: Vec<usize>,
    /// objects drawn with a teal tint (the selection out of Q)
    pub picked: Vec<usize>,
    /// the object in edit mode (Q): the others are dimmed
    pub active: Option<usize>,
    /// selected faces of the active object (edit mode)
    pub faces: Vec<usize>,
    /// a ghost brush (the store's model before it is put down): drawn see-through on top
    pub ghost: Option<crate::mesh::Mesh>,
    /// objects not drawn (`/`: one shown alone); empty: all drawn
    pub hidden: Vec<bool>,
}

struct Tri {
    p: [(f64, f64, f64); 3],
}

fn clip_near(v: &[V3], near: f64) -> Vec<V3> {
    let mut out = Vec::with_capacity(v.len() + 2);
    for i in 0..v.len() {
        let a = v[i];
        let b = v[(i + 1) % v.len()];
        let ia = a[2] >= near;
        let ib = b[2] >= near;
        if ia {
            out.push(a);
        }
        if ia != ib {
            let t = (near - a[2]) / (b[2] - a[2]);
            out.push(lerp(a, b, t));
        }
    }
    out
}

fn shade_of(m_color: [u8; 3], n: V3, light: V3, emit: f64, mode: u8) -> [u8; 3] {
    let s = (0.32 + 0.85 * dot(n, light).max(0.0) + emit * 0.4).min(1.25);
    let c = |v: u8| -> u8 {
        let v = v as f64;
        let x = match mode {
            1 => v * s * 0.75 + 70.0,                // lit: lighter, towards white
            2 => v * s * 0.6 + 0.35 * 90.0,          // picked: towards teal (the blue/green get more below)
            3 => v * s * 0.35 + 6.0,                 // dimmed (another object while one is edited)
            _ => v * s,
        };
        x.round().clamp(0.0, 255.0) as u8
    };
    let mut o = [c(m_color[0]), c(m_color[1]), c(m_color[2])];
    if mode == 2 {
        o[1] = o[1].saturating_add(55);
        o[2] = o[2].saturating_add(60);
    }
    o
}

fn surface(face: &crate::mesh::Face, pal: &HashMap<String, Material>) -> ([u8; 3], f64, f64) {
    if let Some(m) = face.mat.as_ref().and_then(|m| pal.get(m)) {
        return (m.rgb(), m.alpha, m.emit);
    }
    (crate::scene::hex_rgb(face.color.as_deref().unwrap_or("#c8c8c8")), 1.0, 0.0)
}

/// Draw the scene's meshes into `img` (already sized, `ss` times the cell pixels).
pub fn draw_scene(scene: &Scene, cam: &Camera, look: &Look, img: &mut Image) {
    let (w, h) = (img.w, img.h);
    let pal = scene.palette_map();
    let to_eye = mul(cam.f, -1.0);
    let light = norm(add(add(mul(to_eye, 0.55), mul(cam.r, -0.35)), mul(cam.u, 0.75)));
    let mut normals: Vec<Vec<V3>> = Vec::with_capacity(scene.objects.len());
    // (object, face, colour, alpha, view points) of the see-through faces, drawn after the solid ones
    let mut late: Vec<(usize, usize, [u8; 3], f64, Vec<V3>)> = vec![];
    for (oi, o) in scene.objects.iter().enumerate() {
        let mut ns = Vec::with_capacity(o.mesh.faces.len());
        if look.hidden.get(oi).copied().unwrap_or(false) {
            normals.push(ns);
            continue;
        }
        let dim = look.active.is_some_and(|a| a != oi);
        let mode = if dim { 3 } else if look.picked.contains(&oi) { 2 } else if look.lit.contains(&oi) { 1 } else { 0 };
        for (fi, f) in o.mesh.faces.iter().enumerate() {
            let world: Vec<V3> = f.v.iter().map(|&i| o.mesh.positions[i as usize]).collect();
            let n = crate::mesh::newell(&world);
            ns.push(n);
            if world.len() < 3 {
                continue;
            }
            let mid = crate::mesh::center_of(&world);
            let facing = dot(n, sub(cam.eye, mid));
            let nn = if facing < 0.0 { mul(n, -1.0) } else { n }; // (an open shell is seen from both sides)
            let (rgb, alpha, emit) = surface(f, &pal);
            let sel = look.active == Some(oi) && look.faces.contains(&fi);
            let mut c = shade_of(rgb, nn, light, emit, if sel { 1 } else { mode });
            if sel {
                c = [c[0] / 2 + 100, c[1] / 2 + 80, c[2] / 3]; // (a selected face: orange)
            }
            let view: Vec<V3> = world.iter().map(|p| cam.to_view(*p)).collect();
            if alpha < 0.99 || o.ghost {
                late.push((oi, fi, c, if o.ghost { 0.3 } else { alpha.max(0.15) }, view));
                continue;
            }
            fill_solid(img, cam, &view, c, oi as i32, fi as i32);
        }
        normals.push(ns);
    }
    // the see-through faces: blended, they do not hide what is behind them from the pointer
    for (_, _, c, a, view) in &late {
        blend_poly(img, cam, view, *c, *a);
    }
    if let Some(g) = &look.ghost {
        for f in &g.faces {
            let world: Vec<V3> = f.v.iter().map(|&i| g.positions[i as usize]).collect();
            if world.len() < 3 {
                continue;
            }
            let n = crate::mesh::newell(&world);
            let (rgb, _, emit) = surface(f, &pal);
            let nn = if dot(n, sub(cam.eye, crate::mesh::center_of(&world))) < 0.0 { mul(n, -1.0) } else { n };
            let c = shade_of(rgb, nn, light, emit, 1);
            let view: Vec<V3> = world.iter().map(|p| cam.to_view(*p)).collect();
            blend_poly(img, cam, &view, c, 0.55);
        }
    }
    if look.outline {
        outline(img, &normals, scene.bounds().radius, w, h);
    }
}

/// A solid convex polygon given in view space: depth-tested, it writes its colour and its (object, face).
fn fill_solid(img: &mut Image, cam: &Camera, view: &[V3], c: [u8; 3], o: i32, f: i32) {
    let w = img.w;
    for t in tris(cam, view) {
        raster_tri(&t, img.w, img.h, |x, y, z| {
            let k = y * w + x;
            if z >= img.depth[k] {
                return;
            }
            img.depth[k] = z;
            img.rgb[k] = c;
            img.obj[k] = o;
            img.face[k] = f;
        });
    }
}

fn blend_poly(img: &mut Image, cam: &Camera, view: &[V3], c: [u8; 3], a: f64) {
    for t in tris(cam, view) {
        raster_tri(&t, img.w, img.h, |x, y, z| {
            let k = y * img.w + x;
            if z >= img.depth[k] {
                return;
            }
            let o = img.rgb[k];
            img.rgb[k] = [mix(o[0], c[0], a), mix(o[1], c[1], a), mix(o[2], c[2], a)];
        });
    }
}

fn mix(a: u8, b: u8, t: f64) -> u8 {
    (a as f64 * (1.0 - t) + b as f64 * t).round() as u8
}

fn tris(cam: &Camera, view: &[V3]) -> Vec<Tri> {
    let v = if view.iter().all(|p| p[2] >= cam.near) { view.to_vec() } else { clip_near(view, cam.near) };
    if v.len() < 3 {
        return vec![];
    }
    let p: Vec<(f64, f64, f64)> = v.iter().map(|q| (cam.cx + q[0] / q[2] * cam.k, cam.cy - q[1] / q[2] * cam.k, q[2])).collect();
    (1..p.len() - 1).map(|t| Tri { p: [p[0], p[t], p[t + 1]] }).collect()
}

/// The pixels of a triangle (centres inside), with the depth interpolated perspective-correctly (1/z is linear).
fn raster_tri(t: &Tri, w: usize, h: usize, mut put: impl FnMut(usize, usize, f32)) {
    let [a, b, d] = t.p;
    let area = (b.0 - a.0) * (d.1 - a.1) - (b.1 - a.1) * (d.0 - a.0);
    if area.abs() < 1e-12 {
        return;
    }
    let x0 = a.0.min(b.0).min(d.0).floor().max(0.0) as i64;
    let x1 = (a.0.max(b.0).max(d.0).ceil() as i64).min(w as i64 - 1);
    let y0 = a.1.min(b.1).min(d.1).floor().max(0.0) as i64;
    let y1 = (a.1.max(b.1).max(d.1).ceil() as i64).min(h as i64 - 1);
    if x0 > x1 || y0 > y1 {
        return;
    }
    let (ia, ib, id) = (1.0 / a.2, 1.0 / b.2, 1.0 / d.2);
    for y in y0..=y1 {
        let py = y as f64 + 0.5;
        for x in x0..=x1 {
            let px = x as f64 + 0.5;
            let w0 = ((b.0 - px) * (d.1 - py) - (b.1 - py) * (d.0 - px)) / area;
            let w1 = ((d.0 - px) * (a.1 - py) - (d.1 - py) * (a.0 - px)) / area;
            let w2 = 1.0 - w0 - w1;
            if w0 < -1e-9 || w1 < -1e-9 || w2 < -1e-9 {
                continue;
            }
            let z = 1.0 / (w0 * ia + w1 * ib + w2 * id);
            put(x as usize, y as usize, z as f32);
        }
    }
}

fn outline(img: &mut Image, normals: &[Vec<V3>], radius: f64, w: usize, h: usize) {
    let mut edge = vec![false; w * h];
    for y in 0..h {
        for x in 0..w {
            let k = y * w + x;
            let (o, f) = (img.obj[k], img.face[k]);
            if o < 0 {
                continue;
            }
            let z = img.depth[k];
            let jump = (0.04 * radius.max(0.05)).max(z as f64 * 0.015) as f32;
            for (dx, dy) in [(1i64, 0i64), (-1, 0), (0, 1), (0, -1)] {
                let nx = x as i64 + dx;
                let ny = y as i64 + dy;
                if nx < 0 || ny < 0 || nx >= w as i64 || ny >= h as i64 {
                    continue;
                }
                let j = ny as usize * w + nx as usize;
                let (jo, jf) = (img.obj[j], img.face[j]);
                if jo < 0 {
                    edge[k] = true; // (the silhouette)
                    break;
                }
                if jo == o && jf == f {
                    continue;
                }
                if img.depth[j] < z - jump {
                    continue; // (the nearer pixel draws the line)
                }
                let n1 = normals[o as usize][f as usize];
                let n2 = normals[jo as usize][jf as usize];
                if img.depth[j] > z + jump || dot(n1, n2) < 0.6 {
                    edge[k] = true;
                    break;
                }
            }
        }
    }
    for (k, e) in edge.iter().enumerate() {
        if *e {
            let c = img.rgb[k];
            img.rgb[k] = [c[0] / 2, c[1] / 2, c[2] / 2];
        }
    }
}

/// A sky: points seen from the camera; the brighter one wins a pixel, the biggest galaxies are a little smudge.
pub fn draw_sky(points: &[SkyPoint], cam: &Camera, img: &mut Image, ss: usize) {
    let mut best = vec![0f32; img.w * img.h];
    for (i, p) in points.iter().enumerate() {
        let (x, y, z) = cam.project(p.at);
        if !(z > 0.0) || !x.is_finite() || !y.is_finite() {
            continue;
        }
        let r = (p.big as i64 + 1) * ss as i64 / 2; // (a star is one cell pixel: ss × ss here)
        let (xi, yi) = (x.floor() as i64, y.floor() as i64);
        for dy in -r..=r.max(0) {
            for dx in -r..=r.max(0) {
                let (xx, yy) = (xi + dx, yi + dy);
                if xx < 0 || yy < 0 || xx >= img.w as i64 || yy >= img.h as i64 {
                    continue;
                }
                let far = (dx * dx + dy * dy) as f64 > (r * r) as f64 * 0.6 && p.big > 0;
                let b = p.b * if far { 0.55 } else { 1.0 };
                let k = yy as usize * img.w + xx as usize;
                if b <= best[k] {
                    continue;
                }
                best[k] = b;
                img.rgb[k] = [(p.rgb[0] as f32 * b) as u8, (p.rgb[1] as f32 * b) as u8, (p.rgb[2] as f32 * b) as u8];
                // a named sky point: -2 - its index (the objects' ids are 0 and up, -1 is nothing)
                img.obj[k] = if p.name.is_empty() { -1 } else { -2 - i as i32 };
                img.face[k] = -1;
            }
        }
    }
}

/// The ss × ss blocks averaged into one pixel each; ids from the block's middle.
pub fn downsample(img: &Image, ss: usize) -> Image {
    if ss == 1 {
        return img.clone();
    }
    let (w, h) = (img.w / ss, img.h / ss);
    let mut out = Image::new(w, h, GROUND);
    for y in 0..h {
        for x in 0..w {
            let mut s = [0u32; 3];
            let mut best_d = f32::INFINITY;
            let mut id = (-1, -1);
            for dy in 0..ss {
                for dx in 0..ss {
                    let k = (y * ss + dy) * img.w + x * ss + dx;
                    for c in 0..3 {
                        s[c] += img.rgb[k][c] as u32;
                    }
                    if img.obj[k] != -1 && (img.depth[k] < best_d || id.0 == -1) {
                        best_d = img.depth[k];
                        id = (img.obj[k], img.face[k]);
                    }
                }
            }
            let n = (ss * ss) as u32;
            let k = y * w + x;
            out.rgb[k] = [(s[0] / n) as u8, (s[1] / n) as u8, (s[2] / n) as u8];
            out.obj[k] = id.0;
            out.face[k] = id.1;
            out.depth[k] = best_d;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::Mesh;
    use crate::scene::{Object, Scene};
    #[test]
    fn a_cube_is_seen_and_picked() {
        let mut s = Scene::empty("t");
        s.objects.push(Object::new("cube", Mesh::cube([1.0; 3], [0.0; 3], "brick", "#b5473a")));
        let cam = Camera::new([0.0, 0.0, 4.0], 0.0, 0.0, 60.0 * DEG, 40, 40, 0.05);
        let mut img = Image::new(40, 40, GROUND);
        draw_scene(&s, &cam, &Look { outline: true, ..Default::default() }, &mut img);
        assert_eq!(img.at(20, 20).0, 0);
        assert_eq!(img.at(1, 1).0, -1);
        assert_ne!(img.rgb[20 * 40 + 20], GROUND);
    }
    #[test]
    fn near_clipping_keeps_the_floor() {
        // the eye stands on a big floor: the faces cut by the near plane still cover the lower half
        let mut s = Scene::empty("t");
        s.objects.push(Object::new("floor", Mesh::cube([100.0, 0.1, 100.0], [0.0, -0.05, 0.0], "grass", "#7d9b4e")));
        let cam = Camera::new([0.0, 1.0, 0.0], 0.0, 0.0, 60.0 * DEG, 40, 40, 0.05);
        let mut img = Image::new(40, 40, GROUND);
        draw_scene(&s, &cam, &Look::default(), &mut img);
        assert_eq!(img.at(20, 38).0, 0);
        assert_eq!(img.at(20, 2).0, -1);
    }
}

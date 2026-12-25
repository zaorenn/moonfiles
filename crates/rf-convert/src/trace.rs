//! A picture of pixels into a drawing (SVG): the picture's own few colours, each area as a smooth outline. Made for logos, icons and
//! drawings, which then stay sharp at any size. A photograph has no areas of one colour, so it comes out like a poster, and that is said.
//!
//! How: the colours are gathered into at most [`MAX_COLORS`], specks are given to their neighbours, the outline of every area is walked
//! along the edges between pixels, straightened where it is straight and rounded where it is round. The areas are laid over each other
//! from the largest down, each a hair wider than it is, so that no light shows between two of them.

use std::fmt::Write as _;

use crate::Picture;

const MAX_COLORS: usize = 32;
/// The longest side that is walked; a larger picture is made smaller first (an outline does not get better from more pixels).
const SIDE: u32 = 2400;
const NONE: u16 = u16::MAX;

pub struct Traced {
    pub svg: String,
    /// The picture looks like a photograph: its drawing is a poster of it.
    pub photo: bool,
}

type P = (f32, f32);

pub fn trace(picture: Picture<'_>) -> anyhow::Result<Traced> {
    let (w0, h0) = (picture.width, picture.height);
    anyhow::ensure!(w0 > 0 && h0 > 0 && picture.rgba.len() as u64 == w0 as u64 * h0 as u64 * 4, "the picture's data does not fit its size");
    let src = image::RgbaImage::from_raw(w0, h0, picture.rgba.to_vec()).ok_or_else(|| anyhow::anyhow!("the picture's data does not fit its size"))?;
    let long = w0.max(h0);
    // a small picture is walked at a larger size: the soft pixels at its edges say where the edge runs
    let scale = if long > SIDE { SIDE as f32 / long as f32 } else { ((1400 / long).clamp(1, 4)) as f32 };
    // (the colours of the picture itself: made larger, it has some between them)
    let (colors, share) = palette(&src);
    let img = if scale == 1.0 { src } else { image::imageops::resize(&src, ((w0 as f32 * scale).round() as u32).max(1), ((h0 as f32 * scale).round() as u32).max(1), if scale < 1.0 { image::imageops::FilterType::CatmullRom } else { image::imageops::FilterType::Triangle }) };
    let (w, h) = (img.width() as usize, img.height() as usize);
    let mut map: Vec<u16> = Vec::with_capacity(w * h);
    let mut last = ([0u8; 3], NONE);
    for p in img.pixels() {
        if p[3] < 128 {
            map.push(NONE);
            continue;
        }
        let c = [p[0], p[1], p[2]];
        if last.1 == NONE || last.0 != c {
            last = (c, nearest(&colors, c));
        }
        map.push(last.1);
    }
    let speck = ((scale * scale * 6.0) as usize).max((w * h) / 60_000).max(4);
    let areas = clean(&mut map, w, h, speck);
    let mut out = format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w0}\" height=\"{h0}\" viewBox=\"0 0 {w0} {h0}\">\n");
    let back = 1.0 / scale;
    for (label, color, _) in &areas {
        let hex = { let c = colors[*color as usize]; format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2]) };
        let mut d = String::new();
        for ring in label {
            path(&smooth(ring, scale), back, &mut d);
        }
        if !d.is_empty() {
            let _ = writeln!(out, "<path fill=\"{hex}\" stroke=\"{hex}\" stroke-width=\"{:.2}\" stroke-linejoin=\"round\" fill-rule=\"evenodd\" d=\"{d}\"/>", back * 0.7);
        }
    }
    out.push_str("</svg>\n");
    Ok(Traced { svg: out, photo: share < 0.72 })
}

fn far(a: [u8; 3], b: [u8; 3]) -> i32 {
    let d = |i: usize| a[i] as i32 - b[i] as i32;
    // (the eye minds green most)
    3 * d(0) * d(0) + 4 * d(1) * d(1) + 2 * d(2) * d(2)
}

fn nearest(colors: &[[u8; 3]], c: [u8; 3]) -> u16 {
    (0..colors.len()).min_by_key(|i| far(colors[*i], c)).unwrap_or(0) as u16
}

/// The picture's colours, and what part of it lies close to one of them (a drawing's nearly all, a photograph's less). Colours on an
/// edge between two others (the soft pixels of smooth lines) are not colours of their own.
fn palette(img: &image::RgbaImage) -> (Vec<[u8; 3]>, f32) {
    let (w, h) = (img.width(), img.height());
    let step = ((w as usize * h as usize / 400_000) as f32).sqrt().max(1.0) as u32;
    let mut bins: std::collections::HashMap<u32, ([u64; 3], u64, u64)> = std::collections::HashMap::new();
    let mut all = 0u64;
    let mut exact: std::collections::HashMap<[u8; 3], u64> = std::collections::HashMap::new();
    for y in (0..h).step_by(step as usize) {
        for x in (0..w).step_by(step as usize) {
            let p = img.get_pixel(x, y).0;
            if p[3] < 128 {
                continue;
            }
            all += 1;
            let c = [p[0], p[1], p[2]];
            let calm = [(1i64, 0i64), (0, 1), (-1, 0), (0, -1)].iter().all(|(dx, dy)| {
                let (a, b) = (x as i64 + dx, y as i64 + dy);
                a < 0 || b < 0 || a >= w as i64 || b >= h as i64 || {
                    let q = img.get_pixel(a as u32, b as u32).0;
                    q[3] < 128 || far(c, [q[0], q[1], q[2]]) < 500
                }
            });
            let e = bins.entry((c[0] as u32 >> 3) << 10 | (c[1] as u32 >> 3) << 5 | c[2] as u32 >> 3).or_default();
            for i in 0..3 {
                e.0[i] += c[i] as u64;
            }
            e.1 += 1;
            e.2 += u64::from(calm);
            if calm && (exact.len() < 100_000 || exact.contains_key(&c)) {
                *exact.entry(c).or_default() += 1;
            }
        }
    }
    let mut v: Vec<([u8; 3], u64, u64)> = bins.values().map(|(s, n, calm)| ([(s[0] / n) as u8, (s[1] / n) as u8, (s[2] / n) as u8], *n, *calm)).collect();
    v.sort_by_key(|b| (std::cmp::Reverse(b.2), std::cmp::Reverse(b.1), b.0));
    let mut out: Vec<[u8; 3]> = Vec::new();
    // two colours further apart than this are two colours; less picky when the picture has too many
    let mut apart = 700;
    loop {
        out.clear();
        for (c, n, calm) in &v {
            if (*calm * 2500 > all && calm * 4 > *n || out.is_empty()) && out.iter().all(|o| far(*o, *c) > apart) {
                out.push(*c);
            }
        }
        if out.len() <= MAX_COLORS || apart > 20_000 {
            break;
        }
        apart = apart * 5 / 4;
    }
    if out.is_empty() {
        out.push([0; 3]);
    }
    // each one moves to the middle of what is nearest to it
    for _ in 0..3 {
        let mut sum = vec![([0u64; 3], 0u64); out.len()];
        for (c, n, calm) in &v {
            let i = nearest(&out, *c) as usize;
            let k = calm * 8 + n / 8;
            if far(out[i], *c) < 4000 {
                for j in 0..3 {
                    sum[i].0[j] += c[j] as u64 * k;
                }
                sum[i].1 += k;
            }
        }
        for (o, (s, n)) in out.iter_mut().zip(sum) {
            if n > 0 {
                *o = [(s[0] / n) as u8, (s[1] / n) as u8, (s[2] / n) as u8];
            }
        }
    }
    // a colour the picture itself uses again and again is that colour, not one near it
    let mut top: Vec<([u8; 3], u64)> = vec![([0; 3], 0); out.len()];
    let mut near = vec![0u64; out.len()];
    for (c, n) in &exact {
        let i = nearest(&out, *c) as usize;
        near[i] += n;
        if (*n, *c) > (top[i].1, top[i].0) {
            top[i] = (*c, *n);
        }
    }
    for (i, o) in out.iter_mut().enumerate() {
        if top[i].1 * 4 > near[i] && top[i].1 > 0 {
            *o = top[i].0;
        }
    }
    let close: u64 = v.iter().filter(|(c, ..)| far(out[nearest(&out, *c) as usize], *c) < 900).map(|b| b.1).sum();
    let calm: u64 = v.iter().map(|b| b.2).sum();
    let part = |n: u64| n as f32 / all.max(1) as f32;
    (out, part(close).min(part(calm) + 0.12))
}

/// Gives every speck to the neighbour it touches most, then the outlines of the areas that are left, the largest area first.
fn clean(map: &mut [u16], w: usize, h: usize, speck: usize) -> Vec<(Vec<Vec<P>>, u16, usize)> {
    let mut label = vec![u32::MAX; w * h];
    let mut stack = Vec::new();
    let mut cells = Vec::new();
    for round in 0..2 {
        label.fill(u32::MAX);
        let mut n = 0u32;
        for s in 0..w * h {
            if label[s] != u32::MAX {
                continue;
            }
            let c = map[s];
            cells.clear();
            stack.push(s);
            label[s] = n;
            let mut around: std::collections::HashMap<u16, usize> = std::collections::HashMap::new();
            while let Some(i) = stack.pop() {
                cells.push(i);
                let (x, y) = (i % w, i / w);
                for (ok, j) in [(x > 0, i.wrapping_sub(1)), (x + 1 < w, i + 1), (y > 0, i.wrapping_sub(w)), (y + 1 < h, i + w)] {
                    if !ok {
                        continue;
                    }
                    if map[j] == c {
                        if label[j] == u32::MAX {
                            label[j] = n;
                            stack.push(j);
                        }
                    } else {
                        *around.entry(map[j]).or_default() += 1;
                    }
                }
            }
            if cells.len() < speck && let Some((to, _)) = around.iter().max_by_key(|(c, n)| (**n, std::cmp::Reverse(**c))) {
                for &i in &cells {
                    map[i] = *to;
                }
            }
            // a thin seam of soft pixels between two colours: it is in neither
            else if round == 0 && cells.len() < w * h / 20 && around.len() >= 2 {
                let edge: usize = around.values().sum();
                if edge as f32 > cells.len() as f32 * 0.95 {
                    let mut to: Vec<(usize, u16)> = Vec::new();
                    for &i in &cells {
                        let (x, y) = (i % w, i / w);
                        let near = [(x > 0, i.wrapping_sub(1)), (x + 1 < w, i + 1), (y > 0, i.wrapping_sub(w)), (y + 1 < h, i + w)].into_iter().find(|(ok, j)| *ok && map[*j] != c);
                        if let Some((_, j)) = near {
                            to.push((i, map[j]));
                        }
                    }
                    to.into_iter().for_each(|(i, c)| map[i] = c);
                }
            }
            n += 1;
        }
    }
    // the areas as they are now
    label.fill(u32::MAX);
    let mut found: Vec<(u16, usize)> = Vec::new();
    for s in 0..w * h {
        if label[s] != u32::MAX || map[s] == NONE {
            continue;
        }
        let (c, n) = (map[s], found.len() as u32);
        let mut size = 0;
        stack.push(s);
        label[s] = n;
        while let Some(i) = stack.pop() {
            size += 1;
            let (x, y) = (i % w, i / w);
            for (ok, j) in [(x > 0, i.wrapping_sub(1)), (x + 1 < w, i + 1), (y > 0, i.wrapping_sub(w)), (y + 1 < h, i + w)] {
                if ok && map[j] == c && label[j] == u32::MAX {
                    label[j] = n;
                    stack.push(j);
                }
            }
        }
        found.push((c, size));
    }
    // the edges between pixels, each with its area on the right hand side: every corner's way on
    let at = |x: i64, y: i64| if x < 0 || y < 0 || x >= w as i64 || y >= h as i64 { u32::MAX } else { label[y as usize * w + x as usize] };
    let mut rings: Vec<Vec<Vec<P>>> = vec![Vec::new(); found.len()];
    let mut seen = vec![false; (w + 1) * (h + 1)];
    for y in 0..=h as i64 {
        for x in 0..w as i64 {
            // an edge that lies, with an area under it whose outline was not walked here
            let me = at(x, y);
            if me == u32::MAX || at(x, y - 1) == me || seen[y as usize * (w + 1) + x as usize] {
                continue;
            }
            let mut ring: Vec<P> = Vec::new();
            let (mut px, mut py, mut dir) = (x, y, 0u8);
            loop {
                if dir == 0 {
                    let i = py as usize * (w + 1) + px as usize;
                    if seen[i] {
                        break;
                    }
                    seen[i] = true;
                }
                ring.push((px as f32, py as f32));
                match dir {
                    0 => px += 1,
                    1 => py += 1,
                    2 => px -= 1,
                    _ => py -= 1,
                }
                // the two pixels ahead: on the right hand and on the left
                let (right, left) = match dir {
                    0 => (at(px, py), at(px, py - 1)),
                    1 => (at(px - 1, py), at(px, py)),
                    2 => (at(px - 1, py - 1), at(px - 1, py)),
                    _ => (at(px, py - 1), at(px - 1, py - 1)),
                };
                dir = if right != me {
                    (dir + 1) % 4
                } else if left == me {
                    (dir + 3) % 4
                } else {
                    dir
                };
            }
            rings[me as usize].push(ring);
        }
    }
    let mut out: Vec<(Vec<Vec<P>>, u16, usize)> = rings.into_iter().zip(found).map(|(r, (c, n))| (r, c, n)).collect();
    out.sort_by_key(|a| std::cmp::Reverse(a.2));
    out
}

/// A place of the finished outline and whether it is a corner.
type Node = (P, bool);

/// The stairs of a walked outline as the line they stand for: its corners, and the places its curves go through.
fn smooth(ring: &[P], scale: f32) -> Vec<Node> {
    let n = ring.len();
    if n < 8 {
        return ring.iter().map(|p| (*p, true)).collect();
    }
    // the middles of the edges: half the height of the stairs is gone
    let mid: Vec<P> = (0..n).map(|i| { let (a, b) = (ring[i], ring[(i + 1) % n]); ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0) }).collect();
    let get = |i: i64| mid[i.rem_euclid(n as i64) as usize];
    // a corner: the way in and the way out differ, seen over a few pixels
    let reach = (n as i64 / 8).clamp(2, 7);
    let turn = |i: i64| {
        let (a, b, c) = (get(i - reach), get(i), get(i + reach));
        let (u, v) = ((b.0 - a.0, b.1 - a.1), (c.0 - b.0, c.1 - b.1));
        let (lu, lv) = ((u.0 * u.0 + u.1 * u.1).sqrt(), (v.0 * v.0 + v.1 * v.1).sqrt());
        if lu < 0.5 || lv < 0.5 { 1.0 } else { (u.0 * v.0 + u.1 * v.1) / (lu * lv) }
    };
    let turns: Vec<f32> = (0..n as i64).map(turn).collect();
    let mut corners: Vec<usize> = Vec::new();
    for i in 0..n {
        if turns[i] < 0.62 && (1..=reach).all(|k| turns[i] <= turns[(i + k as usize) % n] && turns[i] < turns[(i + n - k as usize) % n] + f32::from(turns[i] < turns[(i + n - k as usize) % n]) * 0.0001) {
            corners.push(i);
        }
    }
    let mut out: Vec<Node> = Vec::new();
    let starts = if corners.is_empty() { vec![0] } else { corners.clone() };
    for (k, &s) in starts.iter().enumerate() {
        let e = starts[(k + 1) % starts.len()];
        let len = if e > s { e - s } else { e + n - s };
        // the walked places between two corners, calmed
        let mut line: Vec<P> = (0..=len).map(|i| mid[(s + i) % n]).collect();
        let end = line.len() - 1;
        if !corners.is_empty() {
            (line[0], line[end]) = (exact(ring, s, reach as usize), exact(ring, e, reach as usize));
        }
        for _ in 0..((4.0 + 6.0 * scale) as usize).min(len / 6 + 2) {
            let old = line.clone();
            if corners.is_empty() {
                let (a, b) = (old[end - 1], old[1]);
                line[0] = ((a.0 + 2.0 * old[0].0 + b.0) / 4.0, (a.1 + 2.0 * old[0].1 + b.1) / 4.0);
                line[end] = line[0];
            }
            for i in 1..end {
                line[i] = ((old[i - 1].0 + 2.0 * old[i].0 + old[i + 1].0) / 4.0, (old[i - 1].1 + 2.0 * old[i].1 + old[i + 1].1) / 4.0);
            }
        }
        let mut keep = vec![false; line.len()];
        keep[0] = true;
        let last = line.len() - 1;
        keep[last] = true;
        if corners.is_empty() {
            // (a closed curve has no end to begin at: three more places hold it open)
            for q in [last / 4, last / 2, last * 3 / 4] {
                keep[q] = true;
            }
        }
        let held: Vec<usize> = (0..line.len()).filter(|i| keep[*i]).collect();
        for h in held.windows(2) {
            simplify(&line, h[0], h[1], (scale * 0.35).clamp(0.5, 1.3), &mut keep);
        }
        out.push((line[0], !corners.is_empty()));
        for i in 1..last {
            if keep[i] {
                out.push((line[i], false));
            }
        }
    }
    out
}

/// Where a corner really is: the place of the walked outline that stands out furthest there.
fn exact(ring: &[P], i: usize, reach: usize) -> P {
    let n = ring.len();
    let (a, b) = (ring[(i + n - reach) % n], ring[(i + 1 + reach) % n]);
    // (two sides that run along the picture's own lines meet where they would, though the last pixel between them was soft)
    let (c, d) = (ring[(i + n - 3) % n], ring[(i + 4) % n]);
    for (p, q, r, s) in [(a, c, d, b), (b, d, c, a)] {
        if reach > 4 && p.0 == q.0 && r.1 == s.1 {
            return (p.0, r.1);
        }
    }
    let off = |p: P| ((p.0 - a.0) * (b.1 - a.1) - (p.1 - a.1) * (b.0 - a.0)).abs();
    (0..=6).map(|k| ring[(i + n + k - 2) % n]).fold((ring[i], -1.0), |m, p| if off(p) > m.1 { (p, off(p)) } else { m }).0
}

fn simplify(line: &[P], a: usize, b: usize, off: f32, keep: &mut [bool]) {
    let mut todo = vec![(a, b)];
    while let Some((a, b)) = todo.pop() {
        if b <= a + 1 {
            continue;
        }
        let (p, q) = (line[a], line[b]);
        let (dx, dy) = (q.0 - p.0, q.1 - p.1);
        let len = (dx * dx + dy * dy).sqrt();
        let away = |r: P| if len < 1e-3 { ((r.0 - p.0).powi(2) + (r.1 - p.1).powi(2)).sqrt() } else { ((r.0 - p.0) * dy - (r.1 - p.1) * dx).abs() / len };
        let (i, d) = (a + 1..b).map(|i| (i, away(line[i]))).fold((a, 0.0), |m, x| if x.1 > m.1 { x } else { m });
        if d > off {
            keep[i] = true;
            todo.push((a, i));
            todo.push((i, b));
        }
    }
}

/// The outline as an SVG path: a straight line between two corners, a curve through everything else.
fn path(nodes: &[Node], k: f32, d: &mut String) {
    let n = nodes.len();
    if n < 3 {
        return;
    }
    let p = |i: usize| nodes[i % n].0;
    let f = |v: f32| {
        let s = format!("{:.2}", v * k);
        let s = s.trim_end_matches('0').trim_end_matches('.');
        if s == "-0" { "0".to_string() } else { s.to_string() }
    };
    let _ = write!(d, "M{} {}", f(p(0).0), f(p(0).1));
    // the way the outline runs through a place: along its neighbours; at a corner, towards the next place
    let along = |i: usize| -> P {
        let (a, b) = (p(i + n - 1), p(i + 1));
        let l = ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt().max(1e-3);
        ((b.0 - a.0) / l, (b.1 - a.1) / l)
    };
    for i in 0..n {
        let (a, b) = (p(i), p(i + 1));
        let (ca, cb) = (nodes[i].1, nodes[(i + 1) % n].1);
        let l = ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt();
        let straight = |t: P| (t.0 * (b.0 - a.0) + t.1 * (b.1 - a.1)) / l.max(1e-3) > 0.995;
        if (ca || straight(along(i))) && (cb || straight(along(i + 1))) {
            let _ = write!(d, "L{} {}", f(b.0), f(b.1));
            continue;
        }
        let way = ((b.0 - a.0) / l.max(1e-3), (b.1 - a.1) / l.max(1e-3));
        // (into a corner the curve comes the way it bent before)
        let turn = |t: P| { let s = 2.0 * (t.0 * way.0 + t.1 * way.1); (s * way.0 - t.0, s * way.1 - t.1) };
        let ta = if ca { turn(along(i + 1)) } else { along(i) };
        let tb = if cb { turn(along(i)) } else { along(i + 1) };
        let r = l / 3.0;
        let _ = write!(d, "C{} {} {} {} {} {}", f(a.0 + ta.0 * r), f(a.1 + ta.1 * r), f(b.0 - tb.0 * r), f(b.1 - tb.1 * r), f(b.0), f(b.1));
    }
    d.push('Z');
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(w: u32, h: u32, at: impl Fn(f32, f32) -> [u8; 4]) -> Vec<u8> {
        // (four places in each pixel: soft edges, as a real picture has them)
        let mut v = Vec::new();
        for y in 0..h {
            for x in 0..w {
                let mut s = [0u32; 4];
                for (dx, dy) in [(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)] {
                    let c = at(x as f32 + dx, y as f32 + dy);
                    (0..4).for_each(|i| s[i] += c[i] as u32);
                }
                v.extend(s.map(|c| (c / 4) as u8));
            }
        }
        v
    }

    #[test]
    fn a_disc_on_white_is_two_shapes_of_two_colours_with_few_places() {
        let rgba = picture(200, 200, |x, y| if (x - 100.0).powi(2) + (y - 100.0).powi(2) < 3600.0 { [200, 30, 40, 255] } else { [255; 4] });
        let t = trace(Picture { width: 200, height: 200, rgba: &rgba }).unwrap();
        assert!(!t.photo);
        assert_eq!(t.svg.matches("<path").count(), 2, "{:.900}", t.svg);
        assert!(t.svg.contains("#ffffff") && t.svg.contains("#c81e28"), "{:.900}", t.svg);
        assert!(t.svg.len() < 4000, "{} letters", t.svg.len());
        assert!(t.svg.contains('C'), "a round thing is round");
    }

    #[test]
    fn a_square_keeps_its_corners_and_what_is_see_through_stays_so() {
        let rgba = picture(120, 90, |x, y| if (20.0..80.0).contains(&x) && (20.0..70.0).contains(&y) { [0, 90, 200, 255] } else { [0; 4] });
        let t = trace(Picture { width: 120, height: 90, rgba: &rgba }).unwrap();
        assert_eq!(t.svg.matches("<path").count(), 1, "{}", t.svg);
        let d = t.svg.split(" d=\"").nth(1).unwrap();
        for p in ["20 20", "80 20", "80 70", "20 70"] {
            assert!(d.contains(p), "the corner {p}: {d}");
        }
        assert!(!d.contains('C'), "{d}");
    }

    #[test]
    fn a_photograph_is_said_to_be_one() {
        let rgba = picture(160, 160, |x, y| [((x * 1.7 + (y * 0.9).sin() * 60.0) as i32 & 255) as u8, ((y * 1.9 + (x * 1.3).cos() * 80.0) as i32 & 255) as u8, ((x * y * 0.11) as i32 & 255) as u8, 255]);
        assert!(trace(Picture { width: 160, height: 160, rgba: &rgba }).unwrap().photo);
    }
}

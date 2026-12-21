//! Text-line detection, the part after the neural network: turn the model's
//! "is this pixel text" probability map into one oriented box per line of text.
//!
//! Method (PaddleOCR's DB post-processing): threshold the map, group touching
//! pixels, take each group's minimum-area rectangle, score it by the mean
//! probability of its pixels, drop weak ones, and grow the rectangle outward
//! because the network's text mask is drawn slightly inside the glyphs.
//!
//! Owns: the geometry only; it knows nothing about models or images.
//! Limits: curved lines and touching lines are not split (Darkline handles both;
//! they are rare in scanned documents and cost about 200 lines).

/// One line of text: a rectangle with a reading direction.
#[derive(Clone, Copy, Debug)]
pub struct Line {
    pub centre: (f32, f32),
    /// Unit vector along the text.
    pub dir: (f32, f32),
    pub len: f32,
    pub thick: f32,
}

impl Line {
    /// The point `s` of the way along the line (0..1) and `t` of the way down it (0..1).
    pub fn at(&self, s: f32, t: f32) -> (f32, f32) {
        let perp = (-self.dir.1, self.dir.0);
        let (a, b) = ((s - 0.5) * self.len, (t - 0.5) * self.thick);
        (self.centre.0 + self.dir.0 * a + perp.0 * b, self.centre.1 + self.dir.1 * a + perp.1 * b)
    }
}

/// Lines found in a `w` x `h` probability map. Pixels above `thresh` are text; a line
/// is kept when its mean probability is at least `box_thresh`; `unclip` is the growth ratio.
pub fn lines(prob: &[f32], w: usize, h: usize, thresh: f32, box_thresh: f32, unclip: f32) -> Vec<Line> {
    let mut seen = vec![false; w * h];
    let mut out = Vec::new();
    let mut stack = Vec::new();
    for start in 0..w * h {
        if seen[start] || prob[start] <= thresh {
            continue;
        }
        seen[start] = true;
        stack.push(start);
        let mut pts: Vec<usize> = Vec::new();
        while let Some(i) = stack.pop() {
            pts.push(i);
            let (x, y) = ((i % w) as i32, (i / w) as i32);
            for (dx, dy) in [(-1, -1), (0, -1), (1, -1), (-1, 0), (1, 0), (-1, 1), (0, 1), (1, 1)] {
                let (nx, ny) = (x + dx, y + dy);
                if nx < 0 || ny < 0 || nx >= w as i32 || ny >= h as i32 {
                    continue;
                }
                let j = ny as usize * w + nx as usize;
                if !seen[j] && prob[j] > thresh {
                    seen[j] = true;
                    stack.push(j);
                }
            }
        }
        let score = pts.iter().map(|&i| prob[i]).sum::<f32>() / pts.len() as f32;
        if pts.len() < 4 || score < box_thresh {
            continue;
        }
        let hull = convex_hull(pts.iter().map(|&i| ((i % w) as f32, (i / w) as f32)).collect());
        let (centre, u, eu, ev) = min_area_rect(&hull);
        if eu.min(ev) < 2.0 {
            continue;
        }
        // Grow by d on every side, where d follows from area * ratio / perimeter.
        let d = eu * ev * unclip / (2.0 * (eu + ev));
        let (eu, ev) = (eu + 2.0 * d, ev + 2.0 * d);
        if eu.min(ev) < 5.0 {
            continue;
        }
        out.push(orient(centre, u, eu, ev));
    }
    out
}

/// Choose the reading direction of a rectangle: its more horizontal axis, unless it is
/// much taller than wide (then the text stands upright and reads downward).
fn orient(centre: (f32, f32), u: (f32, f32), eu: f32, ev: f32) -> Line {
    let v = (-u.1, u.0);
    let ((mut hd, hl), (mut vd, vl)) = if u.0.abs() >= v.0.abs() { ((u, eu), (v, ev)) } else { ((v, ev), (u, eu)) };
    if hd.0 < 0.0 {
        hd = (-hd.0, -hd.1);
    }
    if vd.1 < 0.0 {
        vd = (-vd.0, -vd.1);
    }
    let (dir, len, thick) = if vl >= 1.5 * hl { (vd, vl, hl) } else { (hd, hl, vl) };
    Line { centre, dir, len, thick }
}

fn cross(o: (f32, f32), a: (f32, f32), b: (f32, f32)) -> f32 {
    (a.0 - o.0) * (b.1 - o.1) - (a.1 - o.1) * (b.0 - o.0)
}

/// Andrew's monotone chain.
fn convex_hull(mut pts: Vec<(f32, f32)>) -> Vec<(f32, f32)> {
    pts.sort_by(|a, b| a.partial_cmp(b).unwrap());
    pts.dedup();
    if pts.len() < 3 {
        return pts;
    }
    let half = |it: &mut dyn Iterator<Item = &(f32, f32)>| {
        let mut chain: Vec<(f32, f32)> = Vec::new();
        for &p in it {
            while chain.len() >= 2 && cross(chain[chain.len() - 2], chain[chain.len() - 1], p) <= 0.0 {
                chain.pop();
            }
            chain.push(p);
        }
        chain.pop();
        chain
    };
    let mut lower = half(&mut pts.iter());
    lower.extend(half(&mut pts.iter().rev()));
    lower
}

/// Smallest rectangle around a hull: (centre, unit axis, extent along it, extent across it).
/// One side of the best rectangle always lies along a hull edge, so try each edge.
fn min_area_rect(hull: &[(f32, f32)]) -> ((f32, f32), (f32, f32), f32, f32) {
    let mut best = (f32::MAX, (0.0, 0.0), (1.0, 0.0), 0.0, 0.0);
    for i in 0..hull.len() {
        let (a, b) = (hull[i], hull[(i + 1) % hull.len()]);
        let l = ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt();
        if l < 1e-6 {
            continue;
        }
        let u = ((b.0 - a.0) / l, (b.1 - a.1) / l);
        let v = (-u.1, u.0);
        let (mut u0, mut u1, mut v0, mut v1) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
        for p in hull {
            let (pu, pv) = (p.0 * u.0 + p.1 * u.1, p.0 * v.0 + p.1 * v.1);
            (u0, u1, v0, v1) = (u0.min(pu), u1.max(pu), v0.min(pv), v1.max(pv));
        }
        let area = (u1 - u0) * (v1 - v0);
        if area < best.0 {
            let (cu, cv) = ((u0 + u1) / 2.0, (v0 + v1) / 2.0);
            best = (area, (cu * u.0 + cv * v.0, cu * u.1 + cv * v.1), u, u1 - u0, v1 - v0);
        }
    }
    (best.1, best.2, best.3, best.4)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_bars_become_two_horizontal_lines_that_cover_them() {
        let (w, h) = (100, 60);
        let mut p = vec![0.0; w * h];
        for (y0, y1) in [(10, 20), (35, 45)] {
            for y in y0..y1 {
                for x in 10..90 {
                    p[y * w + x] = 0.9;
                }
            }
        }
        let l = lines(&p, w, h, 0.3, 0.6, 1.5);
        assert_eq!(l.len(), 2);
        for ln in &l {
            assert!(ln.dir.0 > 0.99 && ln.len > 80.0 && ln.thick > 10.0, "{ln:?}");
        }
    }

    #[test]
    fn a_faint_blob_is_dropped_and_a_tall_bar_reads_downward() {
        let (w, h) = (60, 120);
        let mut p = vec![0.0; w * h];
        for y in 10..100 {
            for x in 25..35 {
                p[y * w + x] = 0.9;
            }
        }
        assert!(lines(&vec![0.4; 100], 10, 10, 0.3, 0.6, 1.5).is_empty());
        let l = lines(&p, w, h, 0.3, 0.6, 1.5);
        assert!(l.len() == 1 && l[0].dir.1 > 0.99, "{l:?}");
    }
}

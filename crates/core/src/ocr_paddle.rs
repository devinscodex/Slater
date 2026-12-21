//! The PaddleOCR recogniser (PP-OCRv6 small), run with the pure-Rust `rten` runtime.
//! Plugs into `ocr_pdf` as its `recognize` function.
//!
//! Pipeline per page image: (1) a small classifier says whether the page is turned
//! by a quarter turn and, if so, the image is turned upright; (2) a detector draws a
//! text-probability map and `ocr_detect` turns it into line boxes; (3) a recogniser
//! reads each line, left to right, as a sequence of character probabilities (CTC);
//! (4) the characters are grouped into words with boxes, mapped back onto the
//! original (unturned) image.
//!
//! Owns: model loading, the three network calls and their pre/post-processing.
//! Does not own: downloading (`ocr_models.rs`), box geometry (`ocr_detect.rs`),
//! writing the text layer (`ocr.rs`).
//!
//! Method follows PaddleOCR and Darkline's `reader-ocr` crate (MIT or Apache-2.0).

use std::path::Path;

use rten::Model;
use rten_tensor::prelude::*;
use rten_tensor::NdTensor;

use crate::assemble_verify::rotate_cw;
use crate::doc::Image;
use crate::ocr::Word;
use crate::ocr_detect::{self, Line};

/// Longest side the detector sees. Bigger pages are shrunk; smaller ones are enlarged up to 2x.
const DET_MAX_SIDE: f32 = 2048.0;
const DET_MIN_SIDE: f32 = 736.0;
/// Height the recogniser expects a line to be scaled to.
const REC_H: usize = 48;
/// Most lines, and most padded columns, in one recogniser call.
const REC_BATCH: usize = 6;
const REC_BATCH_COLS: usize = 4096;
/// Orientation is only acted on when the classifier is at least this sure.
const ORI_SURE: f32 = 0.6;
const MEAN: [f32; 3] = [0.485, 0.456, 0.406];
const STD: [f32; 3] = [0.229, 0.224, 0.225];

pub struct Paddle {
    det: Model,
    /// Mask threshold, line score threshold, growth ratio (from the detector's yml).
    det_cfg: (f32, f32, f32),
    rec: Model,
    /// Index 0 is the CTC blank, then the dictionary, then a space.
    chars: Vec<String>,
    ori: Model,
}

fn err(e: impl std::fmt::Display) -> Box<dyn std::error::Error> {
    e.to_string().into()
}

impl Paddle {
    /// Load the models `ocr_models::ensure` put in `dir`.
    pub fn load(dir: &Path) -> crate::Result<Self> {
        let onnx = |n: &str| -> crate::Result<Model> { Model::load(std::fs::read(dir.join(n)).map_err(|e| format!("{n}: {e}"))?).map_err(err) };
        let yml = |n: &str| std::fs::read_to_string(dir.join(n)).map_err(|e| format!("{n}: {e}"));
        let (det_yml, rec_yml) = (yml("det.yml")?, yml("rec.yml")?);
        let num = |k: &str, d: f32| yaml_value(&det_yml, k).and_then(|v| v.parse().ok()).unwrap_or(d);
        let dict = char_dict(&rec_yml);
        if dict.is_empty() {
            return Err("rec.yml has no character_dict".into());
        }
        let chars = std::iter::once(String::new()).chain(dict).chain(std::iter::once(" ".to_string())).collect();
        Ok(Paddle { det: onnx("det.onnx")?, det_cfg: (num("thresh", 0.3), num("box_thresh", 0.6), num("unclip_ratio", 1.5)), rec: onnx("rec.onnx")?, chars, ori: onnx("ori.onnx")? })
    }

    /// Read every word on the page image. Boxes are in the image's own pixels.
    pub fn recognize(&self, img: &Image) -> crate::Result<Vec<Word>> {
        // Quarter turns clockwise that make the page upright.
        let turns = self.page_turns(img)?;
        let upright = if turns == 0 { Image { width: img.width, height: img.height, rgba: img.rgba.clone() } } else { rotate_cw(img, 90 * turns) };
        let lines = self.detect(&upright)?;
        let mut words = Vec::new();
        for batch in batches(&lines) {
            for (line, text_words) in self.read(&upright, &lines, &batch)? {
                for (s0, s1, text) in text_words {
                    // The word's box: the corners of its stretch of the line, back in the unturned image.
                    let corners = [(s0, 0.0), (s1, 0.0), (s1, 1.0), (s0, 1.0)].map(|(s, t)| unturn(lines[line].at(s, t), turns, img.width, img.height));
                    let (x0, x1) = corners.iter().fold((f32::MAX, f32::MIN), |a, c| (a.0.min(c.0), a.1.max(c.0)));
                    let (y0, y1) = corners.iter().fold((f32::MAX, f32::MIN), |a, c| (a.0.min(c.1), a.1.max(c.1)));
                    words.push(Word { text, rect: [x0, y0, x1 - x0, y1 - y0] });
                }
            }
        }
        Ok(words)
    }

    /// How many quarter turns clockwise bring the page upright (0 when unsure).
    fn page_turns(&self, img: &Image) -> crate::Result<i64> {
        // Scale the short side to 256, take the centre 224 x 224 (as PaddleX does).
        let (w, h) = (img.width as f32, img.height as f32);
        let k = 256.0 / w.min(h);
        let (rw, rh) = ((w * k).round().max(224.0), (h * k).round().max(224.0));
        let (ox, oy) = ((rw - 224.0) / 2.0, (rh - 224.0) / 2.0);
        let mut data = vec![0f32; 3 * 224 * 224];
        for y in 0..224 {
            for x in 0..224 {
                let px = sample(img, (x as f32 + ox + 0.5) * w / rw, (y as f32 + oy + 0.5) * h / rh);
                for c in 0..3 {
                    data[c * 224 * 224 + y * 224 + x] = (px[2 - c] / 255.0 - MEAN[c]) / STD[c]; // the models want BGR
                }
            }
        }
        let out = self.ori.run_one(NdTensor::from_data([1, 3, 224, 224], data).view().into(), None).map_err(err)?;
        let probs: NdTensor<f32, 2> = out.try_into().map_err(|_| "orientation output")?;
        let (best, p) = probs.iter().copied().enumerate().fold((0, f32::MIN), |a, (i, p)| if p > a.1 { (i, p) } else { a });
        // Label k means the content is turned k quarter turns clockwise; turn it back.
        Ok(if p >= ORI_SURE { (4 - best as i64 % 4) % 4 } else { 0 })
    }

    fn detect(&self, img: &Image) -> crate::Result<Vec<Line>> {
        let (w, h) = (img.width as f32, img.height as f32);
        let long = w.max(h);
        let mut scale = (DET_MAX_SIDE / long).min(2.0);
        if long * scale < DET_MIN_SIDE {
            scale = (DET_MIN_SIDE / long).min(2.0);
        }
        // The network wants sides that are multiples of 32.
        let (nw, nh) = ((((w * scale) / 32.0).round() as usize).max(1) * 32, (((h * scale) / 32.0).round() as usize).max(1) * 32);
        let plane = nw * nh;
        let mut data = vec![0f32; 3 * plane];
        for y in 0..nh {
            for x in 0..nw {
                let px = sample(img, (x as f32 + 0.5) * w / nw as f32, (y as f32 + 0.5) * h / nh as f32);
                for c in 0..3 {
                    data[c * plane + y * nw + x] = (px[2 - c] / 255.0 - MEAN[c]) / STD[c];
                }
            }
        }
        let out = self.det.run_one(NdTensor::from_data([1, 3, nh, nw], data).view().into(), None).map_err(err)?;
        let prob: NdTensor<f32, 4> = out.try_into().map_err(|_| "detection output")?;
        let prob: Vec<f32> = prob.iter().copied().collect();
        let (sx, sy) = (w / nw as f32, h / nh as f32);
        let (thresh, box_thresh, unclip) = self.det_cfg;
        let mut found = ocr_detect::lines(&prob, nw, nh, thresh, box_thresh, unclip);
        for l in &mut found {
            // Back to the image's own pixels. The axes scale by different amounts only if the page was squeezed, which it is not.
            l.centre = (l.centre.0 * sx, l.centre.1 * sy);
            l.len *= if l.dir.0.abs() > 0.5 { sx } else { sy };
            l.thick *= if l.dir.0.abs() > 0.5 { sy } else { sx };
        }
        // Reading order: top to bottom, then left to right within a row of similar height.
        found.sort_by(|a, b| (a.centre.1 / a.thick.max(1.0)).round().total_cmp(&(b.centre.1 / b.thick.max(1.0)).round()).then(a.centre.0.total_cmp(&b.centre.0)));
        Ok(found)
    }

    /// Read the lines in `batch` (indices into `lines`): for each, its words as (start, end along the line, text).
    fn read(&self, img: &Image, lines: &[Line], batch: &[usize]) -> crate::Result<Vec<(usize, Vec<(f32, f32, String)>)>> {
        let widths: Vec<usize> = batch.iter().map(|&i| line_width(&lines[i])).collect();
        let bw = widths.iter().copied().max().unwrap_or(0).max(64).div_ceil(8) * 8;
        let item = 3 * REC_H * bw;
        let mut data = vec![0f32; batch.len() * item];
        for (k, &i) in batch.iter().enumerate() {
            let l = &lines[i];
            let buf = &mut data[k * item..(k + 1) * item];
            for v in 0..REC_H {
                for u in 0..widths[k] {
                    let px = sample_at(img, l, (u as f32 + 0.5) / widths[k] as f32, (v as f32 + 0.5) / REC_H as f32);
                    for c in 0..3 {
                        buf[c * REC_H * bw + v * bw + u] = (px[2 - c] / 255.0 - 0.5) / 0.5;
                    }
                }
            }
        }
        let out = self.rec.run_one(NdTensor::from_data([batch.len(), 3, REC_H, bw], data).view().into(), None).map_err(err)?;
        let out: NdTensor<f32, 3> = out.try_into().map_err(|_| "recognition output")?;
        let [_, steps, classes] = out.shape();
        if classes != self.chars.len() {
            return Err(format!("recogniser has {classes} classes but the dictionary has {}", self.chars.len()).into());
        }
        let flat: Vec<f32> = out.iter().copied().collect();
        Ok(batch
            .iter()
            .enumerate()
            .map(|(k, &i)| {
                let probs = &flat[k * steps * classes..(k + 1) * steps * classes];
                // How far along the line one output step is.
                let step = bw as f32 / steps as f32 / widths[k] as f32;
                (i, self.words(probs, steps, classes, step))
            })
            .collect())
    }

    /// Greedy CTC decode: take the likeliest class at each step, drop blanks and repeats, split at spaces.
    fn words(&self, probs: &[f32], steps: usize, classes: usize, step: f32) -> Vec<(f32, f32, String)> {
        let space = classes - 1;
        let mut picked: Vec<(usize, f32)> = Vec::new(); // (class, position along the line)
        let mut prev = 0;
        for t in 0..steps {
            let row = &probs[t * classes..(t + 1) * classes];
            let c = row.iter().enumerate().fold((0, f32::MIN), |a, (i, &p)| if p > a.1 { (i, p) } else { a }).0;
            if c != 0 && c != prev {
                picked.push((c, (t as f32 + 0.5) * step));
            }
            prev = c;
        }
        // Half a typical character pitch pads each word's box on both ends.
        let mut gaps: Vec<f32> = picked.windows(2).filter(|w| w[0].0 != space && w[1].0 != space).map(|w| w[1].1 - w[0].1).collect();
        gaps.sort_by(f32::total_cmp);
        let half = gaps.get(gaps.len() / 2).copied().unwrap_or(0.02) / 2.0;
        let mut words = Vec::new();
        let mut cur: Vec<(usize, f32)> = Vec::new();
        let mut flush = |cur: &mut Vec<(usize, f32)>| {
            if let (Some(f), Some(l)) = (cur.first(), cur.last()) {
                words.push(((f.1 - half).max(0.0), (l.1 + half).min(1.0), cur.iter().map(|c| self.chars[c.0].as_str()).collect::<String>()));
            }
            cur.clear();
        };
        for p in picked {
            if p.0 == space {
                flush(&mut cur);
            } else {
                cur.push(p);
            }
        }
        flush(&mut cur);
        words
    }
}

/// Columns a line takes at the recogniser's height.
fn line_width(l: &Line) -> usize {
    ((REC_H as f32 * l.len / l.thick.max(1.0)).round() as usize).clamp(16, 4000)
}

/// Group line indices into recogniser calls: similar widths together (less padding), bounded in size.
fn batches(lines: &[Line]) -> Vec<Vec<usize>> {
    let mut order: Vec<usize> = (0..lines.len()).collect();
    order.sort_by_key(|&i| line_width(&lines[i]));
    let mut out: Vec<Vec<usize>> = Vec::new();
    for i in order {
        let bw = line_width(&lines[i]).max(64).div_ceil(8) * 8;
        match out.last_mut() {
            Some(b) if b.len() < REC_BATCH && (b.len() + 1) * bw <= REC_BATCH_COLS => b.push(i),
            _ => out.push(vec![i]),
        }
    }
    out
}

/// Map a point in the upright image back into the original, which was turned `turns` quarter turns clockwise to get upright.
fn unturn(mut p: (f32, f32), turns: i64, w: usize, h: usize) -> (f32, f32) {
    for step in (0..turns).rev() {
        // The image before this step was h tall if an odd number of turns came before it, else w wide.
        let before_h = if step % 2 == 0 { h } else { w } as f32;
        p = (p.1, before_h - p.0);
    }
    p
}

/// Colour at a fractional position, bilinear, clamped to the image. Returns R, G, B in 0..255.
fn sample(img: &Image, x: f32, y: f32) -> [f32; 3] {
    let (x, y) = ((x - 0.5).clamp(0.0, img.width as f32 - 1.0), (y - 0.5).clamp(0.0, img.height as f32 - 1.0));
    let (x0, y0) = (x as usize, y as usize);
    let (x1, y1) = ((x0 + 1).min(img.width - 1), (y0 + 1).min(img.height - 1));
    let (fx, fy) = (x - x0 as f32, y - y0 as f32);
    let at = |xx: usize, yy: usize, c: usize| img.rgba[(yy * img.width + xx) * 4 + c] as f32;
    let mut out = [0.0; 3];
    for (c, o) in out.iter_mut().enumerate() {
        *o = (at(x0, y0, c) * (1.0 - fx) + at(x1, y0, c) * fx) * (1.0 - fy) + (at(x0, y1, c) * (1.0 - fx) + at(x1, y1, c) * fx) * fy;
    }
    out
}

fn sample_at(img: &Image, l: &Line, s: f32, t: f32) -> [f32; 3] {
    let p = l.at(s, t);
    sample(img, p.0, p.1)
}

// ---- inference.yml: the few values we need, read without a YAML library ----

fn yaml_value(yml: &str, key: &str) -> Option<String> {
    let pat = format!("{key}:");
    yml.lines().find_map(|l| l.trim_start().strip_prefix(&pat).map(|v| scalar(v.trim())))
}

fn char_dict(yml: &str) -> Vec<String> {
    let mut lines = yml.lines().skip_while(|l| !l.trim_start().starts_with("character_dict:")).skip(1);
    let mut out = Vec::new();
    for l in lines.by_ref() {
        let t = l.trim_start();
        match t.strip_prefix("- ") {
            Some(v) => out.push(scalar(v)),
            None if t == "-" => out.push(String::new()),
            None => break,
        }
    }
    out
}

/// A YAML scalar: plain, 'single quoted' ('' is a quote) or "double quoted" (with \n \t \uXXXX \xXX).
fn scalar(s: &str) -> String {
    let t = s.trim_end();
    let inner = |q: char| t.len() >= 2 && t.starts_with(q) && t.ends_with(q);
    if inner('\'') {
        return t[1..t.len() - 1].replace("''", "'");
    }
    if !inner('"') {
        return t.to_string();
    }
    let (mut out, mut it) = (String::new(), t[1..t.len() - 1].chars());
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match it.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some(k @ ('u' | 'x')) => {
                let hex: String = it.by_ref().take(if k == 'u' { 4 } else { 2 }).collect();
                out.extend(u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32));
            }
            Some(o) => out.push(o),
            None => {}
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn yaml_scalars_and_the_character_list_are_read() {
        assert_eq!(scalar("'it''s'"), "it's");
        assert_eq!(scalar("\"a\\u00e9\\n\""), "aé\n");
        assert_eq!(yaml_value("PostProcess:\n  box_thresh: 0.45\n  thresh: 0.2\n", "thresh").as_deref(), Some("0.2"));
        assert_eq!(char_dict("x: 1\n  character_dict:\n  - a\n  - '''\n  - \"\\u4e2d\"\n  other: 2\n"), ["a", "'", "中"]);
    }

    #[test]
    fn a_point_in_a_turned_image_maps_back_to_where_it_was() {
        let (w, h) = (30usize, 20usize);
        let src = Image { width: w, height: h, rgba: vec![0; w * h * 4] };
        for turns in 1..4 {
            let turned = rotate_cw(&src, 90 * turns);
            // The top-left source pixel's centre ends up somewhere in the turned image; mapping it back finds it.
            let moved = match turns {
                1 => (h as f32 - 0.5, 0.5),
                2 => (w as f32 - 0.5, h as f32 - 0.5),
                _ => (0.5, w as f32 - 0.5),
            };
            let back = unturn(moved, turns, w, h);
            assert!((back.0 - 0.5).abs() < 1e-3 && (back.1 - 0.5).abs() < 1e-3, "turns {turns}: {back:?} ({}x{})", turned.width, turned.height);
        }
    }
}

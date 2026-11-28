//! Image work for Your People, with no engine or UI code: turning pen
//! strokes into a picture, reading and writing PNGs, and cutting the painted
//! creature out of its paper to make a map icon.

/// Side of the square sketch sent to the painter (SD 1.5's native size).
pub const SKETCH_PX: usize = 512;
/// The longest side of a map icon, in pixels.
pub const ICON_PX: usize = 128;

/// One pen (or eraser) stroke. Points are in 0–1 canvas coordinates, so the
/// drawing doesn't depend on how big the canvas is on screen.
// Rust: deriving Clone lets the undo history copy strokes; Debug allows {:?} printing in tests.
#[derive(Clone, Debug)]
pub struct Stroke {
    pub pts: Vec<[f32; 2]>,
    /// Pen width as a fraction of the canvas side.
    pub width: f32,
    pub erase: bool,
}

/// Renders strokes in order onto a white `size`×`size` greyscale image (0 = black ink).
pub fn rasterize(strokes: &[Stroke], size: usize) -> Vec<u8> {
    let mut img = vec![255u8; size * size];
    let s = size as f32;
    for st in strokes {
        let r = (st.width * s / 2.0).max(0.7);
        let ink = if st.erase { 255 } else { 0 };
        // Rust: `windows(2)` yields overlapping pairs [a, b], [b, c], ... — each one a segment of the stroke.
        let segments: Vec<([f32; 2], [f32; 2])> = if st.pts.len() == 1 {
            vec![(st.pts[0], st.pts[0])]
        } else {
            st.pts.windows(2).map(|w| (w[0], w[1])).collect()
        };
        for (a, b) in segments {
            let (ax, ay, bx, by) = (a[0] * s, a[1] * s, b[0] * s, b[1] * s);
            // Only the pixels in the segment's bounding box (plus the pen radius) can be touched.
            let x0 = (ax.min(bx) - r - 1.0).floor().max(0.0) as usize;
            let x1 = ((ax.max(bx) + r + 1.0).ceil() as usize).min(size - 1);
            let y0 = (ay.min(by) - r - 1.0).floor().max(0.0) as usize;
            let y1 = ((ay.max(by) + r + 1.0).ceil() as usize).min(size - 1);
            for y in y0..=y1 {
                for x in x0..=x1 {
                    let d = dist_to_segment(x as f32 + 0.5, y as f32 + 0.5, ax, ay, bx, by);
                    // Anti-aliased edge: full ink inside the radius, fading over one pixel.
                    let cover = (r + 0.5 - d).clamp(0.0, 1.0);
                    if cover > 0.0 {
                        let p = &mut img[y * size + x];
                        // Rust: `*p` reads and writes through the &mut u8 reference into the image.
                        *p = (*p as f32 + (ink as f32 - *p as f32) * cover).round() as u8;
                    }
                }
            }
        }
    }
    img
}

// Distance from point (px, py) to the segment a–b.
fn dist_to_segment(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let (dx, dy) = (bx - ax, by - ay);
    let len2 = dx * dx + dy * dy;
    // Position of the closest point along the segment, 0 at a and 1 at b.
    let t = if len2 > 0.0 { (((px - ax) * dx + (py - ay) * dy) / len2).clamp(0.0, 1.0) } else { 0.0 };
    let (cx, cy) = (ax + t * dx, ay + t * dy);
    ((px - cx).powi(2) + (py - cy).powi(2)).sqrt()
}

/// Whether anything has been drawn (some pixel noticeably darker than paper).
pub fn has_ink(gray: &[u8]) -> bool {
    gray.iter().any(|&v| v < 128)
}

/// Encodes an image as PNG. `channels` is 1 (grey) or 4 (RGBA).
pub fn encode_png(px: &[u8], w: usize, h: usize, channels: usize) -> Vec<u8> {
    let mut out = Vec::new();
    // Rust: a block scopes the encoder, which mutably borrows `out`; the borrow ends at the closing brace so `out` can be returned.
    {
        let mut enc = png::Encoder::new(&mut out, w as u32, h as u32);
        enc.set_color(if channels == 1 { png::ColorType::Grayscale } else { png::ColorType::Rgba });
        enc.set_depth(png::BitDepth::Eight);
        // Rust: `expect` panics with this message on error; writing to a Vec in memory can't fail.
        let mut writer = enc.write_header().expect("PNG header");
        writer.write_image_data(px).expect("PNG data");
    }
    out
}

/// Decodes any PNG into 8-bit RGBA: (width, height, pixels).
// Rust: Result<T, String> carries either the image or a readable error message.
pub fn decode_png(bytes: &[u8]) -> Result<(usize, usize, Vec<u8>), String> {
    // Rust: std::io::Cursor wraps a byte slice so it can be read (and seeked) like a file.
    let mut dec = png::Decoder::new(std::io::Cursor::new(bytes));
    // Expand palettes and low bit depths, and reduce 16-bit to 8-bit.
    dec.set_transformations(png::Transformations::normalize_to_color8());
    // Rust: map_err converts the png crate's error into our String error, so `?` can return it.
    let mut reader = dec.read_info().map_err(|e| e.to_string())?;
    let size = reader.output_buffer_size().ok_or("image too large")?;
    let mut buf = vec![0u8; size];
    let info = reader.next_frame(&mut buf).map_err(|e| e.to_string())?;
    let (w, h) = (info.width as usize, info.height as usize);
    buf.truncate(info.buffer_size());
    // Rust: match on the colour type to convert each layout to RGBA.
    let rgba: Vec<u8> = match info.color_type {
        png::ColorType::Rgba => buf,
        // Rust: chunks_exact(n) walks the buffer n bytes (one pixel) at a time; flat_map joins the per-pixel arrays into one stream.
        png::ColorType::Rgb => buf.as_chunks::<3>().0.iter().flat_map(|p| [p[0], p[1], p[2], 255]).collect(),
        png::ColorType::Grayscale => buf.iter().flat_map(|&v| [v, v, v, 255]).collect(),
        png::ColorType::GrayscaleAlpha => buf.as_chunks::<2>().0.iter().flat_map(|p| [p[0], p[0], p[0], p[1]]).collect(),
        // Palettes are expanded to RGB(A) by the transformation above.
        png::ColorType::Indexed => return Err("unexpected palette image".into()),
    };
    Ok((w, h, rgba))
}

/// The cream paper the field-guide plates are painted on.
pub const PAPER: [u8; 3] = [241, 233, 214];
/// Sepia ink for a sketch shown as its own portrait.
const INK: [u8; 3] = [58, 42, 30];

/// A portrait made from the sketch itself (when the painter isn't available):
/// the lines in sepia ink on cream paper with a faint grain.
pub fn sketch_portrait(gray: &[u8], size: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(size * size * 4);
    for (i, &v) in gray.iter().enumerate() {
        // Ink amount from how dark the sketch pixel is.
        let ink = 1.0 - v as f32 / 255.0;
        // A tiny deterministic grain, so the paper doesn't look flat.
        let grain = ((i as u32).wrapping_mul(2_654_435_761) >> 28) as f32 - 7.5;
        for c in 0..3 {
            let paper = PAPER[c] as f32 + grain * 0.6;
            out.push((paper + (INK[c] as f32 - paper) * ink).round().clamp(0.0, 255.0) as u8);
        }
        out.push(255);
    }
    out
}

/// A creature cut out of its portrait.
pub struct Cutout {
    /// RGBA with a transparent background, cropped to the creature (longest side ICON_PX).
    pub rgba: Vec<u8>,
    pub w: usize,
    pub h: usize,
    /// The creature's main colour (lines left out), for range maps and swatches.
    pub color: [u8; 3],
}

/// Cuts the creature out of a portrait painted on plain paper.
///
/// 1. The paper colour is the median colour of the image's border.
/// 2. Pixels clearly different from it are "creature"; small gaps between them
///    are bridged by growing that set by a few pixels.
/// 3. Paper is everything reachable from the border without crossing the
///    creature (a flood fill), so pale patches inside the creature — a white
///    belly, say — stay part of it.
/// 4. Only the big pieces are kept, so stray specks of paint are dropped.
pub fn cut_out(rgba: &[u8], w: usize, h: usize) -> Option<Cutout> {
    let n = w * h;
    if rgba.len() != n * 4 || n == 0 {
        return None;
    }
    let paper = border_median(rgba, w, h);
    // How different each pixel is from the paper.
    let diff = |i: usize| -> f32 {
        // Rust: (0..3).map(...).sum::<f32>() adds the squared differences of the three channels.
        (0..3).map(|c| (rgba[i * 4 + c] as f32 - paper[c] as f32).powi(2)).sum::<f32>().sqrt()
    };
    let ink: Vec<bool> = (0..n).map(|i| diff(i) > 34.0).collect();
    // Grow the ink by GAP pixels so the flood can't slip through gaps of up to 2×GAP in an outline.
    const GAP: usize = 3;
    let grown = dilate(&ink, w, h, GAP);
    // Flood the paper in from the border.
    let mut paper_mask = vec![false; n];
    let mut stack: Vec<usize> = Vec::new();
    for x in 0..w {
        stack.push(x);
        stack.push((h - 1) * w + x);
    }
    for y in 0..h {
        stack.push(y * w);
        stack.push(y * w + w - 1);
    }
    // Rust: `while let Some(i) = stack.pop()` runs until the stack is empty (a depth-first flood fill).
    while let Some(i) = stack.pop() {
        if paper_mask[i] || grown[i] {
            continue;
        }
        paper_mask[i] = true;
        let (x, y) = (i % w, i / w);
        if x > 0 {
            stack.push(i - 1);
        }
        if x + 1 < w {
            stack.push(i + 1);
        }
        if y > 0 {
            stack.push(i - w);
        }
        if y + 1 < h {
            stack.push(i + w);
        }
    }
    // The creature: not paper, shrunk back by the amount it was grown.
    // Rust: `.iter().map(|&p| !p)` flips every flag; collect builds the new Vec<bool>.
    let body: Vec<bool> = paper_mask.iter().map(|&p| !p).collect();
    let body = erode(&body, w, h, GAP);
    let body = keep_big_pieces(&body, w, h, 0.15);

    // Bounding box of what's left.
    let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0usize, 0usize);
    let mut count = 0usize;
    // Rust: `(i, &b)` destructures each (index, &bool) pair from enumerate().
    for (i, &b) in body.iter().enumerate() {
        if b {
            let (x, y) = (i % w, i / w);
            x0 = x0.min(x);
            x1 = x1.max(x);
            y0 = y0.min(y);
            y1 = y1.max(y);
            count += 1;
        }
    }
    // Nothing (or almost nothing) found: no usable icon.
    if count < 30 {
        return None;
    }
    // Main colour: the average of the creature's pixels, leaving out dark ink lines.
    let (mut sum, mut k) = ([0.0f64; 3], 0.0f64);
    for i in 0..n {
        if body[i] {
            let p = &rgba[i * 4..i * 4 + 3];
            let lum = 0.3 * p[0] as f64 + 0.59 * p[1] as f64 + 0.11 * p[2] as f64;
            if lum > 70.0 {
                for c in 0..3 {
                    sum[c] += p[c] as f64;
                }
                k += 1.0;
            }
        }
    }
    let color = if k > 0.0 { [(sum[0] / k) as u8, (sum[1] / k) as u8, (sum[2] / k) as u8] } else { [120, 100, 80] };

    // Soft edge: alpha is the share of a 3×3 neighbourhood that is creature.
    let alpha: Vec<f32> = (0..n)
        .map(|i| {
            let (x, y) = ((i % w) as isize, (i / w) as isize);
            let mut a = 0.0;
            for dy in -1..=1 {
                for dx in -1..=1 {
                    let (xx, yy) = (x + dx, y + dy);
                    if xx >= 0 && yy >= 0 && (xx as usize) < w && (yy as usize) < h && body[yy as usize * w + xx as usize] {
                        a += 1.0 / 9.0;
                    }
                }
            }
            a
        })
        .collect();

    // Crop with a small margin, then shrink so the longest side is ICON_PX.
    let m = 3;
    let (cx0, cy0) = (x0.saturating_sub(m), y0.saturating_sub(m));
    let (cx1, cy1) = ((x1 + m).min(w - 1), (y1 + m).min(h - 1));
    let (cw, ch) = (cx1 - cx0 + 1, cy1 - cy0 + 1);
    let scale = (ICON_PX as f32 / cw.max(ch) as f32).min(1.0);
    let (ow, oh) = (((cw as f32 * scale).round() as usize).max(1), ((ch as f32 * scale).round() as usize).max(1));
    let mut out = vec![0u8; ow * oh * 4];
    for oy in 0..oh {
        for ox in 0..ow {
            // Average the source pixels this output pixel covers, weighting colour by alpha
            // ("premultiplied"), so paper colour doesn't bleed into the soft edge.
            let sx0 = cx0 + ox * cw / ow;
            let sx1 = (cx0 + (ox + 1) * cw / ow).max(sx0 + 1);
            let sy0 = cy0 + oy * ch / oh;
            let sy1 = (cy0 + (oy + 1) * ch / oh).max(sy0 + 1);
            let (mut acc, mut asum, mut cnt) = ([0.0f32; 3], 0.0f32, 0.0f32);
            for sy in sy0..sy1 {
                for sx in sx0..sx1 {
                    let i = sy * w + sx;
                    let a = alpha[i];
                    for c in 0..3 {
                        acc[c] += rgba[i * 4 + c] as f32 * a;
                    }
                    asum += a;
                    cnt += 1.0;
                }
            }
            let o = (oy * ow + ox) * 4;
            if asum > 0.0 {
                for c in 0..3 {
                    out[o + c] = (acc[c] / asum).round() as u8;
                }
                out[o + 3] = (asum / cnt * 255.0).round() as u8;
            }
        }
    }
    Some(Cutout { rgba: out, w: ow, h: oh, color })
}

// Median colour of a 4-pixel frame around the image (robust to a creature touching the edge).
fn border_median(rgba: &[u8], w: usize, h: usize) -> [u8; 3] {
    let mut ch: [Vec<u8>; 3] = [Vec::new(), Vec::new(), Vec::new()];
    let f = 4.min(w / 2).min(h / 2).max(1);
    for y in 0..h {
        for x in 0..w {
            if x < f || y < f || x >= w - f || y >= h - f {
                for c in 0..3 {
                    ch[c].push(rgba[(y * w + x) * 4 + c]);
                }
            }
        }
    }
    // Rust: `.map(...)` on a fixed-size array returns a new array; sort_unstable is fine for plain numbers.
    ch.map(|mut v| {
        v.sort_unstable();
        v[v.len() / 2]
    })
}

// Grows a mask by `r` pixels (a square neighbourhood), done as separate row and column passes.
fn dilate(m: &[bool], w: usize, h: usize, r: usize) -> Vec<bool> {
    let mut rows = vec![false; m.len()];
    for y in 0..h {
        for x in 0..w {
            let (a, b) = (x.saturating_sub(r), (x + r).min(w - 1));
            rows[y * w + x] = (a..=b).any(|xx| m[y * w + xx]);
        }
    }
    let mut out = vec![false; m.len()];
    for y in 0..h {
        for x in 0..w {
            let (a, b) = (y.saturating_sub(r), (y + r).min(h - 1));
            out[y * w + x] = (a..=b).any(|yy| rows[yy * w + x]);
        }
    }
    out
}

// Shrinks a mask by `r` pixels: the opposite of dilate (grow the background instead).
fn erode(m: &[bool], w: usize, h: usize, r: usize) -> Vec<bool> {
    let inv: Vec<bool> = m.iter().map(|&v| !v).collect();
    dilate(&inv, w, h, r).into_iter().map(|v| !v).collect()
}

// Keeps connected pieces at least `frac` the size of the biggest one.
fn keep_big_pieces(m: &[bool], w: usize, h: usize, frac: f32) -> Vec<bool> {
    // Label each piece with a number (0 = none), measuring its size as we go.
    let mut label = vec![0u32; m.len()];
    let mut sizes: Vec<usize> = vec![0];
    let mut stack = Vec::new();
    for start in 0..m.len() {
        if !m[start] || label[start] != 0 {
            continue;
        }
        let id = sizes.len() as u32;
        sizes.push(0);
        stack.push(start);
        label[start] = id;
        while let Some(i) = stack.pop() {
            sizes[id as usize] += 1;
            let (x, y) = (i % w, i / w);
            // Rust: an array of Option<usize> neighbours; `flatten()` skips the None ones at the image edge.
            let nbs = [
                (x > 0).then(|| i - 1),
                (x + 1 < w).then(|| i + 1),
                (y > 0).then(|| i - w),
                (y + 1 < h).then(|| i + w),
            ];
            for j in nbs.into_iter().flatten() {
                if m[j] && label[j] == 0 {
                    label[j] = id;
                    stack.push(j);
                }
            }
        }
    }
    let biggest = sizes.iter().copied().max().unwrap_or(0);
    let min = (biggest as f32 * frac) as usize;
    label.iter().map(|&l| l != 0 && sizes[l as usize] >= min.max(1)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    // A filled disc of `col` on paper, with a speck of paint in a corner.
    fn disc_on_paper(size: usize, col: [u8; 3]) -> Vec<u8> {
        let mut px = Vec::new();
        for y in 0..size {
            for x in 0..size {
                let (dx, dy) = (x as f32 - size as f32 / 2.0, y as f32 - size as f32 / 2.0);
                let c = if dx * dx + dy * dy < (size as f32 * 0.25).powi(2) || (x == 10 && y == 10) { col } else { PAPER };
                px.extend_from_slice(&[c[0], c[1], c[2], 255]);
            }
        }
        px
    }

    #[test]
    fn cut_out_finds_the_creature_and_drops_specks() {
        let size = 200;
        let c = cut_out(&disc_on_paper(size, [90, 140, 60]), size, size).expect("cut out");
        // The disc is half the image wide; with the margin the crop is a little bigger, and square.
        assert!(c.w.abs_diff(c.h) <= 1, "{}×{}", c.w, c.h);
        assert!((100..=110).contains(&c.w), "width {}", c.w);
        // Corners are transparent, the middle opaque and green.
        assert_eq!(c.rgba[3], 0);
        let mid = (c.h / 2 * c.w + c.w / 2) * 4;
        assert_eq!(c.rgba[mid + 3], 255);
        assert_eq!(&c.rgba[mid..mid + 3], &[90, 140, 60]);
        assert_eq!(c.color, [90, 140, 60]);
    }

    #[test]
    fn hollow_outline_is_filled() {
        // A ring outline with a small gap (a couple of pixels, as a quick drawing has):
        // the inside still counts as the creature.
        let strokes = vec![Stroke {
            pts: (0..=60).map(|k| {
                let a = k as f32 / 60.0 * 6.2;
                [0.5 + 0.3 * a.cos(), 0.5 + 0.3 * a.sin()]
            }).collect(),
            width: 0.02,
            erase: false,
        }];
        let gray = rasterize(&strokes, 256);
        assert!(has_ink(&gray));
        let rgba = sketch_portrait(&gray, 256);
        let c = cut_out(&rgba, 256, 256).expect("cut out");
        let mid = (c.h / 2 * c.w + c.w / 2) * 4;
        assert_eq!(c.rgba[mid + 3], 255, "the inside of the outline should be opaque");
    }

    #[test]
    fn png_roundtrip_and_eraser() {
        let mut strokes = vec![Stroke { pts: vec![[0.1, 0.5], [0.9, 0.5]], width: 0.05, erase: false }];
        let gray = rasterize(&strokes, 64);
        assert!(gray[32 * 64 + 32] < 10, "line drawn");
        // Erasing over the same line leaves blank paper.
        strokes.push(Stroke { pts: vec![[0.0, 0.5], [1.0, 0.5]], width: 0.2, erase: true });
        assert!(!has_ink(&rasterize(&strokes, 64)));
        let png = encode_png(&gray, 64, 64, 1);
        let (w, h, rgba) = decode_png(&png).unwrap();
        assert_eq!((w, h), (64, 64));
        assert_eq!(rgba[(32 * 64 + 32) * 4], gray[32 * 64 + 32]);
    }
}

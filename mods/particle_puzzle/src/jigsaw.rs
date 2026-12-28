//! Classic interlocking jigsaw piece geometry, image decoding, atlas baking and particle sampling.

use std::path::Path;

/// Extra margin on each side of a piece tile (as a fraction of one cell) to fit protruding tabs.
pub const PIECE_PAD: f32 = 0.28;

/// Sampled pixel point inside a piece, used for stage-1 particle convergence and stage-4 dissolve.
#[derive(Clone, Copy, Debug)]
pub struct ParticleSample {
    /// Local offset from piece center in `[-0.5 - PIECE_PAD, 0.5 + PIECE_PAD]` cell units.
    pub local_x: f32,
    pub local_y: f32,
    /// Packed `0x00RRGGBB` bright RGB color sampled from the image.
    pub rgb: u32,
}

/// Coarse pixel cell used only as an automatic fallback when custom textured pipelines are unavailable.
#[derive(Clone, Copy, Debug)]
pub struct FallbackCell {
    pub local_x: f32,
    pub local_y: f32,
    pub half_w: f32,
    pub half_h: f32,
    pub rgb: u32,
}

/// Baked geometry & texture metadata for one interlocking jigsaw piece.
#[derive(Clone, Debug)]
pub struct BakedPiece {
    pub col: u8,
    pub row: u8,
    /// UV rectangle inside the baked dynamic atlas `[u0, v0, u1, v1]`.
    pub uv: [f32; 4],
    /// Dominant vivid RGB color of this piece (for glow bursts & particle waterfalls).
    pub accent_rgb: u32,
    /// Sampled interior pixels for particle assembly & stardust dissolve.
    pub samples: Vec<ParticleSample>,
    /// Coarse mosaic cells for fallback rendering if custom GLSL pipeline is unavailable.
    pub fallback_cells: Vec<FallbackCell>,
}

/// Complete baked jigsaw atlas ready to upload as a dynamic texture and animate.
#[derive(Clone, Debug)]
pub struct BakedPuzzle {
    pub cols: u8,
    pub rows: u8,
    /// Aspect ratio `width / height` of the source image.
    pub aspect: f32,
    /// Atlas dimensions in pixels.
    pub atlas_w: u32,
    pub atlas_h: u32,
    /// Straight RGBA8 pixels for the individual interlocking pieces (`atlas_w * atlas_h * 4`).
    pub atlas_rgba: Vec<u8>,
    /// Seamless full picture dimensions (`<= 640px` per side) for post-assembly seam fade-out.
    pub full_w: u32,
    pub full_h: u32,
    pub full_rgba: Vec<u8>,
    pub pieces: Vec<BakedPiece>,
}

/// Generate a crisp 96x96 aspect-fitted thumbnail with subtle dark letterboxing for the settings UI.
pub fn bake_preview_thumbnail(path: Option<&Path>) -> (u32, u32, Vec<u8>) {
    const SIZE: u32 = 96;
    let Ok((sw, sh, srgba)) = load_source_rgba(path) else {
        return (SIZE, SIZE, vec![24u8; (SIZE * SIZE * 4) as usize]);
    };
    let mut out = vec![0u8; (SIZE * SIZE * 4) as usize];
    for p in out.chunks_exact_mut(4) {
        p[0] = 18;
        p[1] = 16;
        p[2] = 32;
        p[3] = 255;
    }
    let scale = (SIZE as f32 / sw as f32).min(SIZE as f32 / sh as f32);
    let dw = ((sw as f32 * scale).round() as u32).clamp(1, SIZE);
    let dh = ((sh as f32 * scale).round() as u32).clamp(1, SIZE);
    let ox = (SIZE - dw) / 2;
    let oy = (SIZE - dh) / 2;
    for y in 0..dh {
        for x in 0..dw {
            let u = (x as f32 + 0.5) / dw as f32;
            let v = (y as f32 + 0.5) / dh as f32;
            let c = sample_bilinear(&srgba, sw, sh, u, v);
            let dst = (((oy + y) * SIZE + (ox + x)) * 4) as usize;
            out[dst] = (c[0] * 255.0).round() as u8;
            out[dst + 1] = (c[1] * 255.0).round() as u8;
            out[dst + 2] = (c[2] * 255.0).round() as u8;
            out[dst + 3] = 255;
        }
    }
    (SIZE, SIZE, out)
}

/// Extract a vibrant dominant theme RGB (`0x00RRGGBB`) from an RGBA image so the ground
/// projector block emits ambient crystal motes matching the selected picture's mood!
pub fn extract_theme_rgb(rgba: &[u8]) -> u32 {
    let mut sum_r = 0.0_f64;
    let mut sum_g = 0.0_f64;
    let mut sum_b = 0.0_f64;
    let mut weight_total = 0.0_f64;

    let mut i = 0usize;
    while i + 3 < rgba.len() {
        let a = f64::from(rgba[i + 3]) / 255.0;
        if a > 0.35 {
            let r = f64::from(rgba[i]);
            let g = f64::from(rgba[i + 1]);
            let b = f64::from(rgba[i + 2]);
            let max_c = r.max(g).max(b);
            let min_c = r.min(g).min(b);
            let sat = (max_c - min_c) / 255.0;
            let luma = (0.299 * r + 0.587 * g + 0.114 * b) / 255.0;
            // Strongly favor vivid, mid-bright hues over washed-out white/gray/black backgrounds
            let w = a * (0.08 + sat * sat * 2.8) * (1.0 - (luma - 0.55).abs()).max(0.15);
            sum_r += r * w;
            sum_g += g * w;
            sum_b += b * w;
            weight_total += w;
        }
        i += 16; // stride 4 pixels for instant speed
    }

    if weight_total <= 0.01 {
        return 0xB8_8CFF;
    }
    let mut r = (sum_r / weight_total).clamp(0.0, 255.0);
    let mut g = (sum_g / weight_total).clamp(0.0, 255.0);
    let mut b = (sum_b / weight_total).clamp(0.0, 255.0);
    // Keep the ambient crystal glow luminous even for dark night photos
    let peak = r.max(g).max(b).max(1.0);
    if peak < 195.0 {
        let lift = 215.0 / peak;
        r = (r * lift).min(255.0);
        g = (g * lift).min(255.0);
        b = (b * lift).min(255.0);
    }
    ((r.round() as u32) << 16) | ((g.round() as u32) << 8) | (b.round() as u32)
}

/// Load a player image from disk (fast-downscaling huge >1024px camera photos to prevent
/// mobile OOM & slideshow stutter), or generate the built-in starry crowned fox art.
pub fn load_source_rgba(path: Option<&Path>) -> Result<(u32, u32, Vec<u8>), String> {
    if let Some(p) = path {
        let mut img = image::open(p).map_err(|e| format!("无法读取图片 {}: {e}", p.display()))?;
        if img.width() > 1024 || img.height() > 1024 {
            img = img.resize(1024, 1024, image::imageops::FilterType::Triangle);
        }
        let rgba = img.to_rgba8();
        let (w, h) = rgba.dimensions();
        if w == 0 || h == 0 {
            return Err("图片尺寸无效".to_owned());
        }
        return Ok((w, h, rgba.into_raw()));
    }
    Ok(generate_builtin_art(320, 240))
}

/// Deterministic edge sign (+1 tab out, -1 blank in) for an interior edge index.
fn edge_sign(seed: u32) -> f32 {
    let h = seed.wrapping_mul(2_654_435_761) ^ (seed >> 13);
    if (h & 1) == 0 { 1.0 } else { -1.0 }
}

/// Classic rounded jigsaw tab/blank boundary profile along an edge parameter `t` in `[0, 1]`.
/// Returns outward displacement in cell-width units (`0.0` along straight shoulders, up to
/// `+/- 0.22` at the rounded tab head, with a slight neck pinch around `t = 0.36` / `0.64`).
fn jigsaw_profile(t: f32, sign: f32) -> f32 {
    if sign == 0.0 {
        return 0.0;
    }
    let d = (t - 0.5).abs();
    if d >= 0.24 {
        return 0.0;
    }
    // Smooth neck dip then plump circular knob, matching classic jigsaw pieces.
    let bulb = if d < 0.135 {
        let u = d / 0.135;
        let dome = (1.0 - u * u).max(0.0).sqrt();
        0.07 + 0.145 * dome
    } else {
        // Smooth S-curve shoulder transitioning from neck into flat edge.
        let u = (d - 0.135) / (0.24 - 0.135);
        let s = 1.0 - (3.0 * u * u - 2.0 * u * u * u);
        0.07 * s * s
    };
    sign * bulb
}

/// Signed distance-like membership test for local coordinates `(lx, ly)` in `[-0.5-PAD, 0.5+PAD]`.
/// Returns positive inside the piece, negative outside; magnitude near the edge is approximate
/// cell-space distance for crisp anti-aliasing and luminous rim glow.
fn piece_signed_inset(lx: f32, ly: f32, top: f32, bottom: f32, left: f32, right: f32) -> f32 {
    let tx = (lx + 0.5).clamp(0.0, 1.0);
    let ty = (ly + 0.5).clamp(0.0, 1.0);

    // Distance inside each of the 4 jigsaw edges (positive = inside).
    let d_top = (ly + 0.5) + jigsaw_profile(tx, top);
    let d_bottom = (0.5 - ly) + jigsaw_profile(tx, bottom);
    let d_left = (lx + 0.5) + jigsaw_profile(ty, left);
    let d_right = (0.5 - lx) + jigsaw_profile(ty, right);

    // Also include circular bulbous knob test so rounded tabs don't pinch vertically.
    let mut best = d_top.min(d_bottom).min(d_left).min(d_right);

    // Outward tabs (+1) union smoothly with the base rectangle via a circular head.
    let tab_r = 0.125;
    let tab_center = 0.5 + 0.095;
    if top > 0.0 {
        let d = tab_r - ((lx * lx) + (ly + tab_center) * (ly + tab_center)).sqrt();
        best = best.max(d);
    }
    if bottom > 0.0 {
        let d = tab_r - ((lx * lx) + (ly - tab_center) * (ly - tab_center)).sqrt();
        best = best.max(d);
    }
    if left > 0.0 {
        let d = tab_r - ((lx + tab_center) * (lx + tab_center) + (ly * ly)).sqrt();
        best = best.max(d);
    }
    if right > 0.0 {
        let d = tab_r - ((lx - tab_center) * (lx - tab_center) + (ly * ly)).sqrt();
        best = best.max(d);
    }

    // Inward blanks (-1) carve the exact mirror circular notch so neighbors interlock seamlessly.
    let blank_center = 0.5 - 0.095;
    if top < 0.0 {
        let d = ((lx * lx) + (ly + blank_center) * (ly + blank_center)).sqrt() - tab_r;
        best = best.min(d);
    }
    if bottom < 0.0 {
        let d = ((lx * lx) + (ly - blank_center) * (ly - blank_center)).sqrt() - tab_r;
        best = best.min(d);
    }
    if left < 0.0 {
        let d = ((lx + blank_center) * (lx + blank_center) + (ly * ly)).sqrt() - tab_r;
        best = best.min(d);
    }
    if right < 0.0 {
        let d = ((lx - blank_center) * (lx - blank_center) + (ly * ly)).sqrt() - tab_r;
        best = best.min(d);
    }

    best
}

fn sample_bilinear(rgba: &[u8], w: u32, h: u32, u: f32, v: f32) -> [f32; 4] {
    let x = (u.clamp(0.0, 1.0) * (w.saturating_sub(1)) as f32).clamp(0.0, (w - 1) as f32);
    let y = (v.clamp(0.0, 1.0) * (h.saturating_sub(1)) as f32).clamp(0.0, (h - 1) as f32);
    let x0 = x.floor() as u32;
    let y0 = y.floor() as u32;
    let x1 = (x0 + 1).min(w - 1);
    let y1 = (y0 + 1).min(h - 1);
    let fx = x - x0 as f32;
    let fy = y - y0 as f32;

    let read = |px: u32, py: u32| -> [f32; 4] {
        let i = ((py * w + px) * 4) as usize;
        [
            f32::from(rgba[i]) / 255.0,
            f32::from(rgba[i + 1]) / 255.0,
            f32::from(rgba[i + 2]) / 255.0,
            f32::from(rgba[i + 3]) / 255.0,
        ]
    };

    let c00 = read(x0, y0);
    let c10 = read(x1, y0);
    let c01 = read(x0, y1);
    let c11 = read(x1, y1);
    let mut out = [0.0; 4];
    for ch in 0..4 {
        let top = c00[ch] + (c10[ch] - c00[ch]) * fx;
        let bot = c01[ch] + (c11[ch] - c01[ch]) * fx;
        out[ch] = top + (bot - top) * fy;
    }
    out
}

/// Cut `src_rgba` into `cols × rows` interlocking jigsaw pieces and bake them into one RGBA atlas.
pub fn bake_puzzle(
    src_w: u32,
    src_h: u32,
    src_rgba: &[u8],
    cols: u8,
    rows: u8,
    glow_border: bool,
) -> BakedPuzzle {
    let cols = cols.max(1);
    let rows = rows.max(1);
    let aspect = (src_w as f32 / src_h.max(1) as f32).clamp(0.35, 3.0);

    // Choose crisp tile resolution while keeping atlas <= 768 px per side for ultra-fast baking & upload.
    let tile_px = (768 / u32::from(cols.max(rows))).clamp(96, 192);
    let atlas_w = tile_px * u32::from(cols);
    let atlas_h = tile_px * u32::from(rows);
    let mut atlas_rgba = vec![0u8; (atlas_w * atlas_h * 4) as usize];

    let span = 1.0 + 2.0 * PIECE_PAD;
    let mut pieces = Vec::with_capacity(usize::from(cols) * usize::from(rows));

    for r in 0..rows {
        for c in 0..cols {
            // Shared edge signs: if piece A has +1 on its right edge, piece B to the right has -1
            // on its left edge, guaranteeing exact interlocking with zero gaps.
            let top = if r == 0 {
                0.0
            } else {
                -edge_sign(101 + u32::from(r - 1) * 31 + u32::from(c) * 17)
            };
            let bottom = if r + 1 == rows {
                0.0
            } else {
                edge_sign(101 + u32::from(r) * 31 + u32::from(c) * 17)
            };
            let left = if c == 0 {
                0.0
            } else {
                -edge_sign(709 + u32::from(r) * 29 + u32::from(c - 1) * 43)
            };
            let right = if c + 1 == cols {
                0.0
            } else {
                edge_sign(709 + u32::from(r) * 29 + u32::from(c) * 43)
            };

            let base_x = u32::from(c) * tile_px;
            let base_y = u32::from(r) * tile_px;

            let mut sum_r = 0.0_f64;
            let mut sum_g = 0.0_f64;
            let mut sum_b = 0.0_f64;
            let mut count = 0.0_f64;

            // Leave a 2px transparent gutter inside each tile to avoid linear-filtering bleed.
            let inner = (tile_px - 4) as f32;
            for py in 0..tile_px {
                for px in 0..tile_px {
                    let fx = (px as f32 - 2.0 + 0.5) / inner;
                    let fy = (py as f32 - 2.0 + 0.5) / inner;
                    if !(0.0..=1.0).contains(&fx) || !(0.0..=1.0).contains(&fy) {
                        continue;
                    }
                    let lx = (fx - 0.5) * span;
                    let ly = (fy - 0.5) * span;
                    let inset = piece_signed_inset(lx, ly, top, bottom, left, right);
                    if inset <= -0.015 {
                        continue;
                    }
                    let mask = ((inset + 0.015) / 0.03).clamp(0.0, 1.0);
                    let u = (f32::from(c) + 0.5 + lx) / f32::from(cols);
                    let v = (f32::from(r) + 0.5 + ly) / f32::from(rows);
                    let mut col = sample_bilinear(src_rgba, src_w, src_h, u, v);
                    if glow_border && inset < 0.045 {
                        // Subtle bright rim glow along the puzzle contour, matching the starry showcase.
                        let rim = (1.0 - (inset.max(0.0) / 0.045)).clamp(0.0, 1.0) * 0.48;
                        col[0] = (col[0] + rim * (1.0 - col[0])).min(1.0);
                        col[1] = (col[1] + rim * (0.98 - col[1])).min(1.0);
                        col[2] = (col[2] + rim * (1.0 - col[2])).min(1.0);
                    }
                    let alpha = (col[3] * mask).clamp(0.0, 1.0);
                    if alpha > 0.01 {
                        let dst = (((base_y + py) * atlas_w + (base_x + px)) * 4) as usize;
                        atlas_rgba[dst] = (col[0] * 255.0).round() as u8;
                        atlas_rgba[dst + 1] = (col[1] * 255.0).round() as u8;
                        atlas_rgba[dst + 2] = (col[2] * 255.0).round() as u8;
                        atlas_rgba[dst + 3] = (alpha * 255.0).round() as u8;

                        if inset > 0.05 {
                            sum_r += f64::from(col[0]);
                            sum_g += f64::from(col[1]);
                            sum_b += f64::from(col[2]);
                            count += 1.0;
                        }
                    }
                }
            }

            let accent_rgb = if count > 0.0 {
                let ar = ((sum_r / count) * 255.0).clamp(60.0, 255.0) as u32;
                let ag = ((sum_g / count) * 255.0).clamp(60.0, 255.0) as u32;
                let ab = ((sum_b / count) * 255.0).clamp(60.0, 255.0) as u32;
                (ar << 16) | (ag << 8) | ab
            } else {
                0xFF_E288
            };

            // High-density pixel-accurate interior samples so firework/stardust particles genuinely
            // coalesce into a recognizable jigsaw silhouette before crystallizing into the piece!
            let sample_grid = 15u32;
            let mut samples = Vec::with_capacity((sample_grid * sample_grid) as usize);
            let mut fallback_cells = Vec::with_capacity((sample_grid * sample_grid) as usize);
            let step = span / sample_grid as f32;
            for sy in 0..sample_grid {
                for sx in 0..sample_grid {
                    let lx = -0.5 * span + (sx as f32 + 0.5) * step;
                    let ly = -0.5 * span + (sy as f32 + 0.5) * step;
                    let inset = piece_signed_inset(lx, ly, top, bottom, left, right);
                    if inset < 0.0 {
                        continue;
                    }
                    let u = (f32::from(c) + 0.5 + lx) / f32::from(cols);
                    let v = (f32::from(r) + 0.5 + ly) / f32::from(rows);
                    let col = sample_bilinear(src_rgba, src_w, src_h, u, v);
                    if col[3] < 0.15 {
                        continue;
                    }
                    let r8 = (col[0] * 255.0).round() as u32;
                    let g8 = (col[1] * 255.0).round() as u32;
                    let b8 = (col[2] * 255.0).round() as u32;
                    let rgb = (r8 << 16) | (g8 << 8) | b8;
                    samples.push(ParticleSample {
                        local_x: lx,
                        local_y: ly,
                        rgb,
                    });
                    fallback_cells.push(FallbackCell {
                        local_x: lx,
                        local_y: ly,
                        half_w: step * 0.54,
                        half_h: step * 0.54,
                        rgb,
                    });
                }
            }

            // UV inside the 2px inset region so edges align precisely with `span`.
            let u0 = (base_x as f32 + 2.0) / atlas_w as f32;
            let v0 = (base_y as f32 + 2.0) / atlas_h as f32;
            let u1 = (base_x as f32 + tile_px as f32 - 2.0) / atlas_w as f32;
            let v1 = (base_y as f32 + tile_px as f32 - 2.0) / atlas_h as f32;

            pieces.push(BakedPiece {
                col: c,
                row: r,
                uv: [u0, v0, u1, v1],
                accent_rgb,
                samples,
                fallback_cells,
            });
        }
    }

    // Also bake a crisp seamless full-picture texture (<= 640px max side) with delicate rounded
    // feathered corners and a whisper-soft pearl-gold starlight border so the completed canvas
    // looks like a magical floating celestial artwork instead of a sharp cardboard rectangle!
    let full_scale = (640.0 / src_w.max(src_h).max(1) as f32).min(1.0);
    let full_w = ((src_w as f32 * full_scale).round() as u32).clamp(16, 640);
    let full_h = ((src_h as f32 * full_scale).round() as u32).clamp(16, 640);
    let mut full_rgba = vec![0u8; (full_w * full_h * 4) as usize];
    let min_side = full_w.min(full_h) as f32;
    let half_w_norm = full_w as f32 / min_side;
    let half_h_norm = full_h as f32 / min_side;
    let corner_r = 0.068_f32;
    let edge_feather = 0.026_f32;
    let box_hx = (half_w_norm - corner_r).max(0.01);
    let box_hy = (half_h_norm - corner_r).max(0.01);

    for fy in 0..full_h {
        for fx in 0..full_w {
            let u = (fx as f32 + 0.5) / full_w as f32;
            let v = (fy as f32 + 0.5) / full_h as f32;
            let mut c = sample_bilinear(src_rgba, src_w, src_h, u, v);

            // Aspect-uniform rounded-rectangle SDF (negative = inside, positive = outside)
            let px = (u * 2.0 - 1.0) * half_w_norm;
            let py = (v * 2.0 - 1.0) * half_h_norm;
            let qx = px.abs() - box_hx;
            let qy = py.abs() - box_hy;
            let out_d = qx.max(0.0).hypot(qy.max(0.0));
            let in_d = qx.max(qy).min(0.0);
            let sdf = out_d + in_d - corner_r;

            let mask = ((-sdf) / edge_feather).clamp(0.0, 1.0);
            let smooth_mask = mask * mask * (3.0 - 2.0 * mask);
            if smooth_mask <= 0.004 {
                continue;
            }
            // Whisper-soft pearl-gold starlight inner rim framing the artwork
            let dist_in = (-sdf).max(0.0);
            let rim = if glow_border && dist_in > 0.004 && dist_in < 0.042 {
                let t = ((dist_in - 0.020) / 0.018).abs();
                (1.0 - t).clamp(0.0, 1.0).powi(2) * 0.34
            } else {
                0.0
            };
            if rim > 0.0 {
                c[0] = (c[0] + rim * (1.0 - c[0])).min(1.0);
                c[1] = (c[1] + rim * (0.95 - c[1])).min(1.0);
                c[2] = (c[2] + rim * (0.82 - c[2])).min(1.0);
            }

            let dst = ((fy * full_w + fx) * 4) as usize;
            full_rgba[dst] = (c[0] * 255.0).round() as u8;
            full_rgba[dst + 1] = (c[1] * 255.0).round() as u8;
            full_rgba[dst + 2] = (c[2] * 255.0).round() as u8;
            full_rgba[dst + 3] = (c[3] * smooth_mask * 255.0).round() as u8;
        }
    }

    BakedPuzzle {
        cols,
        rows,
        aspect,
        atlas_w,
        atlas_h,
        atlas_rgba,
        full_w,
        full_h,
        full_rgba,
        pieces,
    }
}

/// Built-in starry illustration (a cute silver fox wearing a golden crown beneath a glowing sky)
/// so players can test the projector immediately before dropping custom photos into `puzzles/`.
fn generate_builtin_art(w: u32, h: u32) -> (u32, u32, Vec<u8>) {
    let mut rgba = vec![0u8; (w * h * 4) as usize];
    let wf = w as f32;
    let hf = h as f32;
    for y in 0..h {
        for x in 0..w {
            let u = x as f32 / wf;
            let v = y as f32 / hf;

            // Vibrant twilight sky backdrop with glowing cyan-gold aurora bands.
            let mut r = 24.0 + 70.0 * (1.0 - v) + 55.0 * ((u * 5.0 + v * 2.0).sin() * 0.5 + 0.5);
            let mut g = 34.0 + 115.0 * (1.0 - v) + 50.0 * ((u * 3.5 - v * 3.0).cos() * 0.5 + 0.5);
            let mut b = 86.0 + 145.0 * (1.0 - v * 0.7);

            // Radiant halo behind the character.
            let dx = (u - 0.5) * 1.35;
            let dy = v - 0.52;
            let dist = (dx * dx + dy * dy).sqrt();
            if dist < 0.52 {
                let halo = (1.0 - dist / 0.52).powi(2);
                r += 140.0 * halo;
                g += 155.0 * halo;
                b += 110.0 * halo;
            }

            // Cute silver-grey fox head silhouette + pointed ears.
            let head = ((u - 0.5) / 0.24).powi(2) + ((v - 0.58) / 0.21).powi(2) <= 1.0;
            let ear_l = u > 0.27
                && u < 0.42
                && v > 0.26
                && v < 0.48
                && (v - 0.26) > (u - 0.34).abs() * 1.45;
            let ear_r = u > 0.58
                && u < 0.73
                && v > 0.26
                && v < 0.48
                && (v - 0.26) > (u - 0.66).abs() * 1.45;
            if head || ear_l || ear_r {
                r = 212.0;
                g = 216.0;
                b = 228.0;
                // Warm pink inner ears
                if (u > 0.31
                    && u < 0.39
                    && v > 0.32
                    && v < 0.45
                    && (v - 0.32) > (u - 0.35).abs() * 1.6)
                    || (u > 0.61
                        && u < 0.69
                        && v > 0.32
                        && v < 0.45
                        && (v - 0.32) > (u - 0.65).abs() * 1.6)
                {
                    r = 246.0;
                    g = 175.0;
                    b = 205.0;
                }
                // Cream cheeks & snout
                if ((u - 0.5) / 0.19).powi(2) + ((v - 0.67) / 0.11).powi(2) <= 1.0 {
                    r = 250.0;
                    g = 247.0;
                    b = 240.0;
                }
                // Happy smiling eyes
                let eye_l = ((u - 0.41) / 0.032).powi(2) + ((v - 0.58) / 0.022).powi(2) <= 1.0;
                let eye_r = ((u - 0.59) / 0.032).powi(2) + ((v - 0.58) / 0.022).powi(2) <= 1.0;
                if eye_l || eye_r {
                    r = 46.0;
                    g = 38.0;
                    b = 62.0;
                }
                // Soft rosy blush
                let blush_l = ((u - 0.36) / 0.042).powi(2) + ((v - 0.63) / 0.024).powi(2) <= 1.0;
                let blush_r = ((u - 0.64) / 0.042).powi(2) + ((v - 0.63) / 0.024).powi(2) <= 1.0;
                if blush_l || blush_r {
                    r = 252.0;
                    g = 152.0;
                    b = 186.0;
                }
                // Cute nose
                if ((u - 0.5) / 0.024).powi(2) + ((v - 0.64) / 0.018).powi(2) <= 1.0 {
                    r = 56.0;
                    g = 46.0;
                    b = 70.0;
                }
            }

            // Golden crown resting between the ears!
            let crown_base = (0.40..=0.60).contains(&u) && (0.30..=0.39).contains(&v);
            let crown_peak_l = (0.40..=0.47).contains(&u)
                && (0.21..0.30).contains(&v)
                && (v - 0.21) >= (u - 0.42).abs() * 1.8;
            let crown_peak_m = (0.46..=0.54).contains(&u)
                && (0.18..0.30).contains(&v)
                && (v - 0.18) >= (u - 0.50).abs() * 2.2;
            let crown_peak_r = (0.53..=0.60).contains(&u)
                && (0.21..0.30).contains(&v)
                && (v - 0.21) >= (u - 0.58).abs() * 1.8;
            if crown_base || crown_peak_l || crown_peak_m || crown_peak_r {
                r = 255.0;
                g = 212.0 + (0.39 - v) * 140.0;
                b = 58.0;
                // Ruby & sapphire gems on the crown band
                if ((u - 0.50).abs() < 0.016) && (v - 0.345).abs() < 0.018 {
                    r = 255.0;
                    g = 72.0;
                    b = 115.0;
                } else if ((u - 0.44).abs() < 0.013 || (u - 0.56).abs() < 0.013)
                    && (v - 0.345).abs() < 0.015
                {
                    r = 80.0;
                    g = 220.0;
                    b = 255.0;
                }
            }

            // Twinkling golden stars in upper sky corners
            let hash = (x.wrapping_mul(73_856_093) ^ y.wrapping_mul(19_349_663)) % 997;
            if hash == 0 && !head && v < 0.72 {
                r = 255.0;
                g = 248.0;
                b = 195.0;
            }

            let idx = ((y * w + x) * 4) as usize;
            rgba[idx] = r.clamp(0.0, 255.0) as u8;
            rgba[idx + 1] = g.clamp(0.0, 255.0) as u8;
            rgba[idx + 2] = b.clamp(0.0, 255.0) as u8;
            rgba[idx + 3] = 255;
        }
    }
    (w, h, rgba)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::animation::{ActiveShow, ShowPhase};
    use crate::config::{DurationPreset, ProjectorConfig};

    #[test]
    fn builtin_jigsaw_bakes_interlocking_pieces_and_completes_show() {
        let (w, h, rgba) = load_source_rgba(None).expect("builtin art");
        let baked = bake_puzzle(w, h, &rgba, 4, 3, true);
        assert_eq!(baked.pieces.len(), 12);
        assert!(baked.atlas_rgba.iter().skip(3).step_by(4).any(|&a| a > 200));
        for piece in &baked.pieces {
            assert!(!piece.samples.is_empty());
            assert!(!piece.fallback_cells.is_empty());
        }

        let cfg = ProjectorConfig {
            cols: 4,
            rows: 3,
            duration: DurationPreset::Fast,
            ..Default::default()
        };
        let mut show = ActiveShow::start(
            "minecraft:overworld".to_owned(),
            [0, 64, 0],
            &cfg,
            0.0,
            baked,
            crate::subtitles::SubtitleTrack::default(),
            0.0,
            1,
            1,
        );
        // Step through launching -> sub-clusters -> grand merge -> completed
        for _ in 0..260 {
            let out = show.tick(0.1);
            assert!(out.alive);
        }
        assert_eq!(show.phase, ShowPhase::Completed);

        // Trigger dissolve and step until cleanly finished
        show.begin_dissolve();
        assert_eq!(show.phase, ShowPhase::Dissolving);
        let mut ended = false;
        for _ in 0..80 {
            if !show.tick(0.1).alive {
                ended = true;
                break;
            }
        }
        assert!(ended, "dissolve phase should finish cleanly");
    }
}

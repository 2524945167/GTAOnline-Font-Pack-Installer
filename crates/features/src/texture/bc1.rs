//! BC1 (DXT1) block codec and luminance-preserving RGB tint matching Node `tools/bc1.mjs`.

fn c565(v: u16) -> [f64; 3] {
    [
        f64::from((v >> 11) & 31) * 255.0 / 31.0,
        f64::from((v >> 5) & 63) * 255.0 / 63.0,
        f64::from(v & 31) * 255.0 / 31.0,
    ]
}

fn js_round(v: f64) -> f64 {
    (v + 0.5).floor()
}

fn to565(rgb: [f64; 3]) -> u16 {
    let r = js_round(rgb[0] * 31.0 / 255.0) as u16;
    let g = js_round(rgb[1] * 63.0 / 255.0) as u16;
    let b = js_round(rgb[2] * 31.0 / 255.0) as u16;
    (r << 11) | (g << 5) | b
}

/// Decodes a BC1 mip buffer into tightly packed RGBA8 pixels matching `tools/bc1.mjs::decodeBC1`.
pub(super) fn decode_bc1(src: &[u8], w: usize, h: usize) -> Vec<u8> {
    let mut out = vec![0u8; w * h * 4];
    let bw = (w >> 2).max(1);
    let bh = (h >> 2).max(1);
    for by in 0..bh {
        for bx in 0..bw {
            let o = (by * bw + bx) * 8;
            let a = u16::from_le_bytes([src[o], src[o + 1]]);
            let b = u16::from_le_bytes([src[o + 2], src[o + 3]]);
            let bits = u32::from_le_bytes([src[o + 4], src[o + 5], src[o + 6], src[o + 7]]);
            let p0 = c565(a);
            let p1 = c565(b);
            let pal = if a > b {
                [
                    p0,
                    p1,
                    [
                        (2.0 * p0[0] + p1[0]) / 3.0,
                        (2.0 * p0[1] + p1[1]) / 3.0,
                        (2.0 * p0[2] + p1[2]) / 3.0,
                    ],
                    [
                        (p0[0] + 2.0 * p1[0]) / 3.0,
                        (p0[1] + 2.0 * p1[1]) / 3.0,
                        (p0[2] + 2.0 * p1[2]) / 3.0,
                    ],
                ]
            } else {
                [
                    p0,
                    p1,
                    [
                        (p0[0] + p1[0]) / 2.0,
                        (p0[1] + p1[1]) / 2.0,
                        (p0[2] + p1[2]) / 2.0,
                    ],
                    [0.0, 0.0, 0.0],
                ]
            };
            for i in 0..16usize {
                let x = bx * 4 + (i & 3);
                let y = by * 4 + (i >> 2);
                if x >= w || y >= h {
                    continue;
                }
                let k = ((bits >> (i * 2)) & 3) as usize;
                let d = (y * w + x) * 4;
                // JS Buffer[] assignment truncates non-negative float to u8 (`Math.trunc` mod 256).
                out[d] = pal[k][0] as u8;
                out[d + 1] = pal[k][1] as u8;
                out[d + 2] = pal[k][2] as u8;
                out[d + 3] = if a <= b && k == 3 { 0 } else { 255 };
            }
        }
    }
    out
}

/// Applies projection-based RGB tint in-place matching `tools/textint.mjs::tint`.
pub(super) fn tint_rgba(px: &mut [u8], base: [f64; 3], rgb: [f64; 3]) {
    let bb = base[0] * base[0] + base[1] * base[1] + base[2] * base[2];
    for chunk in px.as_chunks_mut::<4>().0 {
        let k = (f64::from(chunk[0]) * base[0]
            + f64::from(chunk[1]) * base[1]
            + f64::from(chunk[2]) * base[2])
            / bb;
        for c in 0..3 {
            let v = js_round(rgb[c] * k).clamp(0.0, 255.0);
            chunk[c] = v as u8;
        }
    }
}

/// Encodes RGBA8 pixels into BC1 blocks matching `tools/bc1.mjs::encodeBC1`.
pub(super) fn encode_bc1(rgba: &[u8], w: usize, h: usize) -> Vec<u8> {
    let bw = (w >> 2).max(1);
    let bh = (h >> 2).max(1);
    let mut out = vec![0u8; bw * bh * 8];
    for by in 0..bh {
        for bx in 0..bw {
            encode_block(rgba, w, h, bx, by, &mut out[(by * bw + bx) * 8..][..8]);
        }
    }
    out
}

fn encode_block(rgba: &[u8], w: usize, h: usize, bx: usize, by: usize, dst: &mut [u8]) {
    let (px, mean) = gather_block_pixels(rgba, w, h, bx, by);
    let axis = principal_axis(&px, mean);
    let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
    for p in &px {
        let t =
            (p[0] - mean[0]) * axis[0] + (p[1] - mean[1]) * axis[1] + (p[2] - mean[2]) * axis[2];
        lo = lo.min(t);
        hi = hi.max(t);
    }
    let e0 = to565([
        (mean[0] + axis[0] * hi).clamp(0.0, 255.0),
        (mean[1] + axis[1] * hi).clamp(0.0, 255.0),
        (mean[2] + axis[2] * hi).clamp(0.0, 255.0),
    ]);
    let e1 = to565([
        (mean[0] + axis[0] * lo).clamp(0.0, 255.0),
        (mean[1] + axis[1] * lo).clamp(0.0, 255.0),
        (mean[2] + axis[2] * lo).clamp(0.0, 255.0),
    ]);
    let (a, b) = (e0.max(e1), e0.min(e1));
    dst[0..2].copy_from_slice(&a.to_le_bytes());
    dst[2..4].copy_from_slice(&b.to_le_bytes());
    let bits = if a == b { 0 } else { pack_indices(&px, a, b) };
    dst[4..8].copy_from_slice(&bits.to_le_bytes());
}

fn gather_block_pixels(
    rgba: &[u8],
    w: usize,
    h: usize,
    bx: usize,
    by: usize,
) -> ([[f64; 3]; 16], [f64; 3]) {
    let mut px = [[0.0f64; 3]; 16];
    let mut mean = [0.0f64; 3];
    for (i, slot) in px.iter_mut().enumerate() {
        let x = (bx * 4 + (i & 3)).min(w - 1);
        let y = (by * 4 + (i >> 2)).min(h - 1);
        let d = (y * w + x) * 4;
        *slot = [
            f64::from(rgba[d]),
            f64::from(rgba[d + 1]),
            f64::from(rgba[d + 2]),
        ];
        for c in 0..3 {
            mean[c] += slot[c];
        }
    }
    for m in &mut mean {
        *m /= 16.0;
    }
    (px, mean)
}

fn principal_axis(px: &[[f64; 3]; 16], mean: [f64; 3]) -> [f64; 3] {
    let mut axis = [1.0f64; 3];
    for _ in 0..4 {
        let mut n = [0.0f64; 3];
        for p in px {
            let d = [p[0] - mean[0], p[1] - mean[1], p[2] - mean[2]];
            let t = d[0] * axis[0] + d[1] * axis[1] + d[2] * axis[2];
            for c in 0..3 {
                n[c] += d[c] * t;
            }
        }
        let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        if len < 1e-6 {
            break;
        }
        axis = [n[0] / len, n[1] / len, n[2] / len];
    }
    axis
}

fn pack_indices(px: &[[f64; 3]; 16], a: u16, b: u16) -> u32 {
    let p0 = c565(a);
    let p1 = c565(b);
    let pal = [
        p0,
        p1,
        [
            (2.0 * p0[0] + p1[0]) / 3.0,
            (2.0 * p0[1] + p1[1]) / 3.0,
            (2.0 * p0[2] + p1[2]) / 3.0,
        ],
        [
            (p0[0] + 2.0 * p1[0]) / 3.0,
            (p0[1] + 2.0 * p1[1]) / 3.0,
            (p0[2] + 2.0 * p1[2]) / 3.0,
        ],
    ];
    let mut bits = 0u32;
    for (i, p) in px.iter().enumerate() {
        let mut best = 0u32;
        let mut best_dist = f64::INFINITY;
        for (k, q) in pal.iter().enumerate() {
            let d = (p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2) + (p[2] - q[2]).powi(2);
            if d < best_dist {
                best_dist = d;
                best = k as u32;
            }
        }
        bits |= best << (i * 2);
    }
    bits
}

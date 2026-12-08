//! 순수 Rust `std` 기반 고해상도 아이콘 SSAA 래스터라이저, PNG(무압축 DEFLATE) 인코더 및 멀티 `.ico` 빌더.
//!
//! `src/main.rs`와 `build.rs` 양쪽에서 외부 크레이트 없이 공유 사용한다.

#![allow(dead_code)]

/// 내장 `.ico` 및 `.exe` `RT_GROUP_ICON`에 포함할 표준 Windows 멀티 해상도.
pub const ICON_SIZES: [u32; 7] = [16, 24, 32, 48, 64, 128, 256];

const R_OUTER: f32 = 0.92;

#[inline]
fn clamp01(v: f32) -> f32 {
    if v < 0.0 {
        0.0
    } else if v > 1.0 {
        1.0
    } else {
        v
    }
}

#[inline]
fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * clamp01(t)
}

#[inline]
fn blend_over(dst: [f32; 3], src: [f32; 3], src_alpha: f32) -> [f32; 3] {
    let a = clamp01(src_alpha);
    [
        dst[0] * (1.0 - a) + src[0] * a,
        dst[1] * (1.0 - a) + src[1] * a,
        dst[2] * (1.0 - a) + src[2] * a,
    ]
}

/// Signed distance to an axis-aligned rounded rectangle centered at `(cx, cy)`
/// with half-extents `(hx, hy)` and corner radius `cr`. Negative is inside.
#[inline]
fn sd_rounded_box(px: f32, py: f32, cx: f32, cy: f32, hx: f32, hy: f32, cr: f32) -> f32 {
    let qx = (px - cx).abs() - (hx - cr);
    let qy = (py - cy).abs() - (hy - cr);
    let ox = qx.max(0.0);
    let oy = qy.max(0.0);
    (ox * ox + oy * oy).sqrt() + qx.max(qy).min(0.0) - cr
}

#[inline]
fn cov_from_sdf(dist: f32, aa_span: f32) -> f32 {
    clamp01(0.5 - dist / aa_span)
}

/// D-Pad 링(`0.40..=0.59`) + 중앙 OK 도트(`r <= 0.21`)의 signed distance.
#[inline]
fn dpad_foreground_sdf(nx: f32, ny: f32) -> f32 {
    let r = (nx * nx + ny * ny).sqrt();
    let d_dot = r - 0.21;
    let d_ring = (r - 0.495).abs() - 0.095;
    d_dot.min(d_ring)
}

/// 둥근 모서리 일시정지 막대 `||`의 signed distance.
#[inline]
fn pause_foreground_sdf(nx: f32, ny: f32) -> f32 {
    let left = sd_rounded_box(nx, ny, -0.22, 0.0, 0.115, 0.36, 0.065);
    let right = sd_rounded_box(nx, ny, 0.22, 0.0, 0.115, 0.36, 0.065);
    left.min(right)
}

#[inline]
fn sample_icon_subpixel(paused: bool, nx: f32, ny: f32, aa_span: f32) -> [f32; 4] {
    let r = (nx * nx + ny * ny).sqrt();
    let outer_cov = cov_from_sdf(r - R_OUTER, aa_span);
    if outer_cov <= 0.0 {
        return [0.0, 0.0, 0.0, 0.0];
    }

    // 좌상단 -> 우하단 대각 그라데이션 + 미세 상단 하이라이트 글로우
    let grad_t = ((nx + ny + 1.45) / 2.9).clamp(0.0, 1.0);
    let (c_tl, c_br) = if paused {
        // 앰버(#D97706) -> 슬레이트(#475569)
        (
            [217.0 / 255.0, 119.0 / 255.0, 6.0 / 255.0],
            [71.0 / 255.0, 85.0 / 255.0, 105.0 / 255.0],
        )
    } else {
        // 시안(#0EA5E9) -> 로열 블루(#2563EB)
        (
            [14.0 / 255.0, 165.0 / 255.0, 233.0 / 255.0],
            [37.0 / 255.0, 99.0 / 255.0, 235.0 / 255.0],
        )
    };
    let mut rgb = [
        lerp(c_tl[0], c_br[0], grad_t),
        lerp(c_tl[1], c_br[1], grad_t),
        lerp(c_tl[2], c_br[2], grad_t),
    ];

    // 좌상단 스페큘러 글로우
    let hl_dx = nx + 0.35;
    let hl_dy = ny + 0.42;
    let hl_dist = (hl_dx * hl_dx + hl_dy * hl_dy).sqrt();
    let glow = (1.0 - (hl_dist / 1.15)).clamp(0.0, 1.0);
    rgb = blend_over(rgb, [1.0, 1.0, 1.0], glow * glow * 0.14);

    // 미세 하이라이트 테두리 링 (0.845..=0.92, 좌상단이 조금 더 밝고 우하단은 은은하게)
    let rim_dist = (r - 0.8825).abs() - 0.0375;
    let rim_cov = cov_from_sdf(rim_dist, aa_span);
    if rim_cov > 0.0 {
        let dir_bias = ((-nx - ny) * 0.25 + 0.5).clamp(0.25, 1.0);
        rgb = blend_over(rgb, [1.0, 1.0, 1.0], rim_cov * (0.10 + 0.16 * dir_bias));
    }

    // 전경 아이콘 아래 미세 드롭 섀도우 (오프셋 +y)
    let sh_dist = if paused {
        pause_foreground_sdf(nx - 0.012, ny - 0.04)
    } else {
        dpad_foreground_sdf(nx - 0.012, ny - 0.04)
    };
    let sh_cov = cov_from_sdf(sh_dist, aa_span * 1.8);
    if sh_cov > 0.0 {
        rgb = blend_over(rgb, [0.02, 0.05, 0.12], sh_cov * 0.24);
    }

    // 순백 전경 아이콘 (D-Pad 링+도트 또는 일시정지 막대 ||)
    let fg_dist = if paused {
        pause_foreground_sdf(nx, ny)
    } else {
        dpad_foreground_sdf(nx, ny)
    };
    let fg_cov = cov_from_sdf(fg_dist, aa_span);
    if fg_cov > 0.0 {
        rgb = blend_over(rgb, [1.0, 1.0, 1.0], fg_cov);
    }

    [rgb[0], rgb[1], rgb[2], outer_cov]
}

/// 지정한 정사각 크기(`16..=512`)의 직선(straight) 32-bit RGBA 픽셀 버퍼를 SSAA 안티앨리어싱으로 렌더링한다.
pub fn render_icon_rgba(paused: bool, size: u32) -> Vec<u8> {
    let sz = size.clamp(1, 512);
    let samples: u32 = if sz >= 192 { 4 } else { 8 };
    let inv_total = 1.0 / ((samples * samples) as f32);
    let inv_sub = 1.0 / (samples as f32);
    let half_sz = (sz as f32) * 0.5;
    let aa_span = (1.5 / sz as f32).max(0.004);

    let mut out = vec![0u8; (sz as usize) * (sz as usize) * 4];
    for y in 0..sz {
        for x in 0..sz {
            let mut sum_r = 0.0f32;
            let mut sum_g = 0.0f32;
            let mut sum_b = 0.0f32;
            let mut sum_a = 0.0f32;

            for sy in 0..samples {
                let py = (y as f32) + ((sy as f32) + 0.5) * inv_sub;
                let ny = (py - half_sz) / half_sz;
                for sx in 0..samples {
                    let px = (x as f32) + ((sx as f32) + 0.5) * inv_sub;
                    let nx = (px - half_sz) / half_sz;
                    let [r, g, b, a] = sample_icon_subpixel(paused, nx, ny, aa_span);
                    sum_r += r * a;
                    sum_g += g * a;
                    sum_b += b * a;
                    sum_a += a;
                }
            }

            let a = clamp01(sum_a * inv_total);
            let idx = ((y as usize) * (sz as usize) + (x as usize)) * 4;
            if sum_a <= 1e-6 {
                out[idx] = 0;
                out[idx + 1] = 0;
                out[idx + 2] = 0;
                out[idx + 3] = 0;
            } else {
                out[idx] = (clamp01(sum_r / sum_a) * 255.0).round() as u8;
                out[idx + 1] = (clamp01(sum_g / sum_a) * 255.0).round() as u8;
                out[idx + 2] = (clamp01(sum_b / sum_a) * 255.0).round() as u8;
                out[idx + 3] = (a * 255.0).round() as u8;
            }
        }
    }
    out
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc: u32 = 0xFFFF_FFFF;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

fn adler32(data: &[u8]) -> u32 {
    const MOD_ADLER: u32 = 65521;
    let mut s1: u32 = 1;
    let mut s2: u32 = 0;
    for &b in data {
        s1 = (s1 + b as u32) % MOD_ADLER;
        s2 = (s2 + s1) % MOD_ADLER;
    }
    (s2 << 16) | s1
}

fn write_png_chunk(out: &mut Vec<u8>, chunk_type: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    let crc_start = out.len();
    out.extend_from_slice(chunk_type);
    out.extend_from_slice(data);
    let c = crc32(&out[crc_start..]);
    out.extend_from_slice(&c.to_be_bytes());
}

/// 직선 RGBA 버퍼를 표준 32-bit RGBA PNG (무압축 zlib stored DEFLATE + Adler-32 + CRC-32)로 인코딩한다.
pub fn encode_rgba_png(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
    let row_bytes = (width as usize) * 4;
    assert_eq!(rgba.len(), row_bytes * (height as usize));

    let mut raw = Vec::with_capacity((row_bytes + 1) * (height as usize));
    for row in rgba.chunks_exact(row_bytes) {
        raw.push(0); // PNG Filter type 0 (None)
        raw.extend_from_slice(row);
    }

    let mut zlib = Vec::with_capacity(raw.len() + 64);
    // CMF=0x78 (DEFLATE, 32K window), FLG=0x01 (fastest/uncompressed, (0x7801 % 31 == 0))
    zlib.push(0x78);
    zlib.push(0x01);

    let chunks: Vec<&[u8]> = if raw.is_empty() {
        vec![&[] as &[u8]]
    } else {
        raw.chunks(65_535).collect()
    };
    for (idx, chunk) in chunks.iter().enumerate() {
        let is_last = idx + 1 == chunks.len();
        zlib.push(if is_last { 0x01 } else { 0x00 }); // BFINAL + BTYPE=00 (stored)
        let len = chunk.len() as u16;
        let nlen = !len;
        zlib.extend_from_slice(&len.to_le_bytes());
        zlib.extend_from_slice(&nlen.to_le_bytes());
        zlib.extend_from_slice(chunk);
    }
    zlib.extend_from_slice(&adler32(&raw).to_be_bytes());

    let mut png = Vec::with_capacity(zlib.len() + 128);
    png.extend_from_slice(b"\x89PNG\r\n\x1a\n");

    let mut ihdr = [0u8; 13];
    ihdr[0..4].copy_from_slice(&width.to_be_bytes());
    ihdr[4..8].copy_from_slice(&height.to_be_bytes());
    ihdr[8] = 8; // bit depth 8
    ihdr[9] = 6; // color type 6 (RGBA)
    ihdr[10] = 0; // compression 0
    ihdr[11] = 0; // filter 0
    ihdr[12] = 0; // interlace 0 (none)
    write_png_chunk(&mut png, b"IHDR", &ihdr);
    write_png_chunk(&mut png, b"IDAT", &zlib);
    write_png_chunk(&mut png, b"IEND", &[]);
    png
}

/// `16..=128` 해상도 ICO/RT_ICON용 32-bit BGRA `BITMAPINFOHEADER` (`biHeight = size * 2`) + 1bpp AND 마스크를 생성한다.
pub fn encode_ico_dib_image(paused: bool, size: u32) -> Vec<u8> {
    let sz = size.clamp(1, 255);
    let rgba = render_icon_rgba(paused, sz);
    let xor_bytes = (sz as usize) * (sz as usize) * 4;
    let and_stride = (((sz as usize) + 31) / 32) * 4;
    let and_bytes = and_stride * (sz as usize);

    let mut out = Vec::with_capacity(40 + xor_bytes + and_bytes);
    // BITMAPINFOHEADER (40 bytes)
    out.extend_from_slice(&40u32.to_le_bytes()); // biSize
    out.extend_from_slice(&(sz as i32).to_le_bytes()); // biWidth
    out.extend_from_slice(&((sz * 2) as i32).to_le_bytes()); // biHeight (XOR + AND)
    out.extend_from_slice(&1u16.to_le_bytes()); // biPlanes
    out.extend_from_slice(&32u16.to_le_bytes()); // biBitCount
    out.extend_from_slice(&0u32.to_le_bytes()); // biCompression = BI_RGB
    out.extend_from_slice(&((xor_bytes + and_bytes) as u32).to_le_bytes()); // biSizeImage
    out.extend_from_slice(&0i32.to_le_bytes()); // biXPelsPerMeter
    out.extend_from_slice(&0i32.to_le_bytes()); // biYPelsPerMeter
    out.extend_from_slice(&0u32.to_le_bytes()); // biClrUsed
    out.extend_from_slice(&0u32.to_le_bytes()); // biClrImportant

    // Bottom-up BGRA XOR mask
    for y in (0..sz as usize).rev() {
        let row_start = y * (sz as usize) * 4;
        for x in 0..sz as usize {
            let p = row_start + x * 4;
            let r = rgba[p];
            let g = rgba[p + 1];
            let b = rgba[p + 2];
            let a = rgba[p + 3];
            if a == 0 {
                out.extend_from_slice(&[0, 0, 0, 0]);
            } else {
                out.extend_from_slice(&[b, g, r, a]);
            }
        }
    }

    // Bottom-up 1bpp AND mask (DWORD-aligned row stride; 1 = transparent)
    let mut and_row = vec![0u8; and_stride];
    for y in (0..sz as usize).rev() {
        and_row.fill(0);
        let row_start = y * (sz as usize) * 4;
        for x in 0..sz as usize {
            let a = rgba[row_start + x * 4 + 3];
            if a == 0 {
                and_row[x >> 3] |= 0x80u8 >> (x & 7);
            }
        }
        out.extend_from_slice(&and_row);
    }

    out
}

/// `[16, 24, 32, 48, 64, 128, 256]` 멀티 해상도 페이로드를 생성한다 (`256`은 PNG-in-ICO 포맷).
pub fn build_icon_images(paused: bool) -> Vec<(u32, Vec<u8>)> {
    ICON_SIZES
        .iter()
        .map(|&sz| {
            let data = if sz >= 256 {
                let rgba = render_icon_rgba(paused, sz);
                encode_rgba_png(sz, sz, &rgba)
            } else {
                encode_ico_dib_image(paused, sz)
            };
            (sz, data)
        })
        .collect()
}

/// `[16, 24, 32, 48, 64, 128, 256]` 멀티 해상도 `.ico` 바이너리를 생성한다.
pub fn encode_multi_ico(paused: bool) -> Vec<u8> {
    let images = build_icon_images(paused);
    let count = images.len() as u16;
    let header_len = 6usize + (images.len() * 16usize);
    let payload_len: usize = images.iter().map(|(_, d)| d.len()).sum();

    let mut ico = Vec::with_capacity(header_len + payload_len);
    // ICONDIR
    ico.extend_from_slice(&0u16.to_le_bytes()); // idReserved = 0
    ico.extend_from_slice(&1u16.to_le_bytes()); // idType = 1 (ICO)
    ico.extend_from_slice(&count.to_le_bytes()); // idCount

    let mut offset = header_len as u32;
    for &(sz, ref data) in &images {
        let dim = if sz >= 256 { 0u8 } else { sz as u8 };
        ico.push(dim); // bWidth
        ico.push(dim); // bHeight
        ico.push(0); // bColorCount
        ico.push(0); // bReserved
        ico.extend_from_slice(&1u16.to_le_bytes()); // wPlanes
        ico.extend_from_slice(&32u16.to_le_bytes()); // wBitCount
        ico.extend_from_slice(&(data.len() as u32).to_le_bytes()); // dwBytesInRes
        ico.extend_from_slice(&offset.to_le_bytes()); // dwImageOffset
        offset += data.len() as u32;
    }

    for (_, data) in images {
        ico.extend_from_slice(&data);
    }
    ico
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read_u32_be(b: &[u8]) -> u32 {
        u32::from_be_bytes(b.try_into().unwrap())
    }

    #[test]
    fn ssaa_renders_smooth_intermediate_alpha_and_valid_dimensions() {
        for paused in [false, true] {
            for sz in [16u32, 24, 32, 48, 64, 256] {
                let rgba = render_icon_rgba(paused, sz);
                assert_eq!(rgba.len(), (sz as usize) * (sz as usize) * 4);
                let has_partial_alpha = rgba.chunks_exact(4).any(|px| (1..=254).contains(&px[3]));
                let has_opaque = rgba.chunks_exact(4).any(|px| px[3] == 255);
                let has_transparent = rgba.chunks_exact(4).any(|px| px[3] == 0);
                assert!(
                    has_partial_alpha,
                    "missing antialiased edge alpha at size={} paused={}",
                    sz, paused
                );
                assert!(has_opaque);
                assert!(has_transparent);
            }
        }
    }

    #[test]
    fn encode_rgba_png_produces_valid_ihdr_idat_crc_and_adler32() {
        for sz in [64u32, 256] {
            let rgba = render_icon_rgba(false, sz);
            let png = encode_rgba_png(sz, sz, &rgba);
            assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));

            let mut pos = 8usize;
            let mut seen_ihdr = false;
            let mut seen_idat = false;
            let mut seen_iend = false;

            while pos < png.len() {
                let len = read_u32_be(&png[pos..pos + 4]) as usize;
                let ty = &png[pos + 4..pos + 8];
                let data = &png[pos + 8..pos + 8 + len];
                let stored_crc = read_u32_be(&png[pos + 8 + len..pos + 12 + len]);
                let computed_crc = crc32(&png[pos + 4..pos + 8 + len]);
                assert_eq!(stored_crc, computed_crc, "CRC mismatch in {:?}", ty);

                if ty == b"IHDR" {
                    seen_ihdr = true;
                    assert_eq!(len, 13);
                    assert_eq!(read_u32_be(&data[0..4]), sz);
                    assert_eq!(read_u32_be(&data[4..8]), sz);
                    assert_eq!(data[8], 8);
                    assert_eq!(data[9], 6);
                } else if ty == b"IDAT" {
                    seen_idat = true;
                    // Verify zlib header & Adler-32 checksum over filter=0 raw rows
                    assert_eq!(data[0], 0x78);
                    assert_eq!(data[1], 0x01);
                    let mut expected_raw = Vec::new();
                    for row in rgba.chunks_exact((sz as usize) * 4) {
                        expected_raw.push(0);
                        expected_raw.extend_from_slice(row);
                    }
                    let trailer_adler = read_u32_be(&data[data.len() - 4..]);
                    assert_eq!(trailer_adler, adler32(&expected_raw));
                } else if ty == b"IEND" {
                    seen_iend = true;
                    assert_eq!(len, 0);
                }

                pos += 12 + len;
            }
            assert!(seen_ihdr && seen_idat && seen_iend);
            assert_eq!(pos, png.len());
        }
    }

    #[test]
    fn encode_multi_ico_contains_all_7_sizes_and_embedded_256_png() {
        for paused in [false, true] {
            let ico = encode_multi_ico(paused);
            assert_eq!(&ico[0..4], &[0, 0, 1, 0]);
            let count = u16::from_le_bytes([ico[4], ico[5]]);
            assert_eq!(count, 7);

            let expected_dims: [u8; 7] = [16, 24, 32, 48, 64, 128, 0];
            for (i, &dim) in expected_dims.iter().enumerate() {
                let entry_off = 6 + i * 16;
                assert_eq!(ico[entry_off], dim);
                assert_eq!(ico[entry_off + 1], dim);
                assert_eq!(u16::from_le_bytes([ico[entry_off + 6], ico[entry_off + 7]]), 32);

                let bytes_in_res =
                    u32::from_le_bytes(ico[entry_off + 8..entry_off + 12].try_into().unwrap())
                        as usize;
                let img_offset =
                    u32::from_le_bytes(ico[entry_off + 12..entry_off + 16].try_into().unwrap())
                        as usize;
                let payload = &ico[img_offset..img_offset + bytes_in_res];
                if dim == 0 {
                    assert!(payload.starts_with(b"\x89PNG\r\n\x1a\n"));
                } else {
                    assert_eq!(u32::from_le_bytes(payload[0..4].try_into().unwrap()), 40);
                    assert_eq!(
                        i32::from_le_bytes(payload[8..12].try_into().unwrap()),
                        (dim as i32) * 2
                    );
                }
            }
        }
    }
}

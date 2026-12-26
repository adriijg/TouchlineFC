//! Motor nativo en Rust para inspección y generación de archivos `.fifamod` (FIFATOOL v29)
//! y exportación de minikits `.dds` (DXT5/BC3) en el Legacy Explorer de Live Editor.
//!
//! Principios de seguridad:
//! - El `.fifamod` base se abre **siempre en solo lectura** y nunca se sobrescribe.
//! - El icono incrustado (Entry 0) se sustituye por el icono oficial de Touchline FC
//!   para distinguir claramente los mods generados por Touchline en FIFA Mod Manager.
//! - Cualquier modificación de `FIFA Mod Manager.json` crea primero una copia `.touchline.bak`.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use image::imageops::FilterType;
use image::{DynamicImage, GenericImageView, RgbaImage};
use serde::{Deserialize, Serialize};

/// Icono oficial de Touchline FC incrustado en el binario para identificar los `.fifamod` generados.
const TOUCHLINE_ICON_PNG: &[u8] = include_bytes!("../../icons/icon.png");

/// Metadatos de una ranura de textura de equipación encontrada dentro de un `.fifamod`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FifamodTextureSlot {
    pub res_name: String,
    pub short_label: String,
    pub res_index: usize,
    pub chunk_index: usize,
    pub width: u16,
    pub height: u16,
    pub mip_count: u8,
    pub logical_size: u32,
    pub bpp_hint: String,
    pub chunk_guid: String,
}

/// Resumen completo al inspeccionar un `.fifamod` base.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FifamodInspection {
    pub path: String,
    pub version: u32,
    pub game: String,
    pub title: String,
    pub author: String,
    pub total_entries: usize,
    pub texture_slots: Vec<FifamodTextureSlot>,
}

/// Entrada de reemplazo de textura al compilar un `.fifamod` nuevo.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TextureReplacement {
    pub res_name: String,
    pub png_path: String,
}

/// Resultado de compilar e instalar un `.fifamod`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FifamodBuildResult {
    pub output_path: String,
    pub size_bytes: u64,
    pub replaced_count: usize,
    pub icon_replaced: bool,
    pub mod_manager_activated: bool,
    pub warnings: Vec<String>,
}

/// Resultado de exportar un minikit `.dds` al Legacy Explorer de Live Editor.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MinikitExportResult {
    pub legacy_dds_path: String,
    pub library_png_path: String,
    pub width: u32,
    pub height: u32,
    pub dds_bytes: u64,
}

// ---------------------------------------------------------------------------
// SHA-1 puro en Rust (RFC 3174) — sin dependencias externas
// ---------------------------------------------------------------------------

pub fn sha1_digest(data: &[u8]) -> [u8; 20] {
    let mut h0: u32 = 0x6745_2301;
    let mut h1: u32 = 0xEFCD_AB89;
    let mut h2: u32 = 0x98BA_DCFE;
    let mut h3: u32 = 0x1032_5476;
    let mut h4: u32 = 0xC3D2_E1F0;

    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut padded = Vec::with_capacity(data.len() + 72);
    padded.extend_from_slice(data);
    padded.push(0x80);
    while (padded.len() % 64) != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());

    let mut w = [0u32; 80];
    for chunk in padded.chunks_exact(64) {
        for (i, slot) in w.iter_mut().take(16).enumerate() {
            let b = &chunk[i * 4..i * 4 + 4];
            *slot = u32::from_be_bytes([b[0], b[1], b[2], b[3]]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }

        let (mut a, mut b, mut c, mut d, mut e) = (h0, h1, h2, h3, h4);
        for (i, &wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5A82_7999u32),
                20..=39 => (b ^ c ^ d, 0x6ED9_EBA1u32),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1B_BCDCu32),
                _ => (b ^ c ^ d, 0xCA62_C1D6u32),
            };
            let temp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(wi);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }
        h0 = h0.wrapping_add(a);
        h1 = h1.wrapping_add(b);
        h2 = h2.wrapping_add(c);
        h3 = h3.wrapping_add(d);
        h4 = h4.wrapping_add(e);
    }

    let mut out = [0u8; 20];
    out[0..4].copy_from_slice(&h0.to_be_bytes());
    out[4..8].copy_from_slice(&h1.to_be_bytes());
    out[8..12].copy_from_slice(&h2.to_be_bytes());
    out[12..16].copy_from_slice(&h3.to_be_bytes());
    out[16..20].copy_from_slice(&h4.to_be_bytes());
    out
}

// ---------------------------------------------------------------------------
// Codificadores de textura GPU: BC1 (DXT1) y BC3 (DXT5 con canal alfa)
// ---------------------------------------------------------------------------

#[inline]
fn rgb_to_565(r: u8, g: u8, b: u8) -> u16 {
    (((r as u16) >> 3) << 11) | (((g as u16) >> 2) << 5) | ((b as u16) >> 3)
}

#[inline]
fn rgb_from_565(v: u16) -> [i32; 3] {
    [
        (((v >> 11) & 0x1F) as i32) * 255 / 31,
        (((v >> 5) & 0x3F) as i32) * 255 / 63,
        ((v & 0x1F) as i32) * 255 / 31,
    ]
}

fn encode_bc1_block(pixels: &[[u8; 4]; 16]) -> [u8; 8] {
    let mut min_r = 255u8;
    let mut min_g = 255u8;
    let mut min_b = 255u8;
    let mut max_r = 0u8;
    let mut max_g = 0u8;
    let mut max_b = 0u8;

    for p in pixels {
        min_r = min_r.min(p[0]);
        min_g = min_g.min(p[1]);
        min_b = min_b.min(p[2]);
        max_r = max_r.max(p[0]);
        max_g = max_g.max(p[1]);
        max_b = max_b.max(p[2]);
    }

    let mut v0 = rgb_to_565(max_r, max_g, max_b);
    let mut v1 = rgb_to_565(min_r, min_g, min_b);
    if v0 < v1 {
        std::mem::swap(&mut v0, &mut v1);
    }

    let p0 = rgb_from_565(v0);
    let p1 = rgb_from_565(v1);
    let p2 = [(2 * p0[0] + p1[0]) / 3, (2 * p0[1] + p1[1]) / 3, (2 * p0[2] + p1[2]) / 3];
    let p3 = [(p0[0] + 2 * p1[0]) / 3, (p0[1] + 2 * p1[1]) / 3, (p0[2] + 2 * p1[2]) / 3];
    let palette = [p0, p1, p2, p3];

    let mut bits: u32 = 0;
    for (i, px) in pixels.iter().enumerate() {
        let mut best_idx = 0u32;
        let mut best_dist = i32::MAX;
        for (ci, col) in palette.iter().enumerate() {
            let dr = px[0] as i32 - col[0];
            let dg = px[1] as i32 - col[1];
            let db = px[2] as i32 - col[2];
            let d = dr * dr + dg * dg + db * db;
            if d < best_dist {
                best_dist = d;
                best_idx = ci as u32;
            }
        }
        bits |= best_idx << (i * 2);
    }

    let mut out = [0u8; 8];
    out[0..2].copy_from_slice(&v0.to_le_bytes());
    out[2..4].copy_from_slice(&v1.to_le_bytes());
    out[4..8].copy_from_slice(&bits.to_le_bytes());
    out
}

fn encode_bc3_alpha_block(pixels: &[[u8; 4]; 16]) -> [u8; 8] {
    let mut min_a = 255u8;
    let mut max_a = 0u8;
    for p in pixels {
        min_a = min_a.min(p[3]);
        max_a = max_a.max(p[3]);
    }
    let a0 = max_a;
    let a1 = min_a;

    // 8-alpha interpolation table (cuando a0 > a1)
    let mut pal = [0i32; 8];
    pal[0] = a0 as i32;
    pal[1] = a1 as i32;
    if a0 > a1 {
        for k in 1..=6 {
            pal[k + 1] = ((7 - k as i32) * pal[0] + (k as i32) * pal[1]) / 7;
        }
    } else {
        for slot in pal.iter_mut().skip(2) {
            *slot = a0 as i32;
        }
    }

    let mut idx_bits: u64 = 0;
    for (i, px) in pixels.iter().enumerate() {
        let a = px[3] as i32;
        let mut best_idx = 0u64;
        let mut best_dist = i32::MAX;
        for (ci, &pv) in pal.iter().enumerate() {
            let d = (a - pv).abs();
            if d < best_dist {
                best_dist = d;
                best_idx = ci as u64;
            }
        }
        idx_bits |= best_idx << (i * 3);
    }

    let mut out = [0u8; 8];
    out[0] = a0;
    out[1] = a1;
    let idx_bytes = idx_bits.to_le_bytes();
    out[2..8].copy_from_slice(&idx_bytes[0..6]);
    out
}

fn extract_block_4x4(img: &RgbaImage, bx: u32, by: u32) -> [[u8; 4]; 16] {
    let (w, h) = img.dimensions();
    let mut block = [[0u8; 4]; 16];
    for dy in 0..4 {
        let y = (by * 4 + dy).min(h.saturating_sub(1));
        for dx in 0..4 {
            let x = (bx * 4 + dx).min(w.saturating_sub(1));
            block[(dy * 4 + dx) as usize] = img.get_pixel(x, y).0;
        }
    }
    block
}

pub fn encode_bc1_surface(img: &RgbaImage) -> Vec<u8> {
    let (w, h) = img.dimensions();
    let bw = ((w + 3) / 4).max(1);
    let bh = ((h + 3) / 4).max(1);
    let mut out = Vec::with_capacity((bw * bh * 8) as usize);
    for by in 0..bh {
        for bx in 0..bw {
            let blk = extract_block_4x4(img, bx, by);
            out.extend_from_slice(&encode_bc1_block(&blk));
        }
    }
    out
}

pub fn encode_bc3_surface(img: &RgbaImage) -> Vec<u8> {
    let (w, h) = img.dimensions();
    let bw = ((w + 3) / 4).max(1);
    let bh = ((h + 3) / 4).max(1);
    let mut out = Vec::with_capacity((bw * bh * 16) as usize);
    for by in 0..bh {
        for bx in 0..bw {
            let blk = extract_block_4x4(img, bx, by);
            out.extend_from_slice(&encode_bc3_alpha_block(&blk));
            out.extend_from_slice(&encode_bc1_block(&blk));
        }
    }
    out
}

fn build_mipchain(base: &DynamicImage, width: u32, height: u32, mip_count: u8, use_bc3: bool) -> Vec<u8> {
    let resized = base.resize_exact(width, height, FilterType::Lanczos3);
    let mut out = Vec::new();
    let mut w = width;
    let mut h = height;
    for level in 0..mip_count {
        let cur = if level == 0 {
            resized.to_rgba8()
        } else {
            resized.resize_exact(w, h, FilterType::Triangle).to_rgba8()
        };
        if use_bc3 {
            out.extend_from_slice(&encode_bc3_surface(&cur));
        } else {
            out.extend_from_slice(&encode_bc1_surface(&cur));
        }
        w = (w / 2).max(1);
        h = (h / 2).max(1);
    }
    out
}

/// Empaqueta datos crudos en bloques CAS de Frostbite sin compresión (`00 70`).
pub fn wrap_frostbite_cas_uncompressed(raw: &[u8]) -> Vec<u8> {
    const BLOCK_SIZE: usize = 0x8000; // 32 KB por bloque (cabe en u16 sin casos borde)
    let mut out = Vec::with_capacity(raw.len() + (raw.len() / BLOCK_SIZE + 1) * 8);
    for chunk in raw.chunks(BLOCK_SIZE) {
        let sz = chunk.len() as u32;
        out.extend_from_slice(&sz.to_be_bytes());
        out.push(0x00); // sin compresión
        out.push(0x70); // flag estándar CAS
        out.extend_from_slice(&(chunk.len() as u16).to_be_bytes());
        out.extend_from_slice(chunk);
    }
    out
}

/// Construye un archivo `.dds` completo (cabecera 128 B + superficie DXT5/BC3 con canal alfa).
pub fn build_dxt5_dds(img: &RgbaImage) -> Vec<u8> {
    let (w, h) = img.dimensions();
    let payload = encode_bc3_surface(img);
    let mut dds = Vec::with_capacity(128 + payload.len());
    dds.extend_from_slice(b"DDS ");
    // DDS_HEADER (124 bytes)
    dds.extend_from_slice(&124u32.to_le_bytes()); // dwSize
    // DDSD_CAPS | DDSD_HEIGHT | DDSD_WIDTH | DDSD_PIXELFORMAT | DDSD_LINEARSIZE
    let flags: u32 = 0x1 | 0x2 | 0x4 | 0x1000 | 0x80000;
    dds.extend_from_slice(&flags.to_le_bytes());
    dds.extend_from_slice(&h.to_le_bytes());
    dds.extend_from_slice(&w.to_le_bytes());
    dds.extend_from_slice(&(payload.len() as u32).to_le_bytes()); // dwPitchOrLinearSize
    dds.extend_from_slice(&0u32.to_le_bytes()); // dwDepth
    dds.extend_from_slice(&1u32.to_le_bytes()); // dwMipMapCount
    dds.extend_from_slice(&[0u8; 44]); // dwReserved1[11]
    // DDS_PIXELFORMAT (32 bytes)
    dds.extend_from_slice(&32u32.to_le_bytes()); // dwSize
    dds.extend_from_slice(&0x4u32.to_le_bytes()); // DDPF_FOURCC
    dds.extend_from_slice(b"DXT5");
    dds.extend_from_slice(&[0u8; 20]); // bitcount + masks
    // dwCaps, dwCaps2..4, dwReserved2
    dds.extend_from_slice(&0x1000u32.to_le_bytes()); // DDSCAPS_TEXTURE
    dds.extend_from_slice(&[0u8; 16]);
    debug_assert_eq!(dds.len(), 128);
    dds.extend_from_slice(&payload);
    dds
}

// ---------------------------------------------------------------------------
// Parser e inspector FIFATOOL v29
// ---------------------------------------------------------------------------

fn read_u32_le(buf: &[u8], off: usize) -> Option<u32> {
    let s = buf.get(off..off + 4)?;
    Some(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

fn read_u64_le(buf: &[u8], off: usize) -> Option<u64> {
    let s = buf.get(off..off + 8)?;
    Some(u64::from_le_bytes([s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7]]))
}

fn read_u16_le(buf: &[u8], off: usize) -> Option<u16> {
    let s = buf.get(off..off + 2)?;
    Some(u16::from_le_bytes([s[0], s[1]]))
}

fn read_7bit_str(buf: &[u8], mut off: usize) -> Option<(String, usize)> {
    let mut len: usize = 0;
    let mut shift: u32 = 0;
    loop {
        let b = *buf.get(off)?;
        off += 1;
        len |= ((b & 0x7F) as usize) << shift;
        if (b & 0x80) == 0 {
            break;
        }
        shift += 7;
        if shift > 28 {
            return None;
        }
    }
    let slice = buf.get(off..off + len)?;
    Some((String::from_utf8_lossy(slice).to_string(), off + len))
}

fn find_subslice(haystack: &[u8], needle: &[u8], start: usize) -> Option<usize> {
    if needle.is_empty() || start >= haystack.len() || needle.len() > haystack.len() - start {
        return None;
    }
    haystack[start..]
        .windows(needle.len())
        .position(|w| w == needle)
        .map(|p| start + p)
}

fn format_dotnet_guid(raw: &[u8]) -> String {
    let g1 = u32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]);
    let g2 = u16::from_le_bytes([raw[4], raw[5]]);
    let g3 = u16::from_le_bytes([raw[6], raw[7]]);
    format!(
        "{:08x}-{:04x}-{:04x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        g1, g2, g3, raw[8], raw[9], raw[10], raw[11], raw[12], raw[13], raw[14], raw[15]
    )
}

fn build_short_label(res_name: &str) -> String {
    let parts: Vec<&str> = res_name.split('/').collect();
    if parts.len() >= 2 {
        format!("{} / {}", parts[parts.len() - 2], parts[parts.len() - 1])
    } else {
        res_name.to_string()
    }
}

struct ParsedChunkLoc {
    chunk_index: usize,
    sha_off: usize,
    range_end_off: usize,
}

fn locate_chunk_in_manifest(
    data: &[u8],
    man_off: usize,
    tbl_off: usize,
    payload_base: usize,
    entries: &[(u64, u64)],
    guid_str: &str,
) -> Option<ParsedChunkLoc> {
    let needle = guid_str.as_bytes();
    let str_pos = find_subslice(&data[..tbl_off], needle, man_off)?;
    if str_pos < 5 {
        return None;
    }
    let chunk_index = read_u32_le(data, str_pos - 5)? as usize;
    let &(o_ch, sz_ch) = entries.get(chunk_index)?;
    let sha_off = str_pos + needle.len();
    let old_chunk_raw = data.get(payload_base + o_ch as usize..payload_base + (o_ch + sz_ch) as usize)?;
    if data.get(sha_off..sha_off + 20)? != sha1_digest(old_chunk_raw) {
        return None;
    }
    let sz_u32 = sz_ch as u32;
    let mut range_end_off = None;
    for probe in (sha_off + 20)..(sha_off + 96).min(tbl_off.saturating_sub(4)) {
        if read_u32_le(data, probe) == Some(sz_u32) {
            range_end_off = Some(probe);
            break;
        }
    }
    Some(ParsedChunkLoc {
        chunk_index,
        sha_off,
        range_end_off: range_end_off?,
    })
}

/// Inspecciona un archivo `.fifamod` (solo lectura) y devuelve sus ranuras de texturas de kits.
pub fn inspect_fifamod(path: &Path) -> Result<FifamodInspection, String> {
    let data = fs::read(path).map_err(|e| format!("No se pudo leer {}: {e}", path.display()))?;
    if data.len() < 64 || &data[0..8] != b"FIFATOOL" {
        return Err("El archivo no tiene cabecera válida FIFATOOL.".to_string());
    }
    let version = read_u32_le(&data, 8).ok_or("Cabecera truncada")?;
    if version != 29 {
        return Err(format!("Versión FIFATOOL {version} no soportada (solo v29 / FC 25)."));
    }
    let man_off = read_u64_le(&data, 13).ok_or("man_off inválido")? as usize;
    let tbl_off = read_u64_le(&data, 29).ok_or("tbl_off inválido")? as usize;
    let cnt = read_u32_le(&data, 37).ok_or("cnt inválido")? as usize;
    let payload_base = tbl_off + cnt * 16;
    if payload_base > data.len() || man_off >= tbl_off {
        return Err("Tabla de recursos fuera de rango en el .fifamod.".to_string());
    }

    let (game, o1) = read_7bit_str(&data, 41).unwrap_or_else(|| ("FC25".to_string(), 46));
    let (title, o2) = read_7bit_str(&data, o1 + 4).unwrap_or_else(|| ("Mod".to_string(), o1 + 5));
    let (author, _) = read_7bit_str(&data, o2).unwrap_or_else(|| (String::new(), o2));

    let mut entries = Vec::with_capacity(cnt);
    for i in 0..cnt {
        let o = read_u64_le(&data, tbl_off + i * 16).ok_or("Tabla truncada")?;
        let sz = read_u64_le(&data, tbl_off + i * 16 + 8).ok_or("Tabla truncada")?;
        entries.push((o, sz));
    }

    // Buscar todas las rutas `content/character/kit/...` que apunten a un TextureAsset RES (160 B)
    let mut slots = Vec::new();
    let mut cursor = man_off;
    let prefix = b"content/character/kit/";
    while let Some(pos) = find_subslice(&data[..tbl_off], prefix, cursor) {
        cursor = pos + prefix.len();
        if pos < 6 {
            continue;
        }
        let str_len = data[pos - 1] as usize;
        if str_len < prefix.len() || pos + str_len > tbl_off {
            continue;
        }
        let res_name = match std::str::from_utf8(&data[pos..pos + str_len]) {
            Ok(s) => s.to_string(),
            Err(_) => continue,
        };
        // Solo texturas de color/normal/coeff (ignorar hotspots u otros recursos sin Texture RES)
        let res_type_byte = data[pos - 6];
        if res_type_byte != 0x02 {
            continue;
        }
        let res_index = match read_u32_le(&data, pos - 5) {
            Some(v) => v as usize,
            None => continue,
        };
        let Some(&(o_res, sz_res)) = entries.get(res_index) else {
            continue;
        };
        if sz_res != 168 {
            continue;
        }
        let Some(res_raw) = data.get(payload_base + o_res as usize..payload_base + (o_res + sz_res) as usize) else {
            continue;
        };
        let tex_hdr = &res_raw[8..];
        let Some(width) = read_u16_le(tex_hdr, 0x16) else { continue };
        let Some(height) = read_u16_le(tex_hdr, 0x18) else { continue };
        let mip_count = tex_hdr[0x1E];
        let Some(logical_size) = read_u32_le(tex_hdr, 0x74) else { continue };
        let guid_str = format_dotnet_guid(&tex_hdr[0x28..0x38]);

        let Some(ch) = locate_chunk_in_manifest(&data, man_off, tbl_off, payload_base, &entries, &guid_str) else {
            continue;
        };
        let pixels = (width as u64) * (height as u64);
        let bpp_hint = if pixels > 0 && (logical_size as u64) >= pixels {
            "BC3/DXT5 (8bpp)".to_string()
        } else {
            "BC1/DXT1 (4bpp)".to_string()
        };
        slots.push(FifamodTextureSlot {
            short_label: build_short_label(&res_name),
            res_name,
            res_index,
            chunk_index: ch.chunk_index,
            width,
            height,
            mip_count,
            logical_size,
            bpp_hint,
            chunk_guid: guid_str,
        });
    }

    Ok(FifamodInspection {
        path: path.display().to_string(),
        version,
        game,
        title,
        author,
        total_entries: cnt,
        texture_slots: slots,
    })
}

/// Compila un archivo `.fifamod` NUEVO a partir de un `.fifamod` base (solo lectura),
/// sustituyendo las texturas indicadas y el icono del mod por el icono oficial de Touchline FC.
pub fn build_fifamod_from_base(
    base_mod: &Path,
    output_mod: &Path,
    replacements: &[TextureReplacement],
    activate_in_mod_manager: bool,
    mod_manager_json: Option<&Path>,
) -> Result<FifamodBuildResult, String> {
    if base_mod == output_mod {
        return Err("La ruta de salida no puede coincidir con el .fifamod base.".to_string());
    }
    let orig = fs::read(base_mod).map_err(|e| format!("Error leyendo .fifamod base: {e}"))?;
    if orig.len() < 64 || &orig[0..8] != b"FIFATOOL" {
        return Err("El archivo base no tiene cabecera FIFATOOL.".to_string());
    }
    let version = read_u32_le(&orig, 8).ok_or("Cabecera truncada")?;
    if version != 29 {
        return Err(format!("Versión FIFATOOL {version} no soportada."));
    }

    let man_off = read_u64_le(&orig, 13).ok_or("man_off inválido")? as usize;
    let tbl_off = read_u64_le(&orig, 29).ok_or("tbl_off inválido")? as usize;
    let cnt = read_u32_le(&orig, 37).ok_or("cnt inválido")? as usize;
    let payload_base = tbl_off + cnt * 16;
    if payload_base > orig.len() {
        return Err("Tabla de payloads fuera de límites.".to_string());
    }

    let mut entries = Vec::with_capacity(cnt);
    for i in 0..cnt {
        let o = read_u64_le(&orig, tbl_off + i * 16).ok_or("Tabla truncada")?;
        let sz = read_u64_le(&orig, tbl_off + i * 16 + 8).ok_or("Tabla truncada")?;
        entries.push((o, sz));
    }

    let mut header_and_manifest = orig[..tbl_off].to_vec();
    let mut replaced_blobs: HashMap<usize, Vec<u8>> = HashMap::new();
    let mut warnings: Vec<String> = Vec::new();

    // 1. Sustituir Entry 0 (Icono del mod) por el icono oficial de Touchline FC
    let mut icon_replaced = false;
    if let Some(&(o0, sz0)) = entries.first() {
        if let Some(first_blob) = orig.get(payload_base + o0 as usize..payload_base + (o0 + sz0) as usize) {
            if first_blob.starts_with(b"\x89PNG\r\n\x1a\n") {
                // Buscar `originalSize` (u64 == sz0) del EmbeddedResource "Icon" en el manifiesto
                if let Some(icon_pos) = find_subslice(&header_and_manifest, b"\x04Icon", man_off) {
                    let sz_bytes = sz0.to_le_bytes();
                    if let Some(sz_rel) = find_subslice(&header_and_manifest[..icon_pos + 64], &sz_bytes, icon_pos) {
                        header_and_manifest[sz_rel..sz_rel + 8]
                            .copy_from_slice(&(TOUCHLINE_ICON_PNG.len() as u64).to_le_bytes());
                        replaced_blobs.insert(0, TOUCHLINE_ICON_PNG.to_vec());
                        icon_replaced = true;
                    }
                }
            }
        }
    }
    if !icon_replaced {
        warnings.push("No se pudo sustituir la entrada de icono del mod; se mantuvo el original.".to_string());
    }

    // 2. Marcar título con "TFC" si el base es "ATM" (misma longitud 3 bytes para no desplazar offsets)
    if let Some(atm_pos) = find_subslice(&header_and_manifest[..80.min(header_and_manifest.len())], b"\x03ATM", 40) {
        header_and_manifest[atm_pos + 1..atm_pos + 4].copy_from_slice(b"TFC");
    }

    // 3. Reemplazar cada textura solicitada
    let mut replaced_count = 0usize;
    for rep in replacements {
        let res_pos = find_subslice(&orig[..tbl_off], rep.res_name.as_bytes(), man_off)
            .ok_or_else(|| format!("Recurso no encontrado en el .fifamod base: {}", rep.res_name))?;
        let res_index = read_u32_le(&orig, res_pos - 5).ok_or("res_index inválido")? as usize;
        let &(o_res, sz_res) = entries.get(res_index).ok_or("res_index fuera de rango")?;
        if sz_res != 168 {
            return Err(format!("El recurso {} no es un TextureAsset RES de 168 B.", rep.res_name));
        }
        let res_raw = &orig[payload_base + o_res as usize..payload_base + (o_res + sz_res) as usize];
        let tex_hdr = &res_raw[8..];
        let width = read_u16_le(tex_hdr, 0x16).ok_or("width inválido")? as u32;
        let height = read_u16_le(tex_hdr, 0x18).ok_or("height inválido")? as u32;
        let mip_count = tex_hdr[0x1E];
        let logical_size = read_u32_le(tex_hdr, 0x74).ok_or("logical_size inválido")?;
        let guid_str = format_dotnet_guid(&tex_hdr[0x28..0x38]);

        let ch = locate_chunk_in_manifest(&orig, man_off, tbl_off, payload_base, &entries, &guid_str)
            .ok_or_else(|| format!("No se pudo verificar el Chunk GUID {guid_str} para {}", rep.res_name))?;

        let img = image::open(&rep.png_path)
            .map_err(|e| format!("No se pudo abrir la imagen {}: {e}", rep.png_path))?;

        let pixels = (width as u64) * (height as u64);
        let use_bc3 = pixels > 0 && (logical_size as u64) >= pixels;
        let mip_bytes = build_mipchain(&img, width, height, mip_count, use_bc3);
        if mip_bytes.len() != logical_size as usize {
            return Err(format!(
                "Tamaño codificado ({}) != logicalSize esperado ({}) para {} ({}x{}, {} mips).",
                mip_bytes.len(),
                logical_size,
                rep.res_name,
                width,
                height,
                mip_count
            ));
        }

        let cas_payload = wrap_frostbite_cas_uncompressed(&mip_bytes);
        let new_sha = sha1_digest(&cas_payload);
        header_and_manifest[ch.sha_off..ch.sha_off + 20].copy_from_slice(&new_sha);
        header_and_manifest[ch.range_end_off..ch.range_end_off + 4]
            .copy_from_slice(&(cas_payload.len() as u32).to_le_bytes());

        replaced_blobs.insert(ch.chunk_index, cas_payload);
        replaced_count += 1;
    }

    // 4. Reconstruir tabla (offset, size) + payloads contiguos
    let mut new_table = Vec::with_capacity(cnt * 16);
    let mut new_payloads = Vec::new();
    let mut cur_off: u64 = 0;
    for i in 0..cnt {
        let slice: &[u8] = if let Some(rep_blob) = replaced_blobs.get(&i) {
            rep_blob.as_slice()
        } else {
            let (o_i, sz_i) = entries[i];
            &orig[payload_base + o_i as usize..payload_base + (o_i + sz_i) as usize]
        };
        new_table.extend_from_slice(&cur_off.to_le_bytes());
        new_table.extend_from_slice(&(slice.len() as u64).to_le_bytes());
        new_payloads.extend_from_slice(slice);
        cur_off += slice.len() as u64;
    }

    if let Some(parent) = output_mod.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("No se pudo crear carpeta destino: {e}"))?;
    }
    let mut final_bytes = Vec::with_capacity(header_and_manifest.len() + new_table.len() + new_payloads.len());
    final_bytes.extend_from_slice(&header_and_manifest);
    final_bytes.extend_from_slice(&new_table);
    final_bytes.extend_from_slice(&new_payloads);
    fs::write(output_mod, &final_bytes).map_err(|e| format!("No se pudo escribir {}: {e}", output_mod.display()))?;

    // 5. Activar opcionalmente en FIFA Mod Manager.json (con copia .bak)
    let mut mod_manager_activated = false;
    if activate_in_mod_manager {
        if let Some(mm_json) = mod_manager_json {
            let mod_filename = output_mod
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("touchline_kits.fifamod");
            match activate_mod_in_manager_json(mm_json, mod_filename) {
                Ok(()) => mod_manager_activated = true,
                Err(e) => warnings.push(format!("No se pudo activar en FIFA Mod Manager.json: {e}")),
            }
        }
    }

    Ok(FifamodBuildResult {
        output_path: output_mod.display().to_string(),
        size_bytes: final_bytes.len() as u64,
        replaced_count,
        icon_replaced,
        mod_manager_activated,
        warnings,
    })
}

/// Activa un `.fifamod` en el perfil FC25 de `FIFA Mod Manager.json` haciendo primero un `.bak`.
pub fn activate_mod_in_manager_json(mm_json: &Path, mod_filename: &str) -> Result<(), String> {
    if !mm_json.exists() {
        return Err(format!("No existe {}", mm_json.display()));
    }
    let raw = fs::read_to_string(mm_json).map_err(|e| format!("Error leyendo JSON: {e}"))?;
    let mut doc: serde_json::Value =
        serde_json::from_str(&raw).map_err(|e| format!("JSON inválido: {e}"))?;

    // Copia de seguridad antes de tocar nada
    let bak = mm_json.with_extension("json.touchline.bak");
    if !bak.exists() {
        let _ = fs::write(&bak, &raw);
    }

    let fc25_profiles = doc
        .get_mut("Profiles")
        .and_then(|p| p.get_mut("FC25"))
        .and_then(|arr| arr.as_array_mut())
        .ok_or("No se encontró Profiles.FC25 en FIFA Mod Manager.json")?;

    let profile = fc25_profiles
        .first_mut()
        .ok_or("Profiles.FC25 está vacío en FIFA Mod Manager.json")?;

    let applied = profile
        .get_mut("AppliedMods")
        .and_then(|a| a.as_array_mut())
        .ok_or("No se encontró AppliedMods en el perfil FC25")?;

    let mut found = false;
    for item in applied.iter_mut() {
        if item.get("ModFilePath").and_then(|v| v.as_str()) == Some(mod_filename) {
            item["IsEnabled"] = serde_json::Value::Bool(true);
            found = true;
            break;
        }
    }
    if !found {
        applied.push(serde_json::json!({
            "ModFilePath": mod_filename,
            "IsEnabled": true
        }));
    }

    let pretty = serde_json::to_string_pretty(&doc).map_err(|e| format!("Error serializando JSON: {e}"))?;
    fs::write(mm_json, pretty).map_err(|e| format!("Error escribiendo JSON: {e}"))?;
    Ok(())
}

/// Exporta un minikit PNG a `.dds` (DXT5 con transparencia) en el Legacy Explorer de Live Editor
/// (`C:\FC 25 Live Editor\mods\legacy\data\ui\imgAssets\kits\j{kit_type}_{team_id}_0.dds`)
/// y guarda una copia PNG local en `library_dir` para mostrarlo en la UI de Touchline FC.
pub fn export_legacy_minikit(
    png_path: &Path,
    team_id: i64,
    kit_type: i64,
    le_legacy_root: &Path,
    library_dir: &Path,
) -> Result<MinikitExportResult, String> {
    let img = image::open(png_path).map_err(|e| format!("No se pudo abrir PNG de minikit: {e}"))?;
    // Los minikits de EA FC 25 son cuadrados con canal alfa (256x256 o 512x512). Usamos 512x512 si el origen es >= 512, si no 256x256.
    let (src_w, src_h) = img.dimensions();
    let target_dim = if src_w.max(src_h) >= 512 { 512 } else { 256 };
    let rgba = img.resize_exact(target_dim, target_dim, FilterType::Lanczos3).to_rgba8();

    let dds_data = build_dxt5_dds(&rgba);
    let legacy_dir = le_legacy_root.join("data").join("ui").join("imgAssets").join("kits");
    fs::create_dir_all(&legacy_dir).map_err(|e| format!("No se pudo crear carpeta legacy kits: {e}"))?;
    let dds_name = format!("j{kit_type}_{team_id}_0.dds");
    let legacy_dds_path = legacy_dir.join(&dds_name);
    fs::write(&legacy_dds_path, &dds_data)
        .map_err(|e| format!("No se pudo escribir {}: {e}", legacy_dds_path.display()))?;

    fs::create_dir_all(library_dir).map_err(|e| format!("No se pudo crear biblioteca de kits: {e}"))?;
    let library_png_path = library_dir.join(format!("minikit_{team_id}_{kit_type}.png"));
    rgba.save(&library_png_path)
        .map_err(|e| format!("No se pudo guardar copia PNG del minikit: {e}"))?;

    Ok(MinikitExportResult {
        legacy_dds_path: legacy_dds_path.display().to_string(),
        library_png_path: library_png_path.display().to_string(),
        width: target_dim,
        height: target_dim,
        dds_bytes: dds_data.len() as u64,
    })
}

/// Resuelve rutas estándar de Live Editor legacy y FIFA Mod Manager en Windows.
pub fn default_le_legacy_root() -> PathBuf {
    PathBuf::from(r"C:\FC 25 Live Editor\mods\legacy")
}

pub fn default_mod_manager_root() -> Option<PathBuf> {
    let candidates = [
        PathBuf::from(r"F:\Programas\FIFA Mod Manager v1.2.1\FIFA Mod Manager v1.2.1"),
        PathBuf::from(r"C:\Program Files\FIFA Mod Manager"),
        PathBuf::from(r"C:\FIFA Mod Manager"),
    ];
    candidates.into_iter().find(|p| p.exists())
}

// ---------------------------------------------------------------------------
// Importador de ZIP de FIFA Kit Creator por slot (Local/Visitante/Portero/3ª/4ª)
// ---------------------------------------------------------------------------

/// Estado persistido de un slot de equipación importado desde ZIP de FIFA Kit Creator.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClubKitSlotState {
    pub team_id: i64,
    pub kit_type: i64,
    pub source_zip_name: String,
    pub jersey_color: Option<String>,
    pub shorts_color: Option<String>,
    pub socks_color: Option<String>,
    pub crest_color: Option<String>,
    pub crest_shorts_color: Option<String>,
    pub brand_jersey_color: Option<String>,
    pub brand_shorts_color: Option<String>,
    pub blank_png: Option<String>,
    pub minikit_png: Option<String>,
    pub minikit_legacy_dds: Option<String>,
    pub teamkit_fields: HashMap<String, i64>,
}

fn parse_hex_rgb(hex: &str) -> Option<(i64, i64, i64)> {
    let clean = hex.trim().trim_start_matches('#').trim_start_matches("0x");
    if clean.len() != 6 {
        return None;
    }
    let r = i64::from_str_radix(&clean[0..2], 16).ok()?;
    let g = i64::from_str_radix(&clean[2..4], 16).ok()?;
    let b = i64::from_str_radix(&clean[4..6], 16).ok()?;
    Some((r, g, b))
}

/// Parsea `settings.json` / `config.json` / `teamkits.json` exportado por FIFA Kit Creator
/// y extrae campos numéricos compatibles con las tablas `teamkits` y `competitionkits` de EA FC 25.
pub fn parse_kit_creator_settings(json_str: &str) -> HashMap<String, i64> {
    let mut fields: HashMap<String, i64> = HashMap::new();
    let Ok(val) = serde_json::from_str::<serde_json::Value>(json_str) else {
        return fields;
    };
    let Some(obj) = val.as_object() else {
        return fields;
    };

    // 1. Campos numéricos planos de EA FC 25 (si el JSON ya usa nombres de columna de teamkits)
    for (k, v) in obj {
        let low = k.to_lowercase();
        if let Some(n) = v.as_i64() {
            if low.contains("color")
                || low.contains("collar")
                || low.contains("shorts")
                || low.contains("font")
                || low.contains("percent")
                || low.contains("jersey")
                || low.contains("number")
                || low.contains("name")
            {
                fields.insert(low, n);
            }
        }
    }

    // 2. Campos en formato FIFA Kit Creator (`settings.json`: colores hex y estilos)
    let mut put_hex = |json_keys: &[&str], ea_prefix: &str| {
        for jk in json_keys {
            if let Some(s) = obj.get(*jk).and_then(|v| v.as_str()) {
                if let Some((r, g, b)) = parse_hex_rgb(s) {
                    fields.insert(format!("{ea_prefix}r"), r);
                    fields.insert(format!("{ea_prefix}g"), g);
                    fields.insert(format!("{ea_prefix}b"), b);
                    return;
                }
            }
        }
    };
    put_hex(&["teamColor1", "teamcolorprim", "primaryColor", "kitColor1"], "teamcolorprim");
    put_hex(&["teamColor2", "teamcolorsec", "secondaryColor", "kitColor2"], "teamcolorsec");
    put_hex(&["teamColor3", "teamcolorter", "tertiaryColor", "kitColor3"], "teamcolorter");
    put_hex(&["jerseyNumberColor", "numberColor", "numberColor1", "jerseyNumberColor1"], "jerseynumbercolorprim");
    put_hex(&["jerseyNumberColor2", "numberColor2"], "jerseynumbercolorsec");
    put_hex(&["jerseyNumberColor3", "numberColor3"], "jerseynumbercolorter");
    put_hex(&["jerseyNameColor", "nameColor"], "jerseynamecolor");
    put_hex(&["jerseyNameOutlineColor", "nameOutlineColor"], "jerseynameoutlinecolor");
    put_hex(&["shortsNumberColor", "shortsNumberColor1"], "shortsnumbercolorprim");
    put_hex(&["shortsNumberColor2"], "shortsnumbercolorsec");
    put_hex(&["shortsNumberColor3"], "shortsnumbercolorter");

    let mut put_int = |json_keys: &[&str], ea_col: &str| {
        for jk in json_keys {
            if let Some(v) = obj.get(*jk) {
                let parsed = v.as_i64().or_else(|| v.as_str().and_then(|s| s.parse::<i64>().ok()));
                if let Some(n) = parsed {
                    fields.insert(ea_col.to_string(), n);
                    return;
                }
            }
        }
    };
    put_int(&["collar", "collarGeometry", "collarGeometryType", "collargeometrytype"], "collargeometrytype");
    put_int(&["collarStyle", "jerseyCollarStyleType", "jerseycollarstyletype"], "jerseycollarstyletype");
    put_int(&["shortsStyle", "shortsstyle"], "shortsstyle");
    put_int(&["numberFont", "numberFontType", "numberfonttype"], "numberfonttype");
    put_int(&["nameFont", "nameFontType", "namefonttype"], "namefonttype");
    put_int(&["teamColor1Percent", "teamcolorprimpercent"], "teamcolorprimpercent");
    put_int(&["teamColor2Percent", "teamcolorsecpercent"], "teamcolorsecpercent");
    put_int(&["teamColor3Percent", "teamcolortertpercent"], "teamcolortertpercent");

    fields
}

/// Persiste un override de `teamkits` + `competitionkits` en `%USERPROFILE%\Documents\TouchlineFC\bridge\kit_overrides.json`
/// para que `touchline_bridge.lua` lo reaplique automáticamente cada vez que se recargue la carrera.
pub fn upsert_bridge_kit_override(
    bridge_dir: &Path,
    team_id: i64,
    kit_type: i64,
    fields: &HashMap<String, i64>,
    apply_competitionkits: bool,
) -> Result<(), String> {
    if fields.is_empty() {
        return Ok(());
    }
    fs::create_dir_all(bridge_dir).map_err(|e| format!("No se pudo crear carpeta bridge: {e}"))?;
    let path = bridge_dir.join("kit_overrides.json");
    let mut root: serde_json::Map<String, serde_json::Value> = if path.exists() {
        fs::read_to_string(&path)
            .ok()
            .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
            .and_then(|v| v.as_object().cloned())
            .unwrap_or_default()
    } else {
        serde_json::Map::new()
    };
    let key = format!("{team_id}_{kit_type}");
    let mut fields_obj = serde_json::Map::new();
    for (k, v) in fields {
        fields_obj.insert(k.clone(), serde_json::Value::Number((*v).into()));
    }
    root.insert(
        key,
        serde_json::json!({
            "teamid": team_id,
            "teamkittypeid": kit_type,
            "apply_competitionkits": apply_competitionkits,
            "fields": fields_obj,
        }),
    );
    let serialized = serde_json::to_string_pretty(&serde_json::Value::Object(root))
        .map_err(|e| format!("Error serializando kit_overrides.json: {e}"))?;
    fs::write(&path, serialized).map_err(|e| format!("Error escribiendo kit_overrides.json: {e}"))?;
    Ok(())
}

/// Extrae un `.zip` descargado de FIFA Kit Creator y lo asigna a `(team_id, kit_type)`:
/// - Descomprime texturas (`jersey`, `shorts`, `socks`, `crest`, `brand`, `blank`).
/// - Exporta automáticamente el minikit a `Legacy\data\ui\imgAssets\kits\j{kit_type}_{team_id}_0.dds` (DXT5)
///   y guarda copia PNG para la interfaz de Touchline FC.
/// - Parsea `settings.json` / `teamkits` y persiste los metadatos en `kit_overrides.json`.
pub fn import_kit_zip_slot(
    zip_path: &Path,
    team_id: i64,
    kit_type: i64,
    library_dir: &Path,
    le_legacy_root: &Path,
    bridge_dir: &Path,
) -> Result<ClubKitSlotState, String> {
    let file = fs::File::open(zip_path)
        .map_err(|e| format!("No se pudo abrir el ZIP {}: {e}", zip_path.display()))?;
    let mut archive = zip::ZipArchive::new(file)
        .map_err(|e| format!("El archivo no es un ZIP válido: {e}"))?;

    let slot_dir = library_dir
        .join(format!("team_{team_id}"))
        .join(format!("slot_{kit_type}"));
    if slot_dir.exists() {
        let _ = fs::remove_dir_all(&slot_dir);
    }
    fs::create_dir_all(&slot_dir).map_err(|e| format!("No se pudo crear carpeta del slot: {e}"))?;

    let mut state = ClubKitSlotState {
        team_id,
        kit_type,
        source_zip_name: zip_path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("kit.zip")
            .to_string(),
        jersey_color: None,
        shorts_color: None,
        socks_color: None,
        crest_color: None,
        crest_shorts_color: None,
        brand_jersey_color: None,
        brand_shorts_color: None,
        blank_png: None,
        minikit_png: None,
        minikit_legacy_dds: None,
        teamkit_fields: HashMap::new(),
    };

    let mut direct_minikit_dds: Option<Vec<u8>> = None;
    let mut raw_minikit_png: Option<PathBuf> = None;

    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|e| format!("Error leyendo entrada ZIP: {e}"))?;
        if entry.is_dir() {
            continue;
        }
        let raw_name = entry.name().replace('\\', "/");
        let file_name = Path::new(&raw_name)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_string();
        if file_name.is_empty() {
            continue;
        }
        let low = file_name.to_lowercase();
        let full_low = raw_name.to_lowercase();

        // Leer bytes de la entrada
        let mut buf = Vec::new();
        std::io::Read::read_to_end(&mut entry, &mut buf)
            .map_err(|e| format!("Error extrayendo {file_name}: {e}"))?;

        if low.ends_with(".json") && (low.contains("setting") || low.contains("config") || low.contains("teamkit")) {
            let txt = String::from_utf8_lossy(&buf);
            let parsed = parse_kit_creator_settings(&txt);
            for (k, v) in parsed {
                state.teamkit_fields.insert(k, v);
            }
            let _ = fs::write(slot_dir.join(&file_name), &buf);
            continue;
        }

        // Si el ZIP es un pack con varias carpetas (p. ej. Primera_240_0, Segunda_240_1...),
        // preferimos los archivos cuya carpeta o nombre corresponda al kit_type elegido.
        let slot_matches_pack = full_low.contains(&format!("_{kit_type}/"))
            || full_low.contains(&format!("j{kit_type}_"))
            || (!full_low.contains("primera_")
                && !full_low.contains("segunda_")
                && !full_low.contains("tercera_")
                && !full_low.contains("portero_"));

        if !slot_matches_pack {
            continue;
        }

        if low.ends_with(".dds") && (low.contains("minikit") || full_low.contains("imgassets/kits/") || low.starts_with(&format!("j{kit_type}_"))) {
            direct_minikit_dds = Some(buf);
            continue;
        }

        if low.ends_with(".png") || low.ends_with(".webp") || low.ends_with(".jpg") || low.ends_with(".jpeg") {
            let dest = slot_dir.join(&file_name);
            fs::write(&dest, &buf).map_err(|e| format!("No se pudo guardar {file_name}: {e}"))?;
            let dest_str = dest.display().to_string();

            if low.contains("minikit") || low.starts_with(&format!("j{kit_type}_")) {
                raw_minikit_png = Some(dest);
            } else if low == "blank.png" || low.starts_with("blank") {
                state.blank_png = Some(dest_str);
            } else if low.contains("brand") && low.contains("short") && (low.contains("color") || !low.contains("normal") && !low.contains("coeff")) {
                state.brand_shorts_color = Some(dest_str);
            } else if low.contains("brand") && (low.contains("color") || (!low.contains("normal") && !low.contains("coeff"))) {
                state.brand_jersey_color = Some(dest_str);
            } else if low.contains("crest") && low.contains("short") && (low.contains("color") || (!low.contains("normal") && !low.contains("coeff"))) {
                state.crest_shorts_color = Some(dest_str);
            } else if low.contains("crest") && (low.contains("color") || (!low.contains("normal") && !low.contains("coeff"))) {
                state.crest_color = Some(dest_str);
            } else if (low.contains("jersey") || low.contains("shirt") || low.contains("kit_color"))
                && !low.contains("normal")
                && !low.contains("coeff")
                && !low.contains("taa")
                && !low.contains("brand")
            {
                state.jersey_color = Some(dest_str);
            } else if low.contains("short")
                && !low.contains("normal")
                && !low.contains("coeff")
                && !low.contains("taa")
                && !low.contains("brand")
                && !low.contains("crest")
            {
                state.shorts_color = Some(dest_str);
            } else if low.contains("sock") && !low.contains("normal") && !low.contains("coeff") && !low.contains("taa") {
                state.socks_color = Some(dest_str);
            }
        }
    }

    // Exportar minikit al Legacy Explorer de Live Editor + biblioteca local
    if let Some(ref mk_png) = raw_minikit_png {
        if let Ok(res) = export_legacy_minikit(mk_png, team_id, kit_type, le_legacy_root, library_dir) {
            state.minikit_png = Some(res.library_png_path);
            state.minikit_legacy_dds = Some(res.legacy_dds_path);
        }
    } else if let Some(dds_bytes) = direct_minikit_dds {
        let legacy_dir = le_legacy_root.join("data").join("ui").join("imgAssets").join("kits");
        if fs::create_dir_all(&legacy_dir).is_ok() {
            let dds_path = legacy_dir.join(format!("j{kit_type}_{team_id}_0.dds"));
            if fs::write(&dds_path, &dds_bytes).is_ok() {
                state.minikit_legacy_dds = Some(dds_path.display().to_string());
            }
        }
    }

    // Persistir teamkits/competitionkits automáticamente en kit_overrides.json
    if !state.teamkit_fields.is_empty() {
        let _ = upsert_bridge_kit_override(bridge_dir, team_id, kit_type, &state.teamkit_fields, true);
    }

    // Guardar manifest del slot
    let manifest_path = slot_dir.join("slot_manifest.json");
    let manifest_json = serde_json::to_string_pretty(&state)
        .map_err(|e| format!("Error serializando slot_manifest.json: {e}"))?;
    fs::write(&manifest_path, manifest_json)
        .map_err(|e| format!("Error escribiendo slot_manifest.json: {e}"))?;

    Ok(state)
}

/// Lista todos los slots de equipación importados desde ZIP para un club.
pub fn list_club_kit_slots(team_id: i64, library_dir: &Path) -> Vec<ClubKitSlotState> {
    let team_dir = library_dir.join(format!("team_{team_id}"));
    let mut out = Vec::new();
    if let Ok(rd) = fs::read_dir(&team_dir) {
        for entry in rd.flatten() {
            let mp = entry.path().join("slot_manifest.json");
            if let Ok(raw) = fs::read_to_string(&mp) {
                if let Ok(st) = serde_json::from_str::<ClubKitSlotState>(&raw) {
                    out.push(st);
                }
            }
        }
    }
    out.sort_by_key(|s| s.kit_type);
    out
}

/// Empareja los slots ZIP importados de un club con las ranuras internas del `.fifamod` base
/// y compila el mod completo (`touchline_kits.fifamod`) con el icono de Touchline FC.
pub fn build_club_fifamod_from_slots(
    team_id: i64,
    base_mod: &Path,
    output_mod: &Path,
    library_dir: &Path,
    activate_in_mod_manager: bool,
    mod_manager_json: Option<&Path>,
) -> Result<FifamodBuildResult, String> {
    let slots = list_club_kit_slots(team_id, library_dir);
    if slots.is_empty() {
        return Err("No hay ningún ZIP de equipación asignado todavía para este club.".to_string());
    }
    let inspection = inspect_fifamod(base_mod)?;
    let mut replacements: Vec<TextureReplacement> = Vec::new();

    for st in &slots {
        // Carpeta esperada en Frostbite para cada slot estándar del club
        let folder_hints: Vec<String> = match st.kit_type {
            0 => vec![format!("_{team_id}/home_0_0/"), format!("_{team_id}_0_0")],
            1 => vec![format!("_{team_id}/away_1_0/"), format!("_{team_id}_1_0")],
            2 => vec![format!("_{team_id}/goalie_home_2_0/"), format!("_{team_id}_2_0")],
            3 => vec![format!("_{team_id}/third_3_0/"), format!("_{team_id}_3_0")],
            _ => vec![format!("_{team_id}/"), format!("_{}_0", st.kit_type)],
        };

        for tex in &inspection.texture_slots {
            if !tex.res_name.ends_with("_color") {
                continue;
            }
            let rlow = tex.res_name.to_lowercase();
            let matches_slot = folder_hints.iter().any(|h| rlow.contains(h));
            if !matches_slot {
                continue;
            }
            let file_part = rlow.rsplit('/').next().unwrap_or("");
            let chosen_png: Option<&String> = if file_part.starts_with("brand_shorts_") {
                st.brand_shorts_color.as_ref().or(st.blank_png.as_ref())
            } else if file_part.starts_with("brand_jersey_") {
                st.brand_jersey_color.as_ref().or(st.blank_png.as_ref())
            } else if file_part.starts_with("crest_shorts_") {
                st.crest_shorts_color.as_ref().or(st.blank_png.as_ref())
            } else if file_part.starts_with("crest_") {
                st.crest_color.as_ref().or(st.blank_png.as_ref())
            } else if file_part.starts_with("jersey_") {
                st.jersey_color.as_ref()
            } else if file_part.starts_with("shorts_") {
                st.shorts_color.as_ref()
            } else if file_part.starts_with("socks_") {
                st.socks_color.as_ref()
            } else {
                None
            };
            if let Some(png) = chosen_png {
                replacements.push(TextureReplacement {
                    res_name: tex.res_name.clone(),
                    png_path: png.clone(),
                });
            }
        }
    }

    if replacements.is_empty() {
        return Err(format!(
            "Ningún slot asignado coincidió con las texturas del .fifamod base ({}). Asegúrate de elegir un .fifamod base que contenga las equipaciones del club #{team_id}.",
            base_mod.display()
        ));
    }

    build_fifamod_from_base(
        base_mod,
        output_mod,
        &replacements,
        activate_in_mod_manager,
        mod_manager_json,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_kit_creator_settings_handles_hex_and_ea_fields() {
        let sample = r##"{
            "teamColor1": "#ac1b1b",
            "teamColor2": "#ffffff",
            "jerseyNumberColor": "#1c5099",
            "collarGeometryType": 22,
            "shortsStyle": 0,
            "numberFontType": 267
        }"##;
        let map = parse_kit_creator_settings(sample);
        assert_eq!(map.get("teamcolorprimr"), Some(&0xac));
        assert_eq!(map.get("teamcolorprimg"), Some(&0x1b));
        assert_eq!(map.get("teamcolorprimb"), Some(&0x1b));
        assert_eq!(map.get("jerseynumbercolorprimr"), Some(&0x1c));
        assert_eq!(map.get("collargeometrytype"), Some(&22));
        assert_eq!(map.get("numberfonttype"), Some(&267));
    }

    #[test]
    fn sha1_matches_rfc3174_vectors() {
        let d = sha1_digest(b"abc");
        let hex: String = d.iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(hex, "a9993e364706816aba3e25717850c26c9cd0d89d");

        let d_empty = sha1_digest(b"");
        let hex_empty: String = d_empty.iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(hex_empty, "da39a3ee5e6b4b0d3255bfef95601890afd80709");
    }

    #[test]
    fn bc1_and_dxt5_dds_sizes_are_exact() {
        let img = RgbaImage::from_pixel(256, 256, image::Rgba([16, 185, 129, 255]));
        let bc1 = encode_bc1_surface(&img);
        assert_eq!(bc1.len(), 256 * 256 / 2);

        let dds = build_dxt5_dds(&img);
        assert_eq!(&dds[0..4], b"DDS ");
        assert_eq!(&dds[84..88], b"DXT5");
        assert_eq!(dds.len(), 128 + 256 * 256);
    }

    #[test]
    fn cas_uncompressed_framing_preserves_length() {
        let raw = vec![0xABu8; 70_000];
        let cas = wrap_frostbite_cas_uncompressed(&raw);
        // 32768 + 32768 + 4464 = 3 bloques * 8 bytes de cabecera + 70000 bytes
        assert_eq!(cas.len(), 70_000 + 3 * 8);
        assert_eq!(&cas[0..8], &[0x00, 0x00, 0x80, 0x00, 0x00, 0x70, 0x80, 0x00]);
    }
}

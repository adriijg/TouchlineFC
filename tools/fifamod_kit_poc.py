#!/usr/bin/env python3
"""
Touchline FC — Prueba de concepto (Paso 1) de generación de .fifamod (FIFATOOL v29).

Lee una COPIA en solo lectura de un .fifamod base (p. ej. atm_mod.fifamod),
genera una textura de camiseta 2048x2048 de prueba (con 12 mipmaps codificados
en BC1/DXT1 y empaquetados en bloques CAS estándar sin compresión `00 70`) y
escribe un archivo .fifamod NUEVO (sin tocar jamás el original).
"""

from __future__ import annotations

import argparse
import hashlib
import struct
import sys
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw, ImageFont


def encode_bc1_mip(img: Image.Image) -> bytes:
    """Codifica una imagen PIL RGB a formato BC1 / DXT1 (8 bytes por bloque 4x4)."""
    w, h = img.size
    # Frostbite / DXGI requiere múltiplos de 4 en cada mip (para 2x2 y 1x1 se rellena a 4x4)
    pw = max(4, (w + 3) & ~3)
    ph = max(4, (h + 3) & ~3)
    rgb = np.asarray(img.convert("RGB"), dtype=np.uint8)
    if pw != w or ph != h:
        padded = np.zeros((ph, pw, 3), dtype=np.uint8)
        padded[:h, :w] = rgb
        if w < pw:
            padded[:h, w:] = rgb[:, -1:]
        if h < ph:
            padded[h:, :] = padded[h - 1 : h, :]
        rgb = padded

    # Reorganizar en bloques (bh, bw, 16, 3)
    bh, bw = ph // 4, pw // 4
    blocks = rgb.reshape(bh, 4, bw, 4, 3).transpose(0, 2, 1, 3, 4).reshape(-1, 16, 3)

    # Color mínimo y máximo por bloque (rápido y limpio para BC1)
    c_min = blocks.min(axis=1)  # (N, 3)
    c_max = blocks.max(axis=1)  # (N, 3)

    # Convertir a RGB565
    def to_rgb565(c: np.ndarray) -> np.ndarray:
        r = (c[:, 0].astype(np.uint16) >> 3) << 11
        g = (c[:, 1].astype(np.uint16) >> 2) << 5
        b = c[:, 2].astype(np.uint16) >> 3
        return r | g | b

    def from_rgb565(v: np.ndarray) -> np.ndarray:
        r = ((v >> 11) & 0x1F) * 255 // 31
        g = ((v >> 5) & 0x3F) * 255 // 63
        b = (v & 0x1F) * 255 // 31
        return np.stack([r, g, b], axis=-1).astype(np.int32)

    v0 = to_rgb565(c_max)
    v1 = to_rgb565(c_min)

    # En BC1 opaco (4 colores), c0 debe ser > c1. Si son iguales, c0=c1 -> índice 0 para todos.
    swap = v0 < v1
    v0_f = np.where(swap, v1, v0)
    v1_f = np.where(swap, v0, v1)

    p0 = from_rgb565(v0_f)  # (N, 3)
    p1 = from_rgb565(v1_f)  # (N, 3)
    p2 = (2 * p0 + p1) // 3
    p3 = (p0 + 2 * p1) // 3
    palette = np.stack([p0, p1, p2, p3], axis=1)  # (N, 4, 3)

    # Distancia cuadrática de cada uno de los 16 píxeles a los 4 colores de paleta
    diff = blocks.astype(np.int32)[:, :, None, :] - palette[:, None, :, :]  # (N, 16, 4, 3)
    dist = (diff * diff).sum(axis=-1)  # (N, 16, 4)
    idx = dist.argmin(axis=-1).astype(np.uint32)  # (N, 16), valores 0..3

    # Empaquetar 16 índices de 2 bits en un u32 little-endian
    shifts = (np.arange(16, dtype=np.uint32) * 2)[None, :]
    bits = (idx << shifts).sum(axis=1, dtype=np.uint32)

    # Empaquetar (v0_f: u16, v1_f: u16, bits: u32) = 8 bytes por bloque
    out = np.empty(blocks.shape[0], dtype=[("c0", "<u2"), ("c1", "<u2"), ("bits", "<u4")])
    out["c0"] = v0_f
    out["c1"] = v1_f
    out["bits"] = bits
    return out.tobytes()


def build_bc1_mipchain(base_img: Image.Image, mip_count: int = 12) -> bytes:
    """Genera los `mip_count` niveles de mipmap en BC1 concatenados."""
    img = base_img.convert("RGB").resize((2048, 2048), Image.Resampling.LANCZOS)
    chunks: list[bytes] = []
    w, h = 2048, 2048
    for level in range(mip_count):
        cur = img if level == 0 else img.resize((w, h), Image.Resampling.LANCZOS)
        chunks.append(encode_bc1_mip(cur))
        w = max(1, w // 2)
        h = max(1, h // 2)
    return b"".join(chunks)


def wrap_frostbite_cas_uncompressed(raw: bytes, block_size: int = 0x8000) -> bytes:
    """Empaqueta bytes crudos en bloques CAS de Frostbite sin compresión (`00 70`)."""
    out = bytearray()
    n = len(raw)
    pos = 0
    while pos < n:
        chunk = raw[pos : pos + block_size]
        sz = len(chunk)
        # Cabecera CAS de 8 bytes: >I uncompressed_size, 0x00 (raw), 0x70, >H compressed_size
        out += struct.pack(">IBBH", sz, 0x00, 0x70, sz)
        out += chunk
        pos += sz
    return bytes(out)


def generate_test_jersey_png(out_png: Path) -> Image.Image:
    """Genera una camiseta 2048x2048 inconfundible (franjas verdes/doradas + texto TOUCHLINE FC)."""
    img = Image.new("RGB", (2048, 2048), (12, 58, 38))
    draw = ImageDraw.Draw(img)

    # Franjas verticales verde esmeralda y dorado oscuro para reconocerla al instante en el juego
    stripe_w = 128
    for x in range(0, 2048, stripe_w * 2):
        draw.rectangle([x, 0, x + stripe_w - 1, 2047], fill=(16, 185, 129))
        draw.rectangle([x + stripe_w, 0, x + stripe_w * 2 - 1, 2047], fill=(15, 23, 42))

    # Banda horizontal dorada en el pecho y mangas
    draw.rectangle([0, 760, 2047, 1020], fill=(234, 179, 8))
    draw.rectangle([0, 760, 2047, 785], fill=(255, 255, 255))
    draw.rectangle([0, 995, 2047, 1020], fill=(255, 255, 255))

    # Texto grande repetido para que sea visible en frente y espalda
    try:
        font = ImageFont.truetype("arialbd.ttf", 110)
    except Exception:
        font = ImageFont.load_default()
    for tx in (260, 1180):
        draw.text((tx, 830), "TOUCHLINE", fill=(15, 23, 42), font=font)

    img.save(out_png)
    return img


def repack_fifamod(
    base_mod: Path,
    out_mod: Path,
    png_path: Path | None,
    preview_png: Path,
    target_res_name: str = "content/character/kit/kit_0/atletico_de_madrid_240/home_0_0/jersey_240_0_0_color",
) -> None:
    if base_mod.resolve() == out_mod.resolve():
        raise ValueError("El archivo de salida no puede ser igual al mod original.")

    orig_bytes = base_mod.read_bytes()
    orig_sha256 = hashlib.sha256(orig_bytes).hexdigest()
    print(f"[INFO] Mod base (solo lectura): {base_mod} ({len(orig_bytes):,} bytes, SHA-256={orig_sha256[:16]}...)")

    if orig_bytes[:8] != b"FIFATOOL":
        raise ValueError("El archivo base no tiene cabecera FIFATOOL.")
    ver = struct.unpack_from("<I", orig_bytes, 8)[0]
    if ver != 29:
        raise ValueError(f"Versión FIFATOOL no soportada: {ver} (se esperaba 29).")

    man_off = struct.unpack_from("<Q", orig_bytes, 13)[0]
    tbl_off = struct.unpack_from("<Q", orig_bytes, 29)[0]
    cnt = struct.unpack_from("<I", orig_bytes, 37)[0]
    payload_base = tbl_off + cnt * 16
    entries = [list(struct.unpack_from("<QQ", orig_bytes, tbl_off + i * 16)) for i in range(cnt)]

    # 1. Localizar RES de la camiseta y extraer ChunkId (GUID)
    res_pos = orig_bytes.find(target_res_name.encode("ascii"), man_off, tbl_off)
    if res_pos == -1:
        raise ValueError(f"No se encontró el recurso '{target_res_name}' en el manifiesto.")
    # Justo antes del string (precedido por 1 byte de longitud 7-bit) está el u32 resource_index
    res_idx = struct.unpack_from("<I", orig_bytes, res_pos - 5)[0]
    o_res, sz_res = entries[res_idx]
    res_raw = orig_bytes[payload_base + o_res : payload_base + o_res + sz_res]
    tex_hdr = res_raw[8:]  # 160 bytes sin compresión
    width, height = struct.unpack_from("<HH", tex_hdr, 0x16)
    mip_count = tex_hdr[0x1E]
    expected_chunk_sz = struct.unpack_from("<I", tex_hdr, 0x74)[0]
    guid_raw = tex_hdr[0x28:0x38]
    # Formato .NET Guid string: u32 LE, u16 LE, u16 LE, 8 bytes BE
    g1, g2, g3 = struct.unpack_from("<IHH", guid_raw, 0)
    g4 = guid_raw[8:10].hex()
    g5 = guid_raw[10:16].hex()
    guid_str = f"{g1:08x}-{g2:04x}-{g3:04x}-{g4}-{g5}"
    print(f"[INFO] Textura objetivo: idx={res_idx} {width}x{height} mips={mip_count} logicalSize={expected_chunk_sz:,} GUID={guid_str}")

    # 2. Localizar el ChunkResource en el manifiesto por su GUID
    chunk_str_pos = orig_bytes.find(guid_str.encode("ascii"), man_off, tbl_off)
    if chunk_str_pos == -1:
        raise ValueError(f"No se encontró el Chunk GUID {guid_str} en el manifiesto.")
    chunk_idx = struct.unpack_from("<I", orig_bytes, chunk_str_pos - 5)[0]
    sha_off = chunk_str_pos + len(guid_str)
    # Verificar que el SHA-1 actual coincide con el payload actual del chunk
    o_ch, sz_ch = entries[chunk_idx]
    old_chunk_raw = orig_bytes[payload_base + o_ch : payload_base + o_ch + sz_ch]
    if orig_bytes[sha_off : sha_off + 20] != hashlib.sha1(old_chunk_raw).digest():
        raise ValueError("El SHA-1 del chunk en el manifiesto no coincide con su payload; abortando por seguridad.")
    # Buscar rangeEnd (u32 == sz_ch) justo después del SHA-1 del chunk (dentro de los siguientes 96 bytes)
    range_end_off = -1
    for probe in range(sha_off + 20, sha_off + 96):
        if struct.unpack_from("<I", orig_bytes, probe)[0] == sz_ch:
            range_end_off = probe
            break
    if range_end_off == -1:
        raise ValueError("No se localizó el campo rangeEnd del chunk en el manifiesto.")
    print(f"[INFO] Chunk localizado: idx={chunk_idx} old_cas_size={sz_ch:,} sha_off=0x{sha_off:x} range_end_off=0x{range_end_off:x}")

    # 3. Preparar la imagen y codificar 12 mipmaps BC1
    if png_path is not None:
        img = Image.open(png_path).convert("RGB")
        print(f"[INFO] Cargado PNG externo: {png_path} ({img.size[0]}x{img.size[1]})")
    else:
        img = generate_test_jersey_png(preview_png)
        print(f"[INFO] Generado PNG de prueba: {preview_png}")

    bc1_bytes = build_bc1_mipchain(img, mip_count=mip_count)
    if len(bc1_bytes) != expected_chunk_sz:
        raise ValueError(f"Tamaño BC1 ({len(bc1_bytes)}) != logicalSize esperado ({expected_chunk_sz}).")
    new_cas_payload = wrap_frostbite_cas_uncompressed(bc1_bytes)
    new_sha1 = hashlib.sha1(new_cas_payload).digest()
    print(f"[INFO] Nuevo chunk CAS listo: {len(new_cas_payload):,} bytes (SHA-1={new_sha1.hex()[:16]}...)")

    # 4. Construir cabecera + manifiesto parcheados (sin cambiar tamaños de cabecera)
    header_and_manifest = bytearray(orig_bytes[:tbl_off])
    # Cambiar título "ATM" -> "TFC" (misma longitud 3 bytes) para distinguirlo en Mod Manager
    atm_pos = header_and_manifest.find(b"\x03ATM", 40, 80)
    if atm_pos != -1:
        header_and_manifest[atm_pos + 1 : atm_pos + 4] = b"TFC"
    # Actualizar SHA-1 y rangeEnd del chunk modificado
    header_and_manifest[sha_off : sha_off + 20] = new_sha1
    struct.pack_into("<I", header_and_manifest, range_end_off, len(new_cas_payload))

    # 5. Reconstruir tabla (offset, size) y payloads contiguos
    new_table = bytearray()
    new_payloads = bytearray()
    cur_off = 0
    for i in range(cnt):
        if i == chunk_idx:
            blob = new_cas_payload
        else:
            o_i, sz_i = entries[i]
            blob = orig_bytes[payload_base + o_i : payload_base + o_i + sz_i]
        new_table += struct.pack("<QQ", cur_off, len(blob))
        new_payloads += blob
        cur_off += len(blob)

    out_mod.parent.mkdir(parents=True, exist_ok=True)
    out_bytes = bytes(header_and_manifest) + bytes(new_table) + bytes(new_payloads)
    out_mod.write_bytes(out_bytes)

    # Verificar que el mod original sigue intacto byte a byte
    after_sha256 = hashlib.sha256(base_mod.read_bytes()).hexdigest()
    assert after_sha256 == orig_sha256, "¡El mod original cambió!"
    print(f"[OK] Mod nuevo escrito: {out_mod} ({len(out_bytes):,} bytes)")
    print(f"[OK] Mod original verificado intacto (SHA-256={after_sha256[:16]}...)")


def main() -> int:
    parser = argparse.ArgumentParser(description="PoC generador .fifamod para Touchline FC")
    parser.add_argument(
        "--base",
        type=Path,
        default=Path(r"F:\Programas\FIFA Mod Manager v1.2.1\FIFA Mod Manager v1.2.1\Mods\FC25\atm_mod.fifamod"),
    )
    parser.add_argument(
        "--out",
        type=Path,
        default=Path(r"F:\Programas\FIFA Mod Manager v1.2.1\FIFA Mod Manager v1.2.1\Mods\FC25\touchline_kit_test.fifamod"),
    )
    parser.add_argument("--png", type=Path, default=None, help="PNG opcional 2048x2048 a inyectar")
    parser.add_argument(
        "--preview-png",
        type=Path,
        default=Path(r"C:\Users\adria\.gemini\antigravity\brain\f06fd7c6-c678-45ef-86a3-9b2e66fc605a\scratch\touchline_test_jersey.png"),
    )
    args = parser.parse_args()
    repack_fifamod(args.base, args.out, args.png, args.preview_png)
    return 0


if __name__ == "__main__":
    sys.exit(main())

"""
Lector y escáner externo seguro de memoria RAM de FC25.exe mediante
VirtualQueryEx + ReadProcessMemory (0 % riesgo de crash en el juego).
"""
import ctypes
from ctypes import wintypes
import struct
import sys

PROCESS_VM_READ = 0x0010
PROCESS_QUERY_INFORMATION = 0x0400
MEM_COMMIT = 0x1000
PAGE_READWRITE = 0x04
PAGE_READONLY = 0x02
PAGE_EXECUTE_READ = 0x20
PAGE_EXECUTE_READWRITE = 0x40
PAGE_GUARD = 0x100

READABLE_PROTECT = {PAGE_READWRITE, PAGE_READONLY, PAGE_EXECUTE_READ, PAGE_EXECUTE_READWRITE}


class MEMORY_BASIC_INFORMATION(ctypes.Structure):
    _fields_ = [
        ("BaseAddress", ctypes.c_void_p),
        ("AllocationBase", ctypes.c_void_p),
        ("AllocationProtect", wintypes.DWORD),
        ("PartitionId", wintypes.WORD),
        ("RegionSize", ctypes.c_size_t),
        ("State", wintypes.DWORD),
        ("Protect", wintypes.DWORD),
        ("Type", wintypes.DWORD),
    ]


kernel32 = ctypes.WinDLL("kernel32", use_last_error=True)
kernel32.OpenProcess.restype = wintypes.HANDLE
kernel32.OpenProcess.argtypes = [wintypes.DWORD, wintypes.BOOL, wintypes.DWORD]
kernel32.ReadProcessMemory.restype = wintypes.BOOL
kernel32.ReadProcessMemory.argtypes = [
    wintypes.HANDLE,
    ctypes.c_void_p,
    ctypes.c_void_p,
    ctypes.c_size_t,
    ctypes.POINTER(ctypes.c_size_t),
]
kernel32.VirtualQueryEx.restype = ctypes.c_size_t
kernel32.VirtualQueryEx.argtypes = [
    wintypes.HANDLE,
    ctypes.c_void_p,
    ctypes.POINTER(MEMORY_BASIC_INFORMATION),
    ctypes.c_size_t,
]
kernel32.CloseHandle.argtypes = [wintypes.HANDLE]


def get_fc25_pid() -> int:
    import subprocess
    out = subprocess.check_output(
        ["powershell", "-NoProfile", "-Command", "(Get-Process -Name FC25 -ErrorAction Stop).Id"],
        text=True,
    ).strip()
    return int(out)


def open_fc25(pid: int):
    h = kernel32.OpenProcess(PROCESS_VM_READ | PROCESS_QUERY_INFORMATION, False, pid)
    if not h:
        raise RuntimeError(f"OpenProcess falló para PID {pid}: {ctypes.get_last_error()}")
    return h


def iter_regions(h, min_addr=0x10000000, max_addr=0x7FFFFFFFFFFF):
    addr = min_addr
    mbi = MEMORY_BASIC_INFORMATION()
    mbi_size = ctypes.sizeof(mbi)
    while addr < max_addr:
        res = kernel32.VirtualQueryEx(h, ctypes.c_void_p(addr), ctypes.byref(mbi), mbi_size)
        if res == 0:
            break
        base = mbi.BaseAddress or 0
        size = mbi.RegionSize or 0
        if (
            mbi.State == MEM_COMMIT
            and (mbi.Protect & PAGE_GUARD) == 0
            and (mbi.Protect & 0xFF) in READABLE_PROTECT
            and 0 < size <= 64 * 1024 * 1024
        ):
            yield base, size
        next_addr = base + size
        if next_addr <= addr:
            break
        addr = next_addr


def read_mem(h, addr: int, size: int) -> bytes | None:
    buf = (ctypes.c_char * size)()
    n_read = ctypes.c_size_t(0)
    ok = kernel32.ReadProcessMemory(h, ctypes.c_void_p(addr), buf, size, ctypes.byref(n_read))
    if not ok or n_read.value == 0:
        return None
    return bytes(buf[: n_read.value])


def scan_fixture_arrays(h):
    """Busca arrays de partidos (stride 0x140) en memoria de heap legible."""
    target_lids = {13: "Premier League", 16: "Ligue 1", 19: "Bundesliga", 31: "Serie A", 53: "LaLiga", 223: "UCL"}
    found_by_lid = {}
    for base, size in iter_regions(h, 0x20000000, 0x200000000):
        data = read_mem(h, base, size)
        if not data or len(data) < 0x280:
            continue
        # Buscar date_int típico (2041xxxx / 2042xxxx) alineado a 4 bytes en +0x38
        limit = len(data) - 0x280
        pos = 0
        while pos < limit:
            # Buscar rápido el byte alto de 2041xxxx/2042xxxx (0x0137.. en little-endian -> 0x37 0x01)
            idx = data.find(b"\x37\x01", pos)
            if idx == -1:
                break
            off = idx - 2
            if off >= 0x38 and (off % 4) == 0 and (off - 0x38 + 0x280) <= len(data):
                rec0 = off - 0x38
                d0, t0 = struct.unpack_from("<Ii", data, rec0 + 0x38)
                c0 = struct.unpack_from("<I", data, rec0 + 0x2C)[0]
                lid0 = struct.unpack_from("<I", data, rec0 + 0xE0)[0]
                hid0, aid0 = struct.unpack_from("<II", data, rec0 + 0x138)
                if (
                    20410701 <= d0 <= 20420701
                    and 0 <= t0 <= 2400
                    and 0 < c0 < 100000
                    and lid0 in target_lids
                    and 0 < hid0 < 500000
                    and 0 < aid0 < 500000
                ):
                    # Comprobar siguiente registro en +0x140
                    rec1 = rec0 + 0x140
                    d1 = struct.unpack_from("<I", data, rec1 + 0x38)[0]
                    lid1 = struct.unpack_from("<I", data, rec1 + 0xE0)[0]
                    if 20410701 <= d1 <= 20420701 and lid1 == lid0:
                        key = (lid0, base + rec0)
                        if lid0 not in found_by_lid:
                            found_by_lid[lid0] = []
                        if len(found_by_lid[lid0]) < 5:
                            found_by_lid[lid0].append((hex(base + rec0), d0, hid0, aid0))
                        pos = rec0 + 0x140 * 10
                        continue
            pos = idx + 2
    return found_by_lid


def scan_standings_tables(h):
    """Busca en toda la RAM tablas de clasificación de Premier League (IDs 1, 5, 9, 10, 11, 18)."""
    pl_ids = {1, 2, 3, 5, 7, 9, 10, 11, 13, 14, 15, 17, 18, 19, 88, 95, 106, 109, 110, 144, 1799, 1943}
    hits = []
    # Buscar pares cercanos de IDs conocidos de Premier League (por ejemplo, 10=Man City, 9=Liverpool, 1=Arsenal)
    needle_10 = struct.pack("<I", 10)
    for base, size in iter_regions(h, 0x10000000, 0x7FFFFFFFFFFF):
        data = read_mem(h, base, size)
        if not data or len(data) < 0x400:
            continue
        # Buscar bloques donde aparezcan al menos 6 IDs distintos de Premier League en un rango de 1024 bytes
        pos = 0
        while True:
            idx = data.find(needle_10, pos)
            if idx == -1:
                break
            if (idx % 4) == 0 and idx + 0x400 <= len(data):
                window = data[max(0, idx - 0x200) : idx + 0x400]
                ints = struct.unpack_from(f"<{len(window)//4}I", window, 0)
                matched = {x for x in ints if x in pl_ids}
                if len(matched) >= 8:
                    # Comprobar si parece una tabla (hay varios enteros pequeños 0..38 cerca)
                    small = sum(1 for x in ints if 1 <= x <= 38)
                    if small >= 20:
                        hits.append((hex(base + idx), len(matched), sorted(matched)[:8]))
                        if len(hits) >= 15:
                            return hits
                        pos = idx + 0x400
                        continue
            pos = idx + 4
    return hits


def dump_standings_candidates(h, addrs):
    import struct
    for addr in addrs:
        print(f"\n=== Dump around {hex(addr)} ===")
        data = read_mem(h, addr - 0x100, 0x700)
        if not data:
            print("  <unreadable>")
            continue
        ints = struct.unpack(f"<{len(data)//4}I", data)
        for row in range(0, len(ints), 8):
            off = (row * 4) - 0x100
            chunk = ints[row:row+8]
            if any(x != 0 for x in chunk):
                fmt = " ".join(f"{x:8d}" if x < 100000 else f"{x:#010x}" for x in chunk)
                print(f"  {off:+05x} ({hex(addr + off)}): {fmt}")


def scan_nonzero_standings(h):
    """Scan all RAM for distinctive PL (>=88) or LaLiga (>=240) team IDs with valid (played, w, d, l, pts)."""
    import struct
    distinctive_ids = {
        # PL distinctive
        88, 94, 95, 109, 110, 144, 1796, 1799, 1808, 1925, 1943,
        # LaLiga distinctive
        240, 241, 243, 448, 449, 452, 457, 461, 481, 483,
    }
    hits = []
    for base, size in iter_regions(h):
        if base < 0x10000000 or base > 0x400000000:
            continue
        data = read_mem(h, base, size)
        if not data or len(data) < 0x400:
            continue
        n = len(data) // 4
        ints = struct.unpack(f"<{n}I", data[:n*4])
        i = 0
        while i < n - 16:
            tid = ints[i]
            if tid in distinctive_ids:
                win = ints[i+1:i+16]
                found_row = False
                for j in range(len(win) - 3):
                    p, w, d, l = win[j], win[j+1], win[j+2], win[j+3]
                    if 5 <= p <= 25 and w <= p and d <= p and l <= p and (w + d + l) == p:
                        pts = w * 3 + d
                        if pts >= 3 and pts in win[j+3:]:
                            found_row = True
                            break
                if found_row:
                    lo = max(0, i - 256)
                    hi = min(n, i + 256)
                    nearby = set(ints[lo:hi]) & distinctive_ids
                    if len(nearby) >= 3:
                        hits.append((hex(base + i*4), tid, sorted(nearby), ints[i:i+14]))
                        if len(hits) >= 40:
                            return hits
                        i += 128
                        continue
            i += 1
    return hits


def scan_pl_fast(h):
    """Ultra-fast C-speed search for Brighton (1808) + other PL IDs across all RAM."""
    import struct
    needle = struct.pack("<I", 1808)  # Brighton
    pl_distinctive = {88, 94, 95, 109, 110, 144, 1796, 1799, 1808, 1925, 1943}
    hits = []
    for base, size in iter_regions(h):
        if base < 0x10000000 or base >= 0x700000000000:
            continue
        data = read_mem(h, base, size)
        if not data:
            continue
        pos = 0
        while True:
            idx = data.find(needle, pos)
            if idx == -1:
                break
            if idx % 4 == 0:
                lo = max(0, idx - 0x1000)
                hi = min(len(data), idx + 0x1000)
                chunk = data[lo:hi]
                n = len(chunk) // 4
                ints = struct.unpack(f"<{n}I", chunk[:n*4])
                found = sorted(set(ints) & pl_distinctive)
                if len(found) >= 5:
                    # Sample 16 ints around 1808
                    rel = (idx - lo) // 4
                    sample = ints[max(0, rel-4):min(n, rel+20)]
                    hits.append((hex(base + idx), len(found), found, sample))
            pos = idx + 4
    return hits


if __name__ == "__main__":
    pid = get_fc25_pid()
    print(f"FC25.exe PID: {pid}")
    h = open_fc25(pid)
    try:
        mode = sys.argv[1] if len(sys.argv) > 1 else "scan_fixtures"
        if mode == "scan_fixtures":
            res = scan_fixture_arrays(h)
            for lid, items in sorted(res.items()):
                print(f"lid={lid}: {items}")
        elif mode == "scan_standings":
            res = scan_standings_tables(h)
            print(f"Hits ({len(res)}):")
            for r in res:
                print(" ", r)
        elif mode == "dump_candidates":
            dump_standings_candidates(h, [0x34efdd54, 0x34eb18a4, 0x34fd28d4])
        elif mode == "scan_nonzero":
            res = scan_nonzero_standings(h)
            print(f"Non-zero hits ({len(res)}):")
            for r in res:
                print(" ", r)
        elif mode == "scan_pl_fast":
            res = scan_pl_fast(h)
            print(f"PL fast hits ({len(res)}):")
            for r in res[:40]:
                print(" ", r)
    finally:
        kernel32.CloseHandle(h)

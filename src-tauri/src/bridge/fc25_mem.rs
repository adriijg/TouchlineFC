//! Lector externo de solo lectura para `FC25.exe` en Windows (`VirtualQueryEx` + `ReadProcessMemory`).
//!
//! Diseño 100 % no bloqueante:
//! - `read_live_tournament_stages()` jamás hace un escaneo completo en el hilo llamador:
//!   solo lee las direcciones `TournamentStage` ya cacheadas (< 0.5 ms).
//! - Si el proceso `FC25.exe` aún no ha sido indexado (o toca refrescar tras cooldown),
//!   lanza un único hilo de fondo (`std::thread::spawn`) que escanea únicamente páginas
//!   de heap `MEM_PRIVATE + PAGE_READWRITE` por bloques reutilizados de 8 MB (sin `memset`)
//!   y actualiza la caché atómica al terminar.

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

#[derive(Debug, Clone)]
pub struct BgStageTeamRow {
    pub team_id: i64,
    pub played: i64,
    pub won: i64,
    pub drawn: i64,
    pub lost: i64,
    pub gf: i64,
    pub ga: i64,
    pub gd: i64,
    pub pts: i64,
}

#[derive(Debug, Clone)]
pub struct BgTournamentStage {
    #[allow(dead_code)]
    pub stage_obj_id: i64,
    pub league_id_hint: Option<i64>,
    #[allow(dead_code)]
    pub comp_obj_id_hint: Option<i64>,
    pub teams: Vec<BgStageTeamRow>,
}

/// Entrada del array interno de lesiones de Modo Carrera en FC25.exe (256 slots, stride 20 bytes).
#[derive(Debug, Clone)]
pub struct BgPlayerInjury {
    pub player_id: i64,
    pub return_date_int: i64,
    #[allow(dead_code)]
    pub training_date_int: i64,
    pub severity_raw: u8,
    pub injury_type: u8,
    #[allow(dead_code)]
    pub active_flag: u8,
}

#[cfg(target_os = "windows")]
mod win {
    use super::*;
    use std::ffi::c_void;
    use std::mem::{size_of, zeroed};

    type Handle = *mut c_void;
    type Dword = u32;
    type Bool = i32;

    const TH32CS_SNAPPROCESS: Dword = 0x0000_0002;
    const INVALID_HANDLE_VALUE: Handle = (-1isize) as Handle;
    const PROCESS_QUERY_INFORMATION: Dword = 0x0400;
    const PROCESS_VM_READ: Dword = 0x0010;

    const MEM_COMMIT: Dword = 0x1000;
    const MEM_PRIVATE: Dword = 0x20000;
    const PAGE_GUARD: Dword = 0x100;
    const PAGE_READWRITE: Dword = 0x04;

    // RVAs verificadas sobre FC25.exe (LE v25.4.1)
    const RVA_TOURNAMENT_VTABLE: u64 = 0x0B55_79B0;
    const RVA_STAGE_VTABLE: u64 = 0x0B55_79C0;
    // Vtable de fila de clasificación (VT_B): aparece también en bloques en caché sin TournamentStage
    // cuando EA carga bajo demanda otras ligas en «Otras ligas».
    const RVA_ROW_VTABLE_B: u64 = 0x0A11_F630;
    const STAGE_TEAM_STRIDE: usize = 0xA0;
    const INJURY_SLOT_STRIDE: usize = 20;
    const INJURY_ARRAY_SLOTS: usize = 256;
    // Array permanente de estado de jugadores (fitness/lesión) en FC25.exe: stride 24 bytes
    const STATUS_SLOT_STRIDE: usize = 24;
    const STATUS_ARRAY_SCAN_SLOTS: usize = 64;
    const SCAN_COOLDOWN: Duration = Duration::from_secs(10);
    const CHUNK_BYTES: usize = 8 * 1024 * 1024;

    // Centinela de slot vacío de lesión en FC25.exe: (-1, -1, 20080101, 20080101, 0)
    // 20080101 = 0x013265E5 en little-endian -> [0xE5, 0x65, 0x32, 0x01]
    const EMPTY_INJURY_SLOT: [u8; 20] = [
        0xFF, 0xFF, 0xFF, 0xFF, // pid = -1
        0xFF, 0xFF, 0xFF, 0xFF, // unk = -1
        0xE5, 0x65, 0x32, 0x01, // return_date = 20080101
        0xE5, 0x65, 0x32, 0x01, // fit_date = 20080101
        0x00, 0x00, 0x00, 0x00, // flags = 0
    ];

    #[repr(C)]
    struct ProcessEntry32W {
        dw_size: Dword,
        cnt_usage: Dword,
        th32_process_id: Dword,
        th32_default_heap_id: usize,
        th32_module_id: Dword,
        cnt_threads: Dword,
        th32_parent_process_id: Dword,
        pc_pri_class_base: i32,
        dw_flags: Dword,
        sz_exe_file: [u16; 260],
    }

    #[repr(C)]
    struct MemoryBasicInformation {
        base_address: usize,
        allocation_base: usize,
        allocation_protect: Dword,
        partition_id: u16,
        region_size: usize,
        state: Dword,
        protect: Dword,
        type_: Dword,
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn CreateToolhelp32Snapshot(dw_flags: Dword, th32_process_id: Dword) -> Handle;
        fn Process32FirstW(h_snapshot: Handle, lppe: *mut ProcessEntry32W) -> Bool;
        fn Process32NextW(h_snapshot: Handle, lppe: *mut ProcessEntry32W) -> Bool;
        fn OpenProcess(dw_desired_access: Dword, b_inherit_handle: Bool, dw_process_id: Dword) -> Handle;
        fn CloseHandle(h_object: Handle) -> Bool;
        fn VirtualQueryEx(
            h_process: Handle,
            lp_address: *const c_void,
            lp_buffer: *mut MemoryBasicInformation,
            dw_length: usize,
        ) -> usize;
        fn ReadProcessMemory(
            h_process: Handle,
            lp_base_address: *const c_void,
            lp_buffer: *mut c_void,
            n_size: usize,
            lp_number_of_bytes_read: *mut usize,
        ) -> Bool;
        fn K32EnumProcessModules(
            h_process: Handle,
            lph_module: *mut Handle,
            cb: Dword,
            lpcb_needed: *mut Dword,
        ) -> Bool;
    }

    struct HandleGuard(Handle);
    impl Drop for HandleGuard {
        fn drop(&mut self) {
            if !self.0.is_null() && self.0 != INVALID_HANDLE_VALUE {
                unsafe {
                    CloseHandle(self.0);
                }
            }
        }
    }

    #[derive(Clone, Copy)]
    struct VtBBlockAddr {
        start_addr: u64,
        slot_count: usize,
    }

    #[derive(Default)]
    struct StageAddrCache {
        pid: u32,
        game_base: u64,
        stage_addrs: Vec<u64>,
        vt_b_blocks: Vec<VtBBlockAddr>,
        injury_arr_addr: Option<u64>,
        status_arr_addr: Option<u64>,
        last_scan_finished: Option<Instant>,
    }

    static SCAN_RUNNING: AtomicBool = AtomicBool::new(false);

    fn cache() -> &'static Mutex<StageAddrCache> {
        static CACHE: OnceLock<Mutex<StageAddrCache>> = OnceLock::new();
        CACHE.get_or_init(|| Mutex::new(StageAddrCache::default()))
    }

    fn find_fc25_pid() -> Option<u32> {
        unsafe {
            let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
            if snap.is_null() || snap == INVALID_HANDLE_VALUE {
                return None;
            }
            let _guard = HandleGuard(snap);
            let mut entry: ProcessEntry32W = zeroed();
            entry.dw_size = size_of::<ProcessEntry32W>() as Dword;
            if Process32FirstW(snap, &mut entry) == 0 {
                return None;
            }
            loop {
                let len = entry
                    .sz_exe_file
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(entry.sz_exe_file.len());
                let name = String::from_utf16_lossy(&entry.sz_exe_file[..len]);
                if name.eq_ignore_ascii_case("FC25.exe") {
                    return Some(entry.th32_process_id);
                }
                if Process32NextW(snap, &mut entry) == 0 {
                    break;
                }
            }
        }
        None
    }

    fn get_main_module_base(h: Handle) -> Option<u64> {
        unsafe {
            let mut mods: [Handle; 16] = [std::ptr::null_mut(); 16];
            let mut needed: Dword = 0;
            let ok = K32EnumProcessModules(
                h,
                mods.as_mut_ptr(),
                size_of::<[Handle; 16]>() as Dword,
                &mut needed,
            );
            if ok == 0 || mods[0].is_null() {
                return None;
            }
            Some(mods[0] as usize as u64)
        }
    }

    fn read_bytes(h: Handle, addr: u64, buf: &mut [u8]) -> bool {
        if addr < 0x10000 || addr > 0x7FFF_FFFF_FFFF {
            return false;
        }
        let mut read = 0usize;
        let ok = unsafe {
            ReadProcessMemory(
                h,
                addr as usize as *const c_void,
                buf.as_mut_ptr() as *mut c_void,
                buf.len(),
                &mut read,
            )
        };
        ok != 0 && read == buf.len()
    }

    fn read_u64(h: Handle, addr: u64) -> Option<u64> {
        let mut b = [0u8; 8];
        read_bytes(h, addr, &mut b).then(|| u64::from_le_bytes(b))
    }

    fn read_i32_at(buf: &[u8], off: usize) -> i32 {
        i32::from_le_bytes(buf[off..off + 4].try_into().unwrap_or([0; 4]))
    }

    fn read_u64_at(buf: &[u8], off: usize) -> u64 {
        u64::from_le_bytes(buf[off..off + 8].try_into().unwrap_or([0; 8]))
    }

    /// Parsea una fila de clasificación de 0xA0 bytes si su vtable y estadísticas son coherentes.
    fn parse_team_row(raw_rows: &[u8], base: usize, expected_row_vt: Option<u64>, game_base: u64) -> Option<BgStageTeamRow> {
        if base + STAGE_TEAM_STRIDE > raw_rows.len() {
            return None;
        }
        let tid = read_i32_at(raw_rows, base + 0x04) as i64;
        if tid <= 0 || tid >= 500_000 {
            return None;
        }
        let pts = read_i32_at(raw_rows, base + 0x68) as i64;
        let row_vt = read_u64_at(raw_rows, base + 0x70);
        if let Some(exp) = expected_row_vt {
            if row_vt != exp {
                return None;
            }
        } else if row_vt < game_base || row_vt > game_base + 0x1800_0000 {
            return None;
        }
        let hw = read_i32_at(raw_rows, base + 0x78) as i64;
        let hd = read_i32_at(raw_rows, base + 0x7C) as i64;
        let hl = read_i32_at(raw_rows, base + 0x80) as i64;
        let hgf = read_i32_at(raw_rows, base + 0x84) as i64;
        let hga = read_i32_at(raw_rows, base + 0x88) as i64;
        let aw = read_i32_at(raw_rows, base + 0x8C) as i64;
        let ad = read_i32_at(raw_rows, base + 0x90) as i64;
        let al = read_i32_at(raw_rows, base + 0x94) as i64;
        let agf = read_i32_at(raw_rows, base + 0x98) as i64;
        let aga = read_i32_at(raw_rows, base + 0x9C) as i64;

        if [hw, hd, hl, hgf, hga, aw, ad, al, agf, aga]
            .iter()
            .any(|&v| !(0..=250).contains(&v))
        {
            return None;
        }
        let won = hw + aw;
        let drawn = hd + ad;
        let lost = hl + al;
        let played = won + drawn + lost;
        if played > 60 {
            return None;
        }
        let expected_pts = won * 3 + drawn;
        if pts < -15 || pts > expected_pts {
            return None;
        }
        let gf = hgf + agf;
        let ga = hga + aga;
        Some(BgStageTeamRow {
            team_id: tid,
            played,
            won,
            drawn,
            lost,
            gf,
            ga,
            gd: gf - ga,
            pts,
        })
    }

    /// Lee un bloque contiguo de filas VT_B ya localizado en heap (sin depender de TournamentStage).
    fn parse_vt_b_block_at(h: Handle, game_base: u64, block: VtBBlockAddr) -> Option<BgTournamentStage> {
        if !(8..=64).contains(&block.slot_count) {
            return None;
        }
        let expected_vt_b = game_base.wrapping_add(RVA_ROW_VTABLE_B);
        let mut raw_rows = vec![0u8; block.slot_count * STAGE_TEAM_STRIDE];
        if !read_bytes(h, block.start_addr, &mut raw_rows) {
            return None;
        }
        let mut teams = Vec::with_capacity(block.slot_count);
        let mut seen_tids = HashSet::with_capacity(block.slot_count);
        let mut any_played = false;
        for idx in 0..block.slot_count {
            if let Some(row) = parse_team_row(&raw_rows, idx * STAGE_TEAM_STRIDE, Some(expected_vt_b), game_base) {
                if seen_tids.insert(row.team_id) {
                    if row.played > 0 {
                        any_played = true;
                    }
                    teams.push(row);
                }
            }
        }
        if teams.len() < 8 || !any_played {
            return None;
        }
        teams.sort_by(|a, b| {
            b.pts
                .cmp(&a.pts)
                .then_with(|| b.gd.cmp(&a.gd))
                .then_with(|| b.gf.cmp(&a.gf))
                .then_with(|| a.team_id.cmp(&b.team_id))
        });
        Some(BgTournamentStage {
            stage_obj_id: -1,
            league_id_hint: None,
            comp_obj_id_hint: None,
            teams,
        })
    }

    fn parse_stage_at(h: Handle, game_base: u64, stage_addr: u64) -> Option<BgTournamentStage> {
        let expected_stage_vt = game_base.wrapping_add(RVA_STAGE_VTABLE);
        let expected_tourn_vt = game_base.wrapping_add(RVA_TOURNAMENT_VTABLE);

        let mut hdr = [0u8; 0x40];
        if !read_bytes(h, stage_addr, &mut hdr) {
            return None;
        }
        if read_u64_at(&hdr, 0x00) != expected_stage_vt {
            return None;
        }
        let parent_ptr = read_u64_at(&hdr, 0x08);
        let nteams = read_i32_at(&hdr, 0x20);
        let arr_ptr = read_u64_at(&hdr, 0x28);
        let stage_obj_id = read_i32_at(&hdr, 0x30) as i64;

        if !(8..=64).contains(&nteams) || arr_ptr < 0x10000 || arr_ptr > 0x7FFF_FFFF_FFFF {
            return None;
        }

        let mut raw_rows = vec![0u8; (nteams as usize) * STAGE_TEAM_STRIDE];
        if !read_bytes(h, arr_ptr, &mut raw_rows) {
            return None;
        }

        let mut teams = Vec::with_capacity(nteams as usize);
        let mut seen_tids = HashSet::with_capacity(nteams as usize);
        let mut any_played = false;

        for idx in 0..(nteams as usize) {
            let base = idx * STAGE_TEAM_STRIDE;
            let tid = read_i32_at(&raw_rows, base + 0x04) as i64;
            if tid <= 0 || tid >= 500_000 || !seen_tids.insert(tid) {
                return None;
            }
            let pts = read_i32_at(&raw_rows, base + 0x68) as i64;
            let row_vt = read_u64_at(&raw_rows, base + 0x70);
            if row_vt < game_base || row_vt > game_base + 0x1800_0000 {
                return None;
            }
            let hw = read_i32_at(&raw_rows, base + 0x78) as i64;
            let hd = read_i32_at(&raw_rows, base + 0x7C) as i64;
            let hl = read_i32_at(&raw_rows, base + 0x80) as i64;
            let hgf = read_i32_at(&raw_rows, base + 0x84) as i64;
            let hga = read_i32_at(&raw_rows, base + 0x88) as i64;
            let aw = read_i32_at(&raw_rows, base + 0x8C) as i64;
            let ad = read_i32_at(&raw_rows, base + 0x90) as i64;
            let al = read_i32_at(&raw_rows, base + 0x94) as i64;
            let agf = read_i32_at(&raw_rows, base + 0x98) as i64;
            let aga = read_i32_at(&raw_rows, base + 0x9C) as i64;

            if [hw, hd, hl, hgf, hga, aw, ad, al, agf, aga]
                .iter()
                .any(|&v| !(0..=250).contains(&v))
            {
                return None;
            }
            let won = hw + aw;
            let drawn = hd + ad;
            let lost = hl + al;
            let played = won + drawn + lost;
            if played > 60 {
                return None;
            }
            let expected_pts = won * 3 + drawn;
            if pts < -15 || pts > expected_pts {
                return None;
            }
            if played > 0 {
                any_played = true;
            }
            let gf = hgf + agf;
            let ga = hga + aga;
            teams.push(BgStageTeamRow {
                team_id: tid,
                played,
                won,
                drawn,
                lost,
                gf,
                ga,
                gd: gf - ga,
                pts,
            });
        }

        if !any_played {
            return None;
        }

        let mut league_id_hint = None;
        let mut comp_obj_id_hint = None;
        if let Some(tourn_ptr) = read_u64(h, parent_ptr.wrapping_add(0x08)) {
            let mut thdr = [0u8; 0x80];
            if read_bytes(h, tourn_ptr, &mut thdr) && read_u64_at(&thdr, 0x00) == expected_tourn_vt {
                let cid = read_i32_at(&thdr, 0x20) as i64;
                let lid = read_i32_at(&thdr, 0x78) as i64;
                if cid > 0 {
                    comp_obj_id_hint = Some(cid);
                }
                if lid > 0 {
                    league_id_hint = Some(lid);
                }
            }
        }
        if league_id_hint.is_none() {
            if nteams == 36 && (stage_obj_id == 135 || comp_obj_id_hint == Some(91)) {
                league_id_hint = Some(223);
            } else if nteams == 36 && comp_obj_id_hint == Some(92) {
                league_id_hint = Some(224);
            } else if nteams == 36 && comp_obj_id_hint == Some(93) {
                league_id_hint = Some(225);
            }
        }

        teams.sort_by(|a, b| {
            b.pts
                .cmp(&a.pts)
                .then_with(|| b.gd.cmp(&a.gd))
                .then_with(|| b.gf.cmp(&a.gf))
                .then_with(|| a.team_id.cmp(&b.team_id))
        });

        Some(BgTournamentStage {
            stage_obj_id,
            league_id_hint,
            comp_obj_id_hint,
            teams,
        })
    }

    fn is_valid_injury_slot(buf: &[u8], off: usize) -> Option<Option<BgPlayerInjury>> {
        if off + INJURY_SLOT_STRIDE > buf.len() {
            return None;
        }
        let pid = read_i32_at(buf, off);
        let unk = read_i32_at(buf, off + 4);
        let d1 = read_i32_at(buf, off + 8);
        let d2 = read_i32_at(buf, off + 12);
        let packed = read_i32_at(buf, off + 16);
        if pid == -1 && unk == -1 && d1 == 20_080_101 && d2 == 20_080_101 && packed == 0 {
            return Some(None);
        }
        if pid > 0
            && pid < 1_000_000
            && unk == -1
            && (20_200_101..=20_600_101).contains(&d1)
            && (20_200_101..=20_600_101).contains(&d2)
        {
            let b = packed.to_le_bytes();
            return Some(Some(BgPlayerInjury {
                player_id: pid as i64,
                return_date_int: d1 as i64,
                training_date_int: d2 as i64,
                severity_raw: b[0],
                injury_type: b[1],
                active_flag: b[2],
            }));
        }
        None
    }

    fn verify_and_locate_injury_array(h: Handle, hit_addr: u64) -> Option<u64> {
        // Retroceder hasta el inicio del array de slots de 20 bytes
        let back_bytes = INJURY_ARRAY_SLOTS * INJURY_SLOT_STRIDE;
        let read_start = hit_addr.saturating_sub(back_bytes as u64);
        let back_len = (hit_addr - read_start) as usize;
        let mut back_buf = vec![0u8; back_len + INJURY_SLOT_STRIDE];
        if !read_bytes(h, read_start, &mut back_buf) {
            return None;
        }
        let mut arr_start = hit_addr;
        let mut off = back_len;
        while off >= INJURY_SLOT_STRIDE {
            off -= INJURY_SLOT_STRIDE;
            if is_valid_injury_slot(&back_buf, off).is_some() {
                arr_start = read_start + off as u64;
            } else {
                break;
            }
        }
        // Validar hacia delante: contar slots activos y vacíos
        let mut fwd_buf = vec![0u8; INJURY_ARRAY_SLOTS * INJURY_SLOT_STRIDE];
        if !read_bytes(h, arr_start, &mut fwd_buf) {
            return None;
        }
        let mut active = 0usize;
        let mut empty = 0usize;
        for i in 0..INJURY_ARRAY_SLOTS {
            match is_valid_injury_slot(&fwd_buf, i * INJURY_SLOT_STRIDE) {
                Some(Some(_)) => active += 1,
                Some(None) => empty += 1,
                None => break,
            }
        }
        if active >= 1 && empty >= 20 && active + empty >= 100 {
            Some(arr_start)
        } else {
            None
        }
    }

    fn is_valid_status_slot(buf: &[u8], off: usize) -> Option<Option<BgPlayerInjury>> {
        if off + STATUS_SLOT_STRIDE > buf.len() {
            return None;
        }
        let pid = read_i32_at(buf, off);
        let unk = read_i32_at(buf, off + 4);
        let d1 = read_i32_at(buf, off + 8);
        let d2 = read_i32_at(buf, off + 12);
        let f1 = read_i32_at(buf, off + 16);
        let f2 = read_i32_at(buf, off + 20);
        if unk != -1 {
            return None;
        }
        if d1 == 20_080_101 && d2 == 20_080_101 && (pid == -1 || (pid > 0 && pid < 1_000_000)) {
            return Some(None);
        }
        if pid > 0
            && pid < 1_000_000
            && (20_200_101..=20_600_101).contains(&d1)
            && (20_200_101..=20_600_101).contains(&d2)
            && (f1 != 0 || f2 != 0)
        {
            let b1 = f1.to_le_bytes();
            return Some(Some(BgPlayerInjury {
                player_id: pid as i64,
                return_date_int: d1 as i64,
                training_date_int: d2 as i64,
                severity_raw: b1[2],
                injury_type: b1[3],
                active_flag: 1,
            }));
        }
        None
    }

    fn verify_and_locate_status_array(h: Handle, hit_addr: u64) -> Option<u64> {
        // hit_addr apunta al campo `pid` de una entrada válida
        let back_bytes = 256 * STATUS_SLOT_STRIDE;
        let read_start = hit_addr.saturating_sub(back_bytes as u64);
        let back_len = (hit_addr - read_start) as usize;
        let mut back_buf = vec![0u8; back_len + STATUS_SLOT_STRIDE];
        if !read_bytes(h, read_start, &mut back_buf) {
            return None;
        }
        let mut arr_start = hit_addr;
        let mut off = back_len;
        while off >= STATUS_SLOT_STRIDE {
            off -= STATUS_SLOT_STRIDE;
            if is_valid_status_slot(&back_buf, off).is_some() {
                arr_start = read_start + off as u64;
            } else {
                break;
            }
        }
        let mut fwd_buf = vec![0u8; STATUS_ARRAY_SCAN_SLOTS * STATUS_SLOT_STRIDE];
        if !read_bytes(h, arr_start, &mut fwd_buf) {
            return None;
        }
        let mut valid = 0usize;
        for i in 0..STATUS_ARRAY_SCAN_SLOTS {
            if is_valid_status_slot(&fwd_buf, i * STATUS_SLOT_STRIDE).is_some() {
                valid += 1;
            } else {
                break;
            }
        }
        if valid >= 12 {
            Some(arr_start)
        } else {
            None
        }
    }

    fn read_status_injuries_at(h: Handle, arr_addr: u64) -> Vec<BgPlayerInjury> {
        let mut buf = vec![0u8; 1024 * STATUS_SLOT_STRIDE];
        if !read_bytes(h, arr_addr, &mut buf) {
            return Vec::new();
        }
        let mut out = Vec::new();
        for i in 0..1024 {
            match is_valid_status_slot(&buf, i * STATUS_SLOT_STRIDE) {
                Some(Some(inj)) => out.push(inj),
                Some(None) => {}
                None => break,
            }
        }
        out
    }

    fn read_injuries_at(h: Handle, arr_addr: u64) -> Vec<BgPlayerInjury> {
        let mut buf = vec![0u8; INJURY_ARRAY_SLOTS * INJURY_SLOT_STRIDE];
        if !read_bytes(h, arr_addr, &mut buf) {
            return Vec::new();
        }
        let mut out = Vec::new();
        for i in 0..INJURY_ARRAY_SLOTS {
            match is_valid_injury_slot(&buf, i * INJURY_SLOT_STRIDE) {
                Some(Some(inj)) => out.push(inj),
                Some(None) => {}
                None => break,
            }
        }
        out
    }

    fn scan_stage_addresses_fast(
        h: Handle,
        game_base: u64,
    ) -> (Vec<u64>, Vec<VtBBlockAddr>, Option<u64>, Option<u64>, usize) {
        let target_vt = game_base.wrapping_add(RVA_STAGE_VTABLE);
        let pat = target_vt.to_le_bytes();
        let target_vt_b = game_base.wrapping_add(RVA_ROW_VTABLE_B);
        let pat_b = target_vt_b.to_le_bytes();
        // Patrón de 40 bytes (2 slots vacíos consecutivos) para localizar el array de lesiones
        let mut inj_pat = [0u8; 40];
        inj_pat[..20].copy_from_slice(&EMPTY_INJURY_SLOT);
        inj_pat[20..].copy_from_slice(&EMPTY_INJURY_SLOT);
        // Centinela de 12 bytes del array permanente de 24 bytes: (-1, 20080101, 20080101)
        let status_pat: [u8; 12] = [
            0xFF, 0xFF, 0xFF, 0xFF,
            0xE5, 0x65, 0x32, 0x01,
            0xE5, 0x65, 0x32, 0x01,
        ];

        let mut addr: usize = 0x1000_0000;
        // Los heaps de objetos C++ de Frostbite viven por debajo de 0x80_0000_0000 (512 GB)
        let max_addr: usize = 0x80_0000_0000;
        let mut found = Vec::new();
        let mut vt_b_row_addrs: Vec<u64> = Vec::new();
        let mut found_inj_arr: Option<u64> = None;
        let mut found_status_arr: Option<u64> = None;
        let mut total_mb_read = 0usize;
        let mut chunk_buf: Vec<u8> = vec![0u8; CHUNK_BYTES];

        while addr < max_addr {
            let mut mbi: MemoryBasicInformation = unsafe { zeroed() };
            let res = unsafe {
                VirtualQueryEx(
                    h,
                    addr as *const c_void,
                    &mut mbi,
                    size_of::<MemoryBasicInformation>(),
                )
            };
            if res == 0 {
                break;
            }
            let next_addr = mbi.base_address.saturating_add(mbi.region_size);
            // Filtrar exclusivamente heap privado RW de Frostbite (salta DLLs, shaders, GPU mappings)
            let is_private_rw_heap = mbi.state == MEM_COMMIT
                && mbi.type_ == MEM_PRIVATE
                && (mbi.protect & PAGE_GUARD) == 0
                && mbi.protect == PAGE_READWRITE
                && mbi.region_size >= 0x10000
                && mbi.region_size <= 256 * 1024 * 1024;

            if is_private_rw_heap {
                let mut off = 0usize;
                while off < mbi.region_size {
                    let to_read = (mbi.region_size - off).min(CHUNK_BYTES);
                    let sub_base = mbi.base_address + off;
                    let mut read = 0usize;
                    let ok = unsafe {
                        ReadProcessMemory(
                            h,
                            sub_base as *const c_void,
                            chunk_buf.as_mut_ptr() as *mut c_void,
                            to_read,
                            &mut read,
                        )
                    };
                    if ok != 0 && read >= 0x40 {
                        total_mb_read += read;
                        let slice = &chunk_buf[..read];
                        // Todos los TournamentStage y las filas VT_B están alineados a 16 bytes
                        // en el allocator de Frostbite; aprovechamos la misma pasada sobre el bloque.
                        let mut pos = 0usize;
                        let end = slice.len() - 8;
                        while pos <= end {
                            if slice[pos] == pat[0]
                                && slice[pos + 1] == pat[1]
                                && slice[pos + 2] == pat[2]
                                && slice[pos..pos + 8] == pat
                            {
                                let candidate = (sub_base + pos) as u64;
                                // Guardar cualquier TournamentStage válido (incluso si aún tiene 0 PJ)
                                // verificando su cabecera ligera para que la caché persista toda la sesión
                                let mut hdr = [0u8; 0x38];
                                if read_bytes(h, candidate, &mut hdr) {
                                    let nt = read_i32_at(&hdr, 0x20);
                                    let ap = read_u64_at(&hdr, 0x28);
                                    if (8..=64).contains(&nt) && ap > 0x10000 && ap < 0x7FFF_FFFF_FFFF {
                                        found.push(candidate);
                                    }
                                }
                            } else if slice[pos] == pat_b[0]
                                && slice[pos + 1] == pat_b[1]
                                && slice[pos + 2] == pat_b[2]
                                && slice[pos..pos + 8] == pat_b
                                && pos >= 0x70
                                && pos + 0x30 <= slice.len()
                            {
                                let row_base = pos - 0x70;
                                if parse_team_row(slice, row_base, Some(target_vt_b), game_base)
                                    .is_some()
                                {
                                    vt_b_row_addrs.push((sub_base + row_base) as u64);
                                }
                            }
                            pos += 16;
                        }
                        if (found_inj_arr.is_none() || found_status_arr.is_none()) && slice.len() >= 40 {
                            let mut ipos = 0usize;
                            let iend = slice.len() - 40;
                            while ipos <= iend {
                                if let Some(rel) = slice[ipos..=iend + 3]
                                    .windows(4)
                                    .position(|w| w == [0xE5, 0x65, 0x32, 0x01])
                                {
                                    let idx = ipos + rel;
                                    if found_inj_arr.is_none() && idx >= 8 && idx + 32 <= slice.len() {
                                        let slot_start = idx - 8;
                                        if slot_start + 40 <= slice.len()
                                            && slice[slot_start..slot_start + 40] == inj_pat
                                        {
                                            if let Some(arr) = verify_and_locate_injury_array(
                                                h,
                                                (sub_base + slot_start) as u64,
                                            ) {
                                                found_inj_arr = Some(arr);
                                            }
                                        }
                                    }
                                    if found_status_arr.is_none() && idx >= 8 && idx + 8 + STATUS_SLOT_STRIDE <= slice.len() {
                                        let slot_start = idx - 8;
                                        if slice[idx - 4..idx + 8] == status_pat
                                            && slice[slot_start + STATUS_SLOT_STRIDE + 4..slot_start + STATUS_SLOT_STRIDE + 16] == status_pat
                                        {
                                            if let Some(sarr) = verify_and_locate_status_array(
                                                h,
                                                (sub_base + slot_start) as u64,
                                            ) {
                                                found_status_arr = Some(sarr);
                                            }
                                        }
                                    }
                                    if found_inj_arr.is_some() && found_status_arr.is_some() {
                                        break;
                                    }
                                    ipos = idx + 4;
                                } else {
                                    break;
                                }
                            }
                        }
                    }
                    off += to_read;
                }
            }
            if next_addr <= addr {
                break;
            }
            addr = next_addr;
        }

        // Agrupar filas VT_B en bloques contiguos (tolerando un hueco de 1 fila centinela).
        vt_b_row_addrs.sort_unstable();
        vt_b_row_addrs.dedup();
        let mut vt_b_blocks: Vec<VtBBlockAddr> = Vec::new();
        let mut cur_start = 0u64;
        let mut cur_end = 0u64;
        let mut cur_rows = 0usize;
        for row_addr in vt_b_row_addrs {
            if cur_rows == 0 {
                cur_start = row_addr;
                cur_end = row_addr;
                cur_rows = 1;
            } else if row_addr <= cur_end + (STAGE_TEAM_STRIDE as u64) * 2
                && (row_addr - cur_start) / (STAGE_TEAM_STRIDE as u64) < 64
            {
                cur_end = row_addr;
                cur_rows += 1;
            } else {
                if cur_rows >= 8 {
                    let slot_count = ((cur_end - cur_start) / (STAGE_TEAM_STRIDE as u64)) as usize + 1;
                    vt_b_blocks.push(VtBBlockAddr {
                        start_addr: cur_start,
                        slot_count: slot_count.min(64),
                    });
                }
                cur_start = row_addr;
                cur_end = row_addr;
                cur_rows = 1;
            }
        }
        if cur_rows >= 8 {
            let slot_count = ((cur_end - cur_start) / (STAGE_TEAM_STRIDE as u64)) as usize + 1;
            vt_b_blocks.push(VtBBlockAddr {
                start_addr: cur_start,
                slot_count: slot_count.min(64),
            });
        }

        (found, vt_b_blocks, found_inj_arr, found_status_arr, total_mb_read / (1024 * 1024))
    }

    fn spawn_background_scan_if_needed(pid: u32, game_base: u64) {
        if SCAN_RUNNING
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return;
        }
        std::thread::spawn(move || {
            let started = Instant::now();
            let h = unsafe { OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_VM_READ, 0, pid) };
            if !h.is_null() {
                let _guard = HandleGuard(h);
                let (addrs, vt_b_blocks, inj_arr, status_arr, mb) = scan_stage_addresses_fast(h, game_base);
                let ms = started.elapsed().as_secs_f64() * 1000.0;
                crate::logger::info(
                    "fc25_mem",
                    format!(
                        "background scan PID={pid} base=0x{game_base:x}: {} candidate stages, {} VT_B blocks, injury_arr={}, status_arr={} across {mb} MB RW heap in {ms:.1} ms",
                        addrs.len(),
                        vt_b_blocks.len(),
                        inj_arr.map(|a| format!("0x{a:x}")).unwrap_or_else(|| "none".to_string()),
                        status_arr.map(|a| format!("0x{a:x}")).unwrap_or_else(|| "none".to_string()),
                    ),
                );
                if let Ok(mut guard) = cache().lock() {
                    guard.pid = pid;
                    guard.game_base = game_base;
                    guard.stage_addrs = addrs;
                    guard.vt_b_blocks = vt_b_blocks;
                    if inj_arr.is_some() {
                        guard.injury_arr_addr = inj_arr;
                    }
                    if status_arr.is_some() {
                        guard.status_arr_addr = status_arr;
                    }
                    guard.last_scan_finished = Some(Instant::now());
                }
            }
            SCAN_RUNNING.store(false, Ordering::SeqCst);
        });
    }

    pub fn read_live_tournament_stages_impl() -> Vec<BgTournamentStage> {
        let Some(pid) = find_fc25_pid() else {
            return Vec::new();
        };
        let h = unsafe { OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_VM_READ, 0, pid) };
        if h.is_null() {
            return Vec::new();
        }
        let _guard = HandleGuard(h);
        let Some(game_base) = get_main_module_base(h) else {
            return Vec::new();
        };

        let (cached_addrs, cached_vt_b, needs_bg_scan) = {
            let guard = cache().lock().unwrap_or_else(|e| e.into_inner());
            if guard.pid != pid || guard.game_base != game_base || (guard.stage_addrs.is_empty() && guard.vt_b_blocks.is_empty()) {
                (Vec::new(), Vec::new(), true)
            } else {
                let expired = guard
                    .last_scan_finished
                    .map(|t| t.elapsed() >= SCAN_COOLDOWN)
                    .unwrap_or(true);
                (guard.stage_addrs.clone(), guard.vt_b_blocks.clone(), expired)
            }
        };

        let mut stages = Vec::new();
        for addr in &cached_addrs {
            if let Some(st) = parse_stage_at(h, game_base, *addr) {
                stages.push(st);
            }
        }
        for block in &cached_vt_b {
            if let Some(st) = parse_vt_b_block_at(h, game_base, *block) {
                stages.push(st);
            }
        }

        // Si no había caché todavía o expiró el cooldown, re-escanear en segundo plano SIN bloquear
        // para detectar cualquier nueva liga que el usuario haya abierto en «Otras ligas».
        if (cached_addrs.is_empty() && cached_vt_b.is_empty()) || needs_bg_scan {
            spawn_background_scan_if_needed(pid, game_base);
        }

        let mut unique: Vec<BgTournamentStage> = Vec::new();
        for st in stages {
            let st_tids: HashSet<i64> = st.teams.iter().map(|t| t.team_id).collect();
            let st_max_pld = st.teams.iter().map(|t| t.played).max().unwrap_or(0);
            if let Some(existing) = unique.iter_mut().find(|u| {
                u.teams.len().abs_diff(st.teams.len()) <= 2
                    && u.teams.iter().filter(|t| st_tids.contains(&t.team_id)).count() * 4
                        >= st.teams.len().min(u.teams.len()) * 3
            }) {
                let ex_max_pld = existing.teams.iter().map(|t| t.played).max().unwrap_or(0);
                let replace = st_max_pld > ex_max_pld
                    || (st_max_pld == ex_max_pld
                        && (st.teams.len() > existing.teams.len()
                            || (existing.league_id_hint.is_none() && st.league_id_hint.is_some())));
                if replace {
                    *existing = st;
                }
            } else {
                unique.push(st);
            }
        }
        unique
    }

    pub fn read_live_injuries_impl() -> Vec<BgPlayerInjury> {
        let Some(pid) = find_fc25_pid() else {
            return Vec::new();
        };
        let h = unsafe { OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_VM_READ, 0, pid) };
        if h.is_null() {
            return Vec::new();
        }
        let _guard = HandleGuard(h);
        let Some(game_base) = get_main_module_base(h) else {
            return Vec::new();
        };
        let (arr_opt, status_opt, needs_scan) = {
            let guard = cache().lock().unwrap_or_else(|e| e.into_inner());
            if guard.pid != pid || guard.game_base != game_base {
                (None, None, true)
            } else {
                let expired = guard
                    .last_scan_finished
                    .map(|t| t.elapsed() >= SCAN_COOLDOWN)
                    .unwrap_or(true);
                (
                    guard.injury_arr_addr,
                    guard.status_arr_addr,
                    (guard.injury_arr_addr.is_none() && guard.status_arr_addr.is_none()) && expired,
                )
            }
        };
        if needs_scan {
            spawn_background_scan_if_needed(pid, game_base);
        }
        let mut injuries = Vec::new();
        if let Some(arr_addr) = arr_opt {
            injuries.extend(read_injuries_at(h, arr_addr));
        }
        if let Some(s_addr) = status_opt {
            injuries.extend(read_status_injuries_at(h, s_addr));
        }
        if injuries.is_empty() && (arr_opt.is_some() || status_opt.is_some()) {
            // La dirección pudo invalidarse tras recargar partida: re-escanear en segundo plano
            if let Ok(mut guard) = cache().lock() {
                guard.injury_arr_addr = None;
                guard.status_arr_addr = None;
            }
            spawn_background_scan_if_needed(pid, game_base);
        }
        injuries
    }
}

pub fn read_live_tournament_stages() -> Vec<BgTournamentStage> {
    #[cfg(target_os = "windows")]
    {
        win::read_live_tournament_stages_impl()
    }
    #[cfg(not(target_os = "windows"))]
    {
        Vec::new()
    }
}

/// Lee de forma no bloqueante las lesiones del Modo Carrera cacheadas en RAM de `FC25.exe`.
pub fn read_live_injuries() -> Vec<BgPlayerInjury> {
    #[cfg(target_os = "windows")]
    {
        win::read_live_injuries_impl()
    }
    #[cfg(not(target_os = "windows"))]
    {
        Vec::new()
    }
}

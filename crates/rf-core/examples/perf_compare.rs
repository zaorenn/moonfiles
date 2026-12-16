//! Reproducible apples-to-apples benchmark comparing sorting & filtering on 100k and 250k realistic
//! file entries (mixed folders, numbered names, Turkish Unicode names, sizes, timestamps, extensions).
//! Run with: `cargo +stable-x86_64-pc-windows-msvc run --release -p rf-core --example perf_compare`

use rf_core::entry::{Entry, EntryKind};
use rf_core::sort::{SortDir, SortKey, SortSpec, SortThen};
use std::time::Instant;

fn make_entries(n: usize) -> Vec<Entry> {
    let prefixes = [
        "rapor", "Rapor", "bütçe", "Şubat_dosya", "IMG_", "DSC_", "project_file_",
        "invoice_", "backup_2026_", "notlar_", "video_render_", "archive_", "modül_",
    ];
    let exts = ["pdf", "docx", "png", "jpg", "mp4", "rs", "tsx", "zip", "rar", "xlsx", "txt", "lnk"];
    let mut out = Vec::with_capacity(n);
    let mut state: u64 = 0x9E37_79B9_7F4A_7C15;
    let mut next_u64 = || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state
    };
    for i in 0..n {
        let r = next_u64();
        let is_dir = (r & 15) == 0;
        let pref = prefixes[(r as usize) % prefixes.len()];
        let ext = if is_dir { "" } else { exts[((r >> 8) as usize) % exts.len()] };
        let num = ((r >> 16) % 50_000) as u32;
        let name = if is_dir {
            format!("{pref}{num}_{i}")
        } else {
            format!("{pref}{num}_{i}.{ext}")
        };
        let size = if is_dir { 0 } else { (r >> 20) & 0x3FFF_FFFF };
        let modified_ms = 1_700_000_000_000 + ((r >> 12) % 90_000_000_000) as i64;
        let created_ms = modified_ms - 86_400_000;
        let e = Entry::new(&name, if is_dir { EntryKind::Dir } else { EntryKind::File }, size, modified_ms, created_ms, 0);
        out.push(e);
    }
    out
}

fn median_ms(runs: usize, mut f: impl FnMut()) -> f64 {
    // 2 warmups
    f();
    f();
    let mut times = Vec::with_capacity(runs);
    for _ in 0..runs {
        let t0 = Instant::now();
        f();
        times.push(t0.elapsed().as_secs_f64() * 1000.0);
    }
    times.sort_by(|a, b| a.total_cmp(b));
    times[times.len() / 2]
}

fn checksum(idx: &[u32]) -> u64 {
    let mut h: u64 = 14695981039346656037;
    for &x in idx {
        h ^= x as u64;
        h = h.wrapping_mul(1099511628211);
    }
    h
}

fn main() {
    let entries_100k = make_entries(100_000);
    let entries_250k = make_entries(250_000);
    let base_100k: Vec<u32> = (0..entries_100k.len() as u32).collect();
    let base_250k: Vec<u32> = (0..entries_250k.len() as u32).collect();

    let name_spec = SortSpec::default();
    let mut hash_name = 0u64;
    let t_name_100k = median_ms(7, || {
        let mut idx = base_100k.clone();
        name_spec.sort_indices(&entries_100k, &mut idx);
        hash_name = checksum(&idx);
    });

    let mod_spec = SortSpec { key: SortKey::Modified, dir: SortDir::Desc, dirs_first: true, files_first: false };
    let mut hash_mod = 0u64;
    let t_mod_100k = median_ms(7, || {
        let mut idx = base_100k.clone();
        mod_spec.sort_indices(&entries_100k, &mut idx);
        hash_mod = checksum(&idx);
    });

    let type_spec = SortSpec { key: SortKey::Type, dir: SortDir::Asc, dirs_first: true, files_first: false };
    let then = SortThen::from_list(SortKey::Type, &[(SortKey::Size, SortDir::Desc)]);
    let mut hash_then = 0u64;
    let t_then_100k = median_ms(7, || {
        let mut idx = base_100k.clone();
        type_spec.sort_indices_then(&then, &entries_100k, &mut idx);
        hash_then = checksum(&idx);
    });

    let mut hash_250k = 0u64;
    let t_name_250k = median_ms(5, || {
        let mut idx = base_250k.clone();
        name_spec.sort_indices(&entries_250k, &mut idx);
        hash_250k = checksum(&idx);
    });

    println!("100k Name (natural sort) : {:7.2} ms  (hash={:016x})", t_name_100k, hash_name);
    println!("100k Modified + Name     : {:7.2} ms  (hash={:016x})", t_mod_100k, hash_mod);
    println!("100k Type + Size (then)  : {:7.2} ms  (hash={:016x})", t_then_100k, hash_then);
    println!("250k Name (natural sort) : {:7.2} ms  (hash={:016x})", t_name_250k, hash_250k);
}

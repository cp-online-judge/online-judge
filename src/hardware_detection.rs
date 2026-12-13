// src/main.rs
use std::collections::HashSet;
use std::fs;
use std::io::{self, IsTerminal, Write};
use std::thread;
use std::time::Duration;

#[derive(Debug, Default)]
struct CpuInfo {
    vendor: String,
    brand: String,
    physical_cores: usize,
    logical_cores: usize,

    // P/E: tách rõ physical core vs logical thread
    p_cores: usize,      // số P-core vật lý
    p_threads: usize,    // số CPU logic thuộc P-core
    e_cores: usize,      // số E-core vật lý
    e_threads: usize,    // số CPU logic thuộc E-core

    total_ram_bytes: u64,
    frequency_mhz: Option<f64>,
}

#[derive(Debug, Default)]
struct CoreFreq {
    cpu_id: usize,
    base_khz: Option<u64>,
    boost_khz: Option<u64>,
    current_khz: Option<u64>,
    core_kind: CoreKind, // P / E / Unknown
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum CoreKind {
    #[default]
    Unknown,
    Performance,
    Efficiency,
}

impl CoreKind {
    fn tag(&self) -> &'static str {
        match self {
            CoreKind::Performance => "P",
            CoreKind::Efficiency => "E",
            CoreKind::Unknown => "-",
        }
    }
}

// ============================================================
// Parse danh sách CPU từ sysfs. Hỗ trợ cả 2 format:
//   - CPU list:   "0-3,8-15"
//   - Hex bitmask:"0000000f"
// Trả về TẬP các CPU id.
// ============================================================
fn parse_cpu_ids(s: &str) -> HashSet<usize> {
    let s = s.trim();
    let mut set = HashSet::new();
    if s.is_empty() {
        return set;
    }

    // CPU list (có ',' hoặc '-')
    if s.contains(',') || s.contains('-') {
        for part in s.split(',') {
            let part = part.trim();
            if let Some((a, b)) = part.split_once('-') {
                if let (Ok(a), Ok(b)) = (a.trim().parse::<usize>(), b.trim().parse::<usize>()) {
                    for i in a..=b {
                        set.insert(i);
                    }
                }
            } else if let Ok(n) = part.parse::<usize>() {
                set.insert(n);
            }
        }
        return set;
    }

    // Hex bitmask: mỗi ký tự hex đại diện 4 CPU, ký tự phải nhất = CPU 0..3
    let chars: Vec<char> = s.chars().filter(|c| c.is_ascii_hexdigit()).collect();
    for (idx, c) in chars.iter().rev().enumerate() {
        let v = c.to_digit(16).unwrap();
        for bit in 0..4 {
            if v & (1 << bit) != 0 {
                set.insert(idx * 4 + bit);
            }
        }
    }
    set
}

// ============================================================
// Đếm số CORE VẬT LÝ từ một tập CPU logic, dựa trên topology.
// Các CPU logic có cùng thread_siblings_list => cùng 1 core vật lý.
// ============================================================
fn count_physical_cores_from_threads(threads: &HashSet<usize>) -> usize {
    let mut groups: HashSet<Vec<usize>> = HashSet::new();

    for &id in threads {
        let path = format!(
            "/sys/devices/system/cpu/cpu{}/topology/thread_siblings_list",
            id
        );
        match fs::read_to_string(&path) {
            Ok(content) => {
                // Normalize: parse thành Vec sorted để "0,1" và "1,0" được coi là 1 nhóm
                let mut siblings: Vec<usize> = parse_cpu_ids(&content).into_iter().collect();
                siblings.sort_unstable();
                if siblings.is_empty() {
                    groups.insert(vec![id]);
                } else {
                    groups.insert(siblings);
                }
            }
            Err(_) => {
                // Không có topology -> coi mỗi thread là 1 core riêng
                groups.insert(vec![id]);
            }
        }
    }

    groups.len()
}

// ============================================================
// Parse /proc/cpuinfo: (vendor, brand, physical, logical)
// ============================================================
fn parse_cpuinfo(text: &str) -> (String, String, usize, usize) {
    let mut vendor = String::new();
    let mut brand = String::new();
    let mut logical = 0usize;
    let mut cores: HashSet<(String, String)> = HashSet::new();

    let mut cur_phys: Option<String> = None;
    let mut cur_core: Option<String> = None;

    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() {
            if let (Some(p), Some(c)) = (cur_phys.take(), cur_core.take()) {
                cores.insert((p, c));
            }
            continue;
        }
        if let Some((k, v)) = line.split_once(':') {
            let (k, v) = (k.trim(), v.trim());
            match k {
                "processor" => logical += 1,
                "vendor_id" if vendor.is_empty() => vendor = v.to_string(),
                "model name" if brand.is_empty() => brand = v.to_string(),
                "physical id" => cur_phys = Some(v.to_string()),
                "core id" => cur_core = Some(v.to_string()),
                _ => {}
            }
        }
    }
    if let (Some(p), Some(c)) = (cur_phys.take(), cur_core.take()) {
        cores.insert((p, c));
    }

    let physical = if cores.is_empty() { logical } else { cores.len() };
    (vendor, brand, physical, logical)
}

// ============================================================
// Đọc xung nhịp hiện tại (MHz) của CPU 0.
// ============================================================
fn read_freq_from_sysfs() -> Option<f64> {
    let path = "/sys/devices/system/cpu/cpu0/cpufreq/scaling_cur_freq";
    fs::read_to_string(path)
        .ok()
        .and_then(|s| s.trim().parse::<u64>().ok())
        .map(|khz| khz as f64 / 1000.0)
}

fn read_freq_from_proc() -> Option<f64> {
    let cpuinfo = fs::read_to_string("/proc/cpuinfo").ok()?;
    for line in cpuinfo.lines() {
        if let Some(rest) = line.strip_prefix("cpu MHz") {
            if let Some(val) = rest.split(':').nth(1) {
                return val.trim().parse::<f64>().ok();
            }
        }
    }
    None
}

fn get_cpu_frequency() -> Option<f64> {
    read_freq_from_sysfs().or_else(read_freq_from_proc)
}

// ============================================================
// Helper đọc u64 từ sysfs.
// ============================================================
fn read_u64_file(path: &str) -> Option<u64> {
    fs::read_to_string(path)
        .ok()
        .and_then(|s| s.trim().parse::<u64>().ok())
}

// ============================================================
// Đọc xung nhịp base/boost/current cho từng core logic,
// đồng thời gán nhãn P/E dựa trên tập thread đã biết.
// ============================================================
fn read_per_core_frequencies(
    logical_cores: usize,
    p_threads: &HashSet<usize>,
    e_threads: &HashSet<usize>,
) -> Vec<CoreFreq> {
    let mut freqs = Vec::with_capacity(logical_cores);

    for cpu_id in 0..logical_cores {
        let base_path = format!(
            "/sys/devices/system/cpu/cpu{}/cpufreq/base_frequency",
            cpu_id
        );
        let boost_path = format!(
            "/sys/devices/system/cpu/cpu{}/cpufreq/cpuinfo_max_freq",
            cpu_id
        );
        let cur_path = format!(
            "/sys/devices/system/cpu/cpu{}/cpufreq/scaling_cur_freq",
            cpu_id
        );

        let core_kind = if p_threads.contains(&cpu_id) {
            CoreKind::Performance
        } else if e_threads.contains(&cpu_id) {
            CoreKind::Efficiency
        } else {
            CoreKind::Unknown
        };

        freqs.push(CoreFreq {
            cpu_id,
            base_khz: read_u64_file(&base_path),
            boost_khz: read_u64_file(&boost_path),
            current_khz: read_u64_file(&cur_path),
            core_kind,
        });
    }

    freqs
}
use std::path::Path;

/// Đọc giá trị nhiệt độ (milli‑°C) từ một file sysfs, trả về °C.
fn read_temp_millidegree(path: &Path) -> Option<f64> {
    let content = fs::read_to_string(path).ok()?;
    let milli: i64 = content.trim().parse().ok()?;
    Some(milli as f64 / 1000.0)
}

/// Quét /sys/class/thermal để lấy nhiệt độ các thermal zone.
/// Trả về Vec<(tên_zone, nhiệt_độ_C)>.
fn read_thermal_zones() -> Vec<(String, f64)> {
    let mut result = Vec::new();
    let base = Path::new("/sys/class/thermal");
    let Ok(entries) = fs::read_dir(base) else {
        return result;
    };

    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if !name.starts_with("thermal_zone") {
            continue;
        }
        let temp_path = entry.path().join("temp");
        if let Some(temp_c) = read_temp_millidegree(&temp_path) {
            // Thử đọc thêm "type" để biết zone này là gì (x86_pkg_temp, acpitz...)
            let zone_type = fs::read_to_string(entry.path().join("type"))
                .map(|s| s.trim().to_string())
                .unwrap_or_else(|_| "unknown".to_string());
            result.push((format!("{} ({})", name, zone_type), temp_c));
        }
    }
    result
}

/// Quét /sys/class/hwmon để lấy nhiệt độ từ coretemp (Intel) hoặc k10temp (AMD).
/// Trả về Vec<(nhãn, nhiệt_độ_C)>.
fn read_hwmon_temps() -> Vec<(String, f64)> {
    let mut result = Vec::new();
    let base = Path::new("/sys/class/hwmon");
    let Ok(entries) = fs::read_dir(base) else {
        return result;
    };

    for entry in entries.flatten() {
        let hwmon_dir = entry.path();
        // Đọc tên chip (coretemp, k10temp, ...)
        let chip_name = fs::read_to_string(hwmon_dir.join("name"))
            .map(|s| s.trim().to_string())
            .unwrap_or_default();

        // Chỉ quan tâm coretemp (Intel) hoặc k10temp (AMD)
        if !chip_name.contains("coretemp") && !chip_name.contains("k10temp") {
            continue;
        }

        // Quét tất cả file temp*_input
        let Ok(files) = fs::read_dir(&hwmon_dir) else {
            continue;
        };
        for f in files.flatten() {
            let fname = f.file_name().to_string_lossy().to_string();
            if !fname.starts_with("temp") || !fname.ends_with("_input") {
                continue;
            }
            if let Some(temp_c) = read_temp_millidegree(&f.path()) {
                // Thử đọc label tương ứng (tempX_label)
                let label_path = hwmon_dir.join(fname.replace("_input", "_label"));
                let label = fs::read_to_string(&label_path)
                    .map(|s| s.trim().to_string())
                    .unwrap_or_else(|_| fname.clone());
                result.push((format!("{} / {}", chip_name, label), temp_c));
            }
        }
    }
    result
}

/// Lấy nhiệt độ CPU "tổng" (package) – ưu tiên thermal_zone có type chứa "pkg",
/// fallback sang hwmon temp1 (package của coretemp).
fn read_cpu_package_temp() -> Option<f64> {
    // 1. Thử thermal zone có "pkg" trong type
    if let Ok(entries) = fs::read_dir("/sys/class/thermal") {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if !name.starts_with("thermal_zone") {
                continue;
            }
            let zone_type = fs::read_to_string(entry.path().join("type"))
                .unwrap_or_default()
                .to_lowercase();
            if zone_type.contains("pkg") || zone_type.contains("cpu") {
                if let Some(t) = read_temp_millidegree(&entry.path().join("temp")) {
                    return Some(t);
                }
            }
        }
    }
    // 2. Fallback: hwmon temp1_input (package của coretemp)
    if let Ok(entries) = fs::read_dir("/sys/class/hwmon") {
        for entry in entries.flatten() {
            let chip = fs::read_to_string(entry.path().join("name"))
                .unwrap_or_default()
                .trim()
                .to_string();
            if chip == "coretemp" {
                let p = entry.path().join("temp1_input");
                if let Some(t) = read_temp_millidegree(&p) {
                    return Some(t);
                }
            }
        }
    }
    None
}
// ============================================================
// Main
// ============================================================
pub fn run() {
    run_once();
}

/// Repeatedly redraw the hardware report without adding a new screen of output.
pub fn run_status() {
    let interactive = io::stdout().is_terminal();
    loop {
        if interactive {
            print!("\x1B[2J\x1B[H");
        }
        run_once();
        let _ = io::stdout().flush();

        if !interactive {
            break;
        }
        thread::sleep(Duration::from_millis(500));
    }
}

fn run_once() {
    let mut info = CpuInfo::default();

    // ---------- 1. /proc/cpuinfo ----------
    if let Ok(cpuinfo) = fs::read_to_string("/proc/cpuinfo") {
        let (v, b, p, l) = parse_cpuinfo(&cpuinfo);
        info.vendor = v;
        info.brand = b;
        info.physical_cores = p;
        info.logical_cores = l;
    }

    // ---------- 2. P-core / E-core ----------
    let mut p_threads: HashSet<usize> = HashSet::new();
    let mut e_threads: HashSet<usize> = HashSet::new();

    if let Ok(content) = fs::read_to_string("/sys/devices/cpu_core/cpus") {
        p_threads = parse_cpu_ids(&content);
    }
    if let Ok(content) = fs::read_to_string("/sys/devices/cpu_atom/cpus") {
        e_threads = parse_cpu_ids(&content);
    }

    if !p_threads.is_empty() || !e_threads.is_empty() {
        info.p_threads = p_threads.len();
        info.e_threads = e_threads.len();
        // Đếm physical core bằng topology, không đoán bằng công thức
        info.p_cores = count_physical_cores_from_threads(&p_threads);
        info.e_cores = count_physical_cores_from_threads(&e_threads);
    }

    // ---------- 3. RAM ----------
    if let Ok(meminfo) = fs::read_to_string("/proc/meminfo") {
        for line in meminfo.lines() {
            if let Some(rest) = line.strip_prefix("MemTotal:") {
                if let Some(kb) = rest.split_whitespace().next() {
                    if let Ok(kb) = kb.parse::<u64>() {
                        info.total_ram_bytes = kb * 1024;
                    }
                }
                break;
            }
        }
    }

    // ---------- 4. Frequency (CPU 0) ----------
    info.frequency_mhz = get_cpu_frequency();

    // ---------- 5. Per-core freq ----------
    let per_core_freqs =
        read_per_core_frequencies(info.logical_cores, &p_threads, &e_threads);

    // ============================================================
    // In kết quả
    // ============================================================
    println!("========== THÔNG TIN CPU ==========");
    println!("Vendor         : {}", info.vendor);
    println!("Brand          : {}", info.brand);
    println!("Physical cores : {}", info.physical_cores);
    println!("Logical cores  : {}", info.logical_cores);

    if info.p_cores > 0 || info.e_cores > 0 {
        let p_smt = if info.p_cores > 0 {
            info.p_threads as f64 / info.p_cores as f64
        } else {
            0.0
        };
        let e_smt = if info.e_cores > 0 {
            info.e_threads as f64 / info.e_cores as f64
        } else {
            0.0
        };

        println!(
            "P-cores        : {} physical ({} threads, {:.1} thread/core)",
            info.p_cores, info.p_threads, p_smt
        );
        println!(
            "E-cores        : {} physical ({} threads, {:.1} thread/core)",
            info.e_cores, info.e_threads, e_smt
        );

        // Kiểm tra công thức: Logical == P_threads + E_threads
        let sum_threads = info.p_threads + info.e_threads;
        if sum_threads == info.logical_cores {
            println!(
                "✔ Cross-check  : P_threads + E_threads = {} = Logical cores",
                sum_threads
            );
        } else {
            println!(
                "⚠ Cross-check  : P_threads + E_threads = {} ≠ Logical cores ({})",
                sum_threads, info.logical_cores
            );
        }
        // Kiểm tra: Physical == P_cores + E_cores
        let sum_physical = info.p_cores + info.e_cores;
        if sum_physical == info.physical_cores {
            println!(
                "✔ Cross-check  : P_cores + E_cores = {} = Physical cores",
                sum_physical
            );
        } else {
            println!(
                "⚠ Cross-check  : P_cores + E_cores = {} ≠ Physical cores ({})",
                sum_physical, info.physical_cores
            );
        }
    } else {
        println!("P/E cores      : N/A");
    }

    match info.frequency_mhz {
        Some(mhz) => println!(
            "Frequency      : {:.2} MHz ({:.2} GHz) [CPU 0]",
            mhz,
            mhz / 1000.0
        ),
        None => println!("Frequency      : N/A"),
    }

    println!(
        "Total RAM      : {} bytes ({:.2} GiB)",
        info.total_ram_bytes,
        info.total_ram_bytes as f64 / 1024.0 / 1024.0 / 1024.0
    );

    // ---------- Bảng xung nhịp từng core ----------
    println!();
    println!("========== XUNG NHỊP TỪNG CORE ==========");
    println!(
        "{:>3} {:>1} | {:>12} | {:>12} | {:>12}",
        "CPU", "T", "Base (GHz)", "Boost (GHz)", "Current (GHz)"
    );
    println!("{:-<5}+{:-<14}+{:-<14}+{:-<14}", "", "", "", "");

    for cf in &per_core_freqs {
        let fmt = |opt: Option<u64>| {
            opt.map(|khz| format!("{:.2}", khz as f64 / 1_000_000.0))
                .unwrap_or_else(|| "N/A".to_string())
        };

        println!(
            "{:>3} {:>1} | {:>12} | {:>12} | {:>12}",
            cf.cpu_id,
            cf.core_kind.tag(),
            fmt(cf.base_khz),
            fmt(cf.boost_khz),
            fmt(cf.current_khz)
        );
    }

    // Ghi chú nếu thiếu base_frequency
    if !per_core_freqs.is_empty()
        && per_core_freqs.iter().all(|c| c.base_khz.is_none())
    {
        println!();
        println!(
            "N/A"
        );
    }
        // ---------- 6. Nhiệt độ ----------
    println!();
    println!("========== NHIỆT ĐỘ ==========");

    // Nhiệt độ package
    match read_cpu_package_temp() {
        Some(t) => println!("CPU Package   : {:.1} °C", t),
        None => println!("CPU Package   : N/A"),
    }

    // Nhiệt độ từng core / zone
    let thermal = read_thermal_zones();
    if !thermal.is_empty() {
        println!("\n-- Thermal zones --");
        for (name, t) in &thermal {
            println!("{:<30} : {:.1} °C", name, t);
        }
    }

    let hwmon = read_hwmon_temps();
    if !hwmon.is_empty() {
        println!("\n-- Hwmon (coretemp/k10temp) --");
        for (name, t) in &hwmon {
            println!("{:<30} : {:.1} °C", name, t);
        }
    }

    if thermal.is_empty() && hwmon.is_empty() {
        println!("No sensors found.");
    }
}
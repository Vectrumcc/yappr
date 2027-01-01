//! How fast this computer probably is, compared to the one the catalog's
//! speeds were measured on: a Ryzen 7 4750U with its built-in graphics.

use crate::{
    download::free_space,
    engine::{self, Gpu},
    recommend::Machine,
};
use std::{collections::HashMap, fs, path::Path};

/// Looks at the hardware. Takes a moment, because the graphics driver has to
/// start.
pub fn detect(models: &Path, measured: HashMap<String, f64>) -> Machine {
    let gpu = engine::gpu();
    Machine {
        cpu: cpu_speed(),
        gpu_memory: gpu.as_ref().map_or(0, usable_memory),
        gpu: gpu.map(|g| gpu_speed(&g)),
        memory: usable_ram(&fs::read_to_string("/proc/meminfo").unwrap_or_default()),
        disk: free_space(models),
        measured,
    }
}

fn cpu_speed() -> f64 {
    let info = fs::read_to_string("/proc/cpuinfo").unwrap_or_default();
    let flags = info
        .lines()
        .find_map(|l| l.strip_prefix("flags"))
        .unwrap_or_default();
    let has = |flag: &str| flags.split_whitespace().any(|f| f == flag);
    let instructions = if has("avx512f") {
        1.2
    } else if has("avx2") && has("fma") {
        1.
    } else if has("avx") {
        0.6
    } else {
        0.4
    };
    let khz = fs::read_to_string("/sys/devices/system/cpu/cpu0/cpufreq/cpuinfo_max_freq")
        .ok()
        .and_then(|s| s.trim().parse::<f64>().ok());
    speed(engine::threads() as f64, khz.map(|k| k / 1e6), instructions)
}

/// Eight cores at 4.1 GHz with AVX2 are 1.
fn speed(cores: f64, ghz: Option<f64>, instructions: f64) -> f64 {
    // Memory holds the last cores back.
    let cores = (cores.min(16.) / 8.).powf(0.8);
    (cores * ghz.unwrap_or(3.5) / 4.1 * instructions).clamp(0.05, 4.)
}

fn gpu_speed(gpu: &Gpu) -> f64 {
    let name = gpu.description.to_lowercase();
    if gpu.separate {
        // Any separate card of the last ten years beats built-in graphics.
        return if gpu.memory >= 6 << 30 { 5. } else { 2.5 };
    }
    if name.contains("uhd") || name.contains("hd graphics") {
        0.35
    } else {
        1.
    }
}

/// A desktop and its apps already use some of a card's memory.
fn usable_memory(gpu: &Gpu) -> u64 {
    if gpu.separate {
        gpu.memory
            .saturating_sub(3 << 30)
            .min(gpu.free.max(1 << 30))
    } else {
        gpu.memory / 2
    }
}

/// In bytes.
fn read_meminfo(meminfo: &str, line: &str) -> Option<u64> {
    let kilobytes: u64 = meminfo
        .lines()
        .find_map(|l| l.strip_prefix(line))
        .and_then(|l| l.split_whitespace().next())
        .and_then(|n| n.parse().ok())?;
    Some(kilobytes * 1024)
}

/// Memory that programs can still get right now without anything having to
/// make room for them.
pub fn free_ram() -> Option<u64> {
    read_meminfo(&fs::read_to_string("/proc/meminfo").ok()?, "MemAvailable:")
}

/// Leaves room for everything else that is running.
fn usable_ram(meminfo: &str) -> u64 {
    let total = read_meminfo(meminfo, "MemTotal:").unwrap_or(8 << 30);
    total.saturating_sub(4 << 30).max(total / 3)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn older_and_smaller_processors_are_slower() {
        let benchmark = speed(8., Some(4.1), 1.);
        let laptop = speed(4., Some(4.0), 1.);
        let desktop = speed(6., Some(3.6), 0.4);
        assert!((benchmark - 1.).abs() < 1e-9);
        assert!(desktop < laptop && laptop < benchmark && desktop > 0.2);
    }

    #[test]
    fn memory_leaves_room_for_other_apps() {
        assert_eq!(usable_ram("MemTotal:  16777216 kB\n") >> 30, 12);
        assert!(usable_ram("MemTotal:  4194304 kB\n") >> 20 > 1300);
        assert_eq!(usable_ram("") >> 30, 4);
        let now = "MemTotal: 16777216 kB\nMemFree: 1024 kB\nMemAvailable:    2048 kB\n";
        assert_eq!(read_meminfo(now, "MemAvailable:"), Some(2 << 20));
        let card = Gpu {
            description: "NVIDIA GeForce GTX 1080".into(),
            separate: true,
            memory: 8 << 30,
            free: 5 << 30,
        };
        assert_eq!((usable_memory(&card) >> 30, gpu_speed(&card)), (5, 5.));
    }
}

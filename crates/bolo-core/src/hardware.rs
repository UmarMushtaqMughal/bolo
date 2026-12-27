//! What this computer can run, and which models suit it.

use std::path::Path;

use bolo_engine::Device;
use serde::Serialize;
use sysinfo::{CpuRefreshKind, Disks, MemoryRefreshKind, RefreshKind, System};

use crate::catalog::{self, ModelSpec};

const GIB: u64 = 1 << 30;
const MIB: u64 = 1 << 20;

#[derive(Debug, Clone, Serialize)]
pub struct Hardware {
    pub os: String,
    pub architecture: String,
    pub cpu: String,
    pub physical_cores: usize,
    pub logical_cores: usize,
    pub memory_total: u64,
    pub memory_available: u64,
    pub disk_free: u64,
    pub gpus: Vec<Device>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Recommendation {
    pub speech_model: &'static str,
    pub language_model: &'static str,
    pub reason: String,
}

impl Hardware {
    /// `devices` comes from the speech engine and is empty before it is installed.
    pub fn detect(data_folder: &Path, devices: &[Device]) -> Self {
        let system = System::new_with_specifics(
            RefreshKind::nothing()
                .with_memory(MemoryRefreshKind::nothing().with_ram())
                .with_cpu(CpuRefreshKind::nothing()),
        )
        .ok();
        let logical_cores = std::thread::available_parallelism().map_or(4, |count| count.get());
        Self {
            os: System::long_os_version().unwrap_or_else(|_| std::env::consts::OS.into()),
            architecture: std::env::consts::ARCH.into(),
            cpu: system
                .as_ref()
                .and_then(|system| system.cpus().first())
                .map(|cpu| cpu.brand().trim().to_owned())
                .unwrap_or_default(),
            physical_cores: System::physical_core_count().unwrap_or(logical_cores / 2).max(1),
            logical_cores,
            memory_total: system.as_ref().map_or(0, System::total_memory),
            memory_available: system.as_ref().map_or(0, System::available_memory),
            disk_free: free_space(data_folder),
            gpus: devices.iter().filter(|device| device.is_gpu).cloned().collect(),
        }
    }

    /// The discrete GPU with the most memory. Integrated GPUs share the CPU's
    /// memory bandwidth and are rarely faster than the CPU for this work.
    pub fn discrete_gpu(&self) -> Option<&Device> {
        self.gpus
            .iter()
            .filter(|gpu| !gpu.is_integrated && gpu.memory_total >= 2 * GIB)
            .max_by_key(|gpu| gpu.memory_total)
    }

    /// Threads for live recognition: every fast core, but not the
    /// hyper-threads, which slow this kind of work down.
    pub fn live_threads(&self) -> usize {
        self.physical_cores.clamp(1, 8)
    }

    /// Background jobs leave at least half of the cores alone.
    pub fn background_threads(&self) -> usize {
        (self.physical_cores / 2).clamp(1, 6)
    }

    pub fn recommend(&self) -> Recommendation {
        let memory_gb = self.memory_total as f64 / GIB as f64;
        let gpu = self.discrete_gpu();
        let slow = gpu.is_none() && self.physical_cores < 4;
        let speech_model = if memory_gb < 6.0 || slow {
            catalog::SPEECH_LIGHT
        } else {
            catalog::SPEECH_DEFAULT
        };
        let language_model = if memory_gb < 7.5 {
            catalog::LLM_LIGHT
        } else {
            catalog::LLM_DEFAULT
        };
        let device = gpu.map_or_else(
            || format!("{} CPU cores", self.physical_cores),
            |gpu| gpu.description.clone(),
        );
        Recommendation {
            speech_model,
            language_model,
            reason: format!("{memory_gb:.0} GB of memory, speech on {device}"),
        }
    }
}

/// Memory available right now, checked before a model is loaded.
pub fn available_memory() -> u64 {
    let refresh = RefreshKind::nothing().with_memory(MemoryRefreshKind::nothing().with_ram());
    System::new_with_specifics(refresh).map_or(0, |system| system.available_memory())
}

/// This process first, then everything it started, directly or indirectly.
pub fn process_tree() -> Vec<u32> {
    let mut tree = vec![sysinfo::Pid::from_u32(std::process::id())];
    let Ok(mut system) = System::new() else {
        return tree.into_iter().map(sysinfo::Pid::as_u32).collect();
    };
    system.refresh_processes(sysinfo::ProcessesToUpdate::All, true);
    // Process numbers are used again, so an old program can seem to be the
    // child of a new one. Real children are never older than their parent.
    let is_child = |process: &sysinfo::Process, tree: &[sysinfo::Pid]| {
        process
            .parent()
            .filter(|parent| tree.contains(parent))
            .and_then(|parent| system.process(parent))
            .is_some_and(|parent| parent.start_time() <= process.start_time())
    };
    loop {
        let children: Vec<sysinfo::Pid> = system
            .processes()
            .values()
            .filter(|process| !tree.contains(&process.pid()) && is_child(process, &tree))
            .map(|process| process.pid())
            .collect();
        if children.is_empty() {
            return tree.into_iter().map(sysinfo::Pid::as_u32).collect();
        }
        tree.extend(children);
    }
}

/// A plain-language warning when loading `model` would push the system into
/// swapping, or `None` when there is room.
pub fn memory_warning(model: &ModelSpec, available: u64) -> Option<String> {
    let needed = u64::from(model.memory_mb) * MIB;
    if available >= needed + 300 * MIB {
        return None;
    }
    Some(format!(
        "{} needs about {:.1} GB of memory and {:.1} GB is free. Close other apps, or choose a \
         smaller model in Models.",
        model.name,
        needed as f64 / GIB as f64,
        available as f64 / GIB as f64,
    ))
}

/// Free bytes on the disk that holds `folder`.
pub fn free_space(folder: &Path) -> u64 {
    // The folder may not exist yet; its nearest existing parent is on the same disk.
    let existing = folder
        .ancestors()
        .find(|path| path.exists())
        .and_then(|path| path.canonicalize().ok())
        .unwrap_or_else(|| folder.to_path_buf());
    // Windows canonical paths start with \\?\, mount points do not.
    let text = existing.to_string_lossy().replace(r"\\?\", "");
    let existing = Path::new(&text);
    let Ok(disks) = Disks::new_with_refreshed_list() else {
        return 0;
    };
    disks
        .iter()
        .filter(|disk| existing.starts_with(disk.mount_point()))
        .max_by_key(|disk| disk.mount_point().as_os_str().len())
        .map_or(0, |disk| disk.available_space())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn computer(memory_gb: u64, cores: usize, gpu_gb: Option<u64>) -> Hardware {
        Hardware {
            os: "Test".into(),
            architecture: "x86_64".into(),
            cpu: "Test CPU".into(),
            physical_cores: cores,
            logical_cores: cores * 2,
            memory_total: memory_gb * GIB,
            memory_available: memory_gb * GIB / 2,
            disk_free: 50 * GIB,
            gpus: gpu_gb
                .map(|size| Device {
                    index: 0,
                    name: "Vulkan0".into(),
                    description: "Test GPU".into(),
                    kind: "vulkan".into(),
                    is_gpu: true,
                    is_integrated: false,
                    memory_total: size * GIB,
                    memory_free: size * GIB,
                })
                .into_iter()
                .collect(),
        }
    }

    #[test]
    fn models_match_the_machine() {
        assert_eq!(
            computer(32, 8, Some(4)).recommend().speech_model,
            catalog::SPEECH_DEFAULT
        );
        assert_eq!(
            computer(16, 6, None).recommend().speech_model,
            catalog::SPEECH_DEFAULT
        );
        assert_eq!(
            computer(4, 2, None).recommend().speech_model,
            catalog::SPEECH_LIGHT
        );
        assert_eq!(
            computer(4, 2, None).recommend().language_model,
            catalog::LLM_LIGHT
        );
        assert_eq!(
            computer(16, 2, None).recommend().speech_model,
            catalog::SPEECH_LIGHT
        );
    }

    #[test]
    fn memory_warnings_are_specific() {
        let model = catalog::find(catalog::SPEECH_DEFAULT).unwrap();
        assert!(memory_warning(model, 8 * GIB).is_none());
        let warning = memory_warning(model, GIB / 2).unwrap();
        assert!(warning.contains("0.5 GB is free"), "{warning}");
    }

    #[test]
    fn helpers_are_found_in_the_process_tree() {
        let program = if cfg!(windows) { "ping" } else { "sleep" };
        let arguments: &[&str] = if cfg!(windows) {
            &["-n", "10", "127.0.0.1"]
        } else {
            &["10"]
        };
        let mut child = std::process::Command::new(program)
            .args(arguments)
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let tree = process_tree();
        let _ = child.kill();
        let _ = child.wait();
        assert_eq!(tree[0], std::process::id());
        assert!(tree.contains(&child.id()));
    }

    #[test]
    fn this_computer_can_be_detected() {
        let hardware = Hardware::detect(&std::env::temp_dir(), &[]);
        assert!(hardware.memory_total > GIB && hardware.logical_cores >= 1);
        assert!(hardware.disk_free > 0, "free disk space is known");
        assert!(hardware.live_threads() >= 1 && hardware.background_threads() >= 1);
    }
}

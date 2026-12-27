//! Helper processes. Bolo starts its own executable again with a special
//! argument, so there is only one program to install.

use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use bolo_engine::client::Worker;
use bolo_engine::protocol::Event;
use bolo_engine::{Device, Engine};
use bolo_platform::Desktop as _;

const WORKER: &str = "--speech-worker";
const DEVICES: &str = "--list-devices";

/// Call first in `main`. Returns true when this process was a helper and has
/// finished its work.
pub fn run_as_helper() -> bool {
    let mut arguments = std::env::args_os().skip(1);
    match arguments.next().as_deref().and_then(|argument| argument.to_str()) {
        Some(WORKER) => {
            if let Err(error) = bolo_engine::worker::main() {
                eprintln!("speech worker: {error}");
            }
            true
        }
        Some(DEVICES) => {
            let folder = arguments.next().map(PathBuf::from).unwrap_or_default();
            let devices = Engine::open(&folder)
                .map(|engine| engine.devices())
                .unwrap_or_default();
            println!("{}", serde_json::to_string(&devices).unwrap_or_default());
            true
        }
        _ => false,
    }
}

#[derive(Debug, Clone)]
pub struct Launcher {
    program: PathBuf,
}

impl Launcher {
    pub fn this_program() -> io::Result<Self> {
        Ok(Self {
            program: std::env::current_exe()?,
        })
    }

    /// With `keep_on_card`, Windows moves the memory of other programs off a
    /// full graphics card before that of this worker.
    pub fn speech_worker(
        &self,
        background: bool,
        keep_on_card: bool,
        on_event: impl FnMut(Event) + Send + 'static,
    ) -> io::Result<Worker> {
        let mut command = Command::new(&self.program);
        command.arg(WORKER);
        if keep_on_card {
            command.env("GGML_VK_ENABLE_MEMORY_PRIORITY", "1");
        }
        let worker = Worker::spawn(command, background, on_event)?;
        bolo_platform::desktop().adopt(worker.process_id);
        Ok(worker)
    }

    /// Compute devices as the speech engine sees them. Asked in a helper
    /// process because loading graphics drivers can crash.
    pub fn devices(&self, engine: &Path) -> Vec<Device> {
        let mut command = Command::new(&self.program);
        command
            .arg(DEVICES)
            .arg(engine)
            .stdin(Stdio::null())
            .stderr(Stdio::null());
        hide_console(&mut command);
        command
            .output()
            .ok()
            .and_then(|output| serde_json::from_slice(&output.stdout).ok())
            .unwrap_or_default()
    }
}

#[cfg(windows)]
pub fn hide_console(command: &mut Command) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    command.creation_flags(CREATE_NO_WINDOW);
}

#[cfg(not(windows))]
pub fn hide_console(_command: &mut Command) {}

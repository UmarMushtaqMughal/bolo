//! Starts and talks to a speech worker process.

use std::io::{self, BufReader, BufWriter};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::Mutex;

use crate::protocol::{read_frame, write_frame, Event, Request};

pub struct Worker {
    pub process_id: u32,
    input: Mutex<Option<BufWriter<ChildStdin>>>,
    process: Mutex<Child>,
}

impl Worker {
    /// Run `command` as a worker. `on_event` is called from a reader thread for
    /// every event, ending with [`Event::Exited`].
    pub fn spawn(
        mut command: Command,
        background: bool,
        mut on_event: impl FnMut(Event) + Send + 'static,
    ) -> io::Result<Self> {
        hide_console(&mut command, background);
        let mut process = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()?;
        let input = process.stdin.take().map(BufWriter::new);
        let output = process
            .stdout
            .take()
            .ok_or_else(|| io::Error::other("the speech worker has no output"))?;
        std::thread::Builder::new()
            .name("bolo-worker-events".into())
            .spawn(move || {
                let mut output = BufReader::new(output);
                while let Ok(Some((event, _))) = read_frame::<Event>(&mut output) {
                    on_event(event);
                }
                on_event(Event::Exited { code: None });
            })?;
        Ok(Self {
            process_id: process.id(),
            input: Mutex::new(input),
            process: Mutex::new(process),
        })
    }

    pub fn send(&self, request: &Request, samples: &[f32]) -> io::Result<()> {
        let mut input = self.input.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        match input.as_mut() {
            Some(input) => write_frame(input, request, samples),
            None => Err(io::Error::new(
                io::ErrorKind::BrokenPipe,
                "the speech worker has stopped",
            )),
        }
    }

    /// Give the process a moment to finish by itself, then end it. This is also
    /// how a model is unloaded: all of its memory is returned at once.
    pub fn stop(&self) {
        self.input
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .take();
        let mut process = self
            .process
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        for _ in 0..20 {
            if matches!(process.try_wait(), Ok(Some(_))) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        let _ = process.kill();
        let _ = process.wait();
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(windows)]
fn hide_console(command: &mut Command, background: bool) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x0000_4000;
    let priority = if background {
        BELOW_NORMAL_PRIORITY_CLASS
    } else {
        0
    };
    command.creation_flags(CREATE_NO_WINDOW | priority);
}

#[cfg(not(windows))]
fn hide_console(_command: &mut Command, _background: bool) {}

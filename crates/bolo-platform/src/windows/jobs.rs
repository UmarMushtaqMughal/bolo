//! Job objects: Windows itself keeps Bolo off the network, and ends every
//! helper process together with Bolo.
//!
//! Bolo's own code already refuses to contact other computers. This is the
//! second lock, for the parts Bolo did not write: the speech and language
//! engines, and the browser engine that draws the windows and would like to
//! talk to Microsoft.

use std::ffi::{c_void, OsString};
use std::io;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::sync::OnceLock;

use windows::core::PCWSTR;
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
    JobObjectNetRateControlInformation, SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JOBOBJECT_NET_RATE_CONTROL_INFORMATION, JOB_OBJECT_LIMIT, JOB_OBJECT_LIMIT_BREAKAWAY_OK,
    JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOB_OBJECT_NET_RATE_CONTROL_ENABLE,
    JOB_OBJECT_NET_RATE_CONTROL_FLAGS, JOB_OBJECT_NET_RATE_CONTROL_MAX_BANDWIDTH,
};
use windows::Win32::System::Threading::{
    GetCurrentProcess, OpenProcess, CREATE_BREAKAWAY_FROM_JOB, CREATE_NO_WINDOW, PROCESS_SET_QUOTA,
    PROCESS_TERMINATE,
};

/// Bytes per second a closed job may send to other computers. Not enough for a
/// single packet, so connections time out. Zero would mean "no limit". Traffic
/// within this computer is not affected.
const NOTHING: u64 = 1;

/// Bolo itself is in this job, and so is everything it starts.
static OWN: OnceLock<Option<isize>> = OnceLock::new();
/// The helpers, in a job inside the one above.
static HELPERS: OnceLock<Option<isize>> = OnceLock::new();

/// Close or open the network. Closed, nothing of Bolo reaches other computers;
/// open, only this process does and the helpers stay locked in. Returns whether
/// Windows accepted that.
///
/// Of two jobs inside each other only one can limit the network, and a job that
/// already does so takes in no processes from other jobs. That decides the order
/// of everything here.
pub fn close_network(closed: bool) -> bool {
    // SAFETY: the job handles are kept for as long as this process runs.
    unsafe {
        let (Some(own), Some(helpers)) = (own_job(), helpers_job()) else {
            return false;
        };
        let (open, close) = if closed { (helpers, own) } else { (own, helpers) };
        limit_network(open, false);
        limit_network(close, true)
    }
}

/// End this process when Bolo ends, however that happens, and never let it
/// reach the network.
pub fn adopt(process_id: u32) {
    // SAFETY: the process handle is closed again; the job is described below.
    unsafe {
        // Bolo's own job must exist first to be the outer one.
        own_job();
        let process = OpenProcess(PROCESS_SET_QUOTA | PROCESS_TERMINATE, false, process_id);
        if let (Some(job), Ok(process)) = (helpers_job(), process) {
            let _ = AssignProcessToJobObject(job, process);
            let _ = CloseHandle(process);
        }
    }
}

/// Start a program that is not part of Bolo's jobs. Inside, the network would
/// stay closed for it even after Bolo has ended.
pub fn start_outside(program: &Path, arguments: &[String]) -> io::Result<()> {
    outside(|flags| {
        Command::new(program)
            .args(arguments)
            .creation_flags(flags)
            .spawn()
            .map(|_| ())
    })
}

/// The same, and wait for what it has to say.
pub fn run_outside(program: &Path, arguments: &[OsString]) -> io::Result<Output> {
    let child = outside(|flags| {
        Command::new(program)
            .args(arguments)
            .creation_flags(flags | CREATE_NO_WINDOW.0)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
    })?;
    child.wait_with_output()
}

/// `start` creates a process with these flags.
fn outside<T>(start: impl FnOnce(u32) -> io::Result<T>) -> io::Result<T> {
    // SAFETY: the handle of the job is kept for as long as this process runs.
    unsafe {
        let Some(job) = own_job().filter(|job| limit(*job, JOB_OBJECT_LIMIT_BREAKAWAY_OK)) else {
            return start(0);
        };
        let started = start(CREATE_BREAKAWAY_FROM_JOB.0);
        limit(job, JOB_OBJECT_LIMIT(0));
        started
    }
}

unsafe fn own_job() -> Option<HANDLE> {
    let raw = *OWN.get_or_init(|| {
        let job = CreateJobObjectW(None, PCWSTR::null()).ok()?;
        AssignProcessToJobObject(job, GetCurrentProcess()).ok()?;
        Some(job.0 as isize)
    });
    raw.map(|job| HANDLE(job as *mut c_void))
}

/// Its only handle is never closed, so Windows does that when Bolo's process is
/// gone, and then ends every process in the job.
unsafe fn helpers_job() -> Option<HANDLE> {
    let raw = *HELPERS.get_or_init(|| {
        let job = CreateJobObjectW(None, PCWSTR::null()).ok()?;
        limit(job, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE).then_some(job.0 as isize)
    });
    raw.map(|job| HANDLE(job as *mut c_void))
}

unsafe fn limit(job: HANDLE, flags: JOB_OBJECT_LIMIT) -> bool {
    let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    limits.BasicLimitInformation.LimitFlags = flags;
    SetInformationJobObject(
        job,
        JobObjectExtendedLimitInformation,
        (&raw const limits).cast::<c_void>(),
        size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
    )
    .is_ok()
}

unsafe fn limit_network(job: HANDLE, closed: bool) -> bool {
    let control = JOBOBJECT_NET_RATE_CONTROL_INFORMATION {
        MaxBandwidth: NOTHING,
        ControlFlags: if closed {
            JOB_OBJECT_NET_RATE_CONTROL_ENABLE | JOB_OBJECT_NET_RATE_CONTROL_MAX_BANDWIDTH
        } else {
            JOB_OBJECT_NET_RATE_CONTROL_FLAGS(0)
        },
        DscpTag: 0,
    };
    SetInformationJobObject(
        job,
        JobObjectNetRateControlInformation,
        (&raw const control).cast::<c_void>(),
        size_of::<JOBOBJECT_NET_RATE_CONTROL_INFORMATION>() as u32,
    )
    .is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::JobObjects::IsProcessInJob;
    use windows::Win32::System::Threading::PROCESS_QUERY_LIMITED_INFORMATION;

    #[test]
    fn helpers_are_taken_in_while_the_network_is_closed() {
        let start = || {
            std::process::Command::new("ping")
                .args(["-n", "20", "127.0.0.1"])
                .stdout(std::process::Stdio::null())
                .spawn()
                .unwrap()
        };
        let is_adopted = |process_id: u32| unsafe {
            let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process_id).unwrap();
            let mut inside = Default::default();
            IsProcessInJob(process, helpers_job(), &mut inside).unwrap();
            let _ = CloseHandle(process);
            inside.as_bool()
        };
        assert!(close_network(true));
        let mut while_closed = start();
        adopt(while_closed.id());
        assert!(close_network(false));
        let mut while_open = start();
        adopt(while_open.id());
        let adopted = (is_adopted(while_closed.id()), is_adopted(while_open.id()));
        for child in [&mut while_closed, &mut while_open] {
            let _ = child.kill();
            let _ = child.wait();
        }
        assert_eq!(adopted, (true, true));
        assert!(close_network(true), "and closed again");
    }
}

//! Shared Unix helpers for the macOS and X11 overlay backends.
//!
//! The overlay is a detached, one-shot event-loop process. A non-blocking `flock` on a
//! file in the state directory keeps it a singleton without a daemon or platform service.

use std::fs::{self, File, OpenOptions};
use std::io;
use std::os::fd::AsRawFd;
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};

use crate::paths;

const LOCK_EX: i32 = 2;
const LOCK_NB: i32 = 4;

extern "C" {
    fn flock(fd: i32, operation: i32) -> i32;
    fn setsid() -> i32;
}

/// Held for as long as this process owns the overlay singleton lock.
pub struct InstanceLock {
    _file: File,
}

/// Try to become the single running overlay instance without blocking.
///
/// Returns `Ok(None)` when another process holds the lock.
pub fn acquire_instance() -> Result<Option<InstanceLock>, String> {
    let dir = paths::state_dir();
    fs::create_dir_all(&dir)
        .map_err(|e| format!("cannot create state dir {}: {e}", dir.display()))?;
    let path = dir.join("overlay.lock");
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(&path)
        .map_err(|e| format!("cannot open {}: {e}", path.display()))?;
    // SAFETY: `file` owns a valid Unix file descriptor for the call.
    let rc = unsafe { flock(file.as_raw_fd(), LOCK_EX | LOCK_NB) };
    if rc == 0 {
        return Ok(Some(InstanceLock { _file: file }));
    }
    let err = io::Error::last_os_error();
    if err.kind() == io::ErrorKind::WouldBlock {
        Ok(None)
    } else {
        Err(format!("cannot lock {}: {err}", path.display()))
    }
}

/// Best-effort check used before spawning a fresh overlay process.
pub fn instance_running() -> bool {
    matches!(acquire_instance(), Ok(None))
}

/// Spawn `tring overlay --quiet` outside the caller's session and process group.
///
/// Stdio is redirected to `/dev/null` so a hook or wrapper can exit immediately without
/// waiting on inherited pipes, and `setsid` keeps the overlay alive if the caller's
/// terminal closes.
pub fn spawn_detached() -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| format!("current_exe: {e}"))?;
    let mut cmd = Command::new(exe);
    cmd.arg("overlay")
        .arg("--quiet")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    // SAFETY: calling `setsid` is async-signal-safe and does not touch Rust state.
    unsafe {
        cmd.pre_exec(|| {
            if setsid() == -1 {
                Err(io::Error::last_os_error())
            } else {
                Ok(())
            }
        });
    }
    let child = cmd
        .spawn()
        .map_err(|e| format!("spawn overlay process: {e}"))?;
    // Dropping Child does not wait; the detached overlay exits on its own.
    drop(child);
    Ok(())
}

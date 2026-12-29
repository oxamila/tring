//! Small helpers for tring's optional background processes (`tray` and `overlay`).
//!
//! The PID file lets `tring uninstall` find and stop processes started by this installation;
//! the lock file keeps a second `tring tray` from starting alongside the first one.

use std::fs::{self, File, OpenOptions, TryLockError};
use std::path::{Path, PathBuf};

use crate::paths;

fn ensure_state_dir() -> Result<PathBuf, String> {
    let dir = paths::state_dir();
    fs::create_dir_all(&dir)
        .map_err(|e| format!("cannot create state dir {}: {e}", dir.display()))?;
    Ok(dir)
}

fn write_pid(path: &Path) -> Result<(), String> {
    fs::write(path, format!("{}\n", std::process::id()))
        .map_err(|e| format!("cannot write {}: {e}", path.display()))
}

/// Best-effort PID file removed when the guard is dropped.
pub struct PidFile {
    path: PathBuf,
}

impl PidFile {
    /// Record this process's PID in `state_dir/<name>`. Failures are ignored because the
    /// background process still works without it; `tring uninstall` then just cannot stop it.
    pub fn create(name: &str) -> Option<PidFile> {
        let dir = ensure_state_dir().ok()?;
        let path = dir.join(name);
        write_pid(&path).ok()?;
        Some(PidFile { path })
    }
}

impl Drop for PidFile {
    fn drop(&mut self) {
        // Another instance may have replaced the file already; never delete its PID.
        let mine = std::process::id().to_string();
        let recorded = fs::read_to_string(&self.path).unwrap_or_default();
        if recorded.trim() == mine {
            let _ = fs::remove_file(&self.path);
        }
    }
}

/// Non-blocking exclusive lock held for the lifetime of a background instance.
pub struct Instance {
    // Declared first so the PID file is removed before the lock is released.
    _pid: PidFile,
    _file: File,
}

impl Instance {
    /// Acquire `state_dir/<lock_name>` and record the PID in `state_dir/<pid_name>`.
    ///
    /// Returns `Ok(None)` when another process already holds the lock.
    pub fn acquire(lock_name: &str, pid_name: &str) -> Result<Option<Instance>, String> {
        let dir = ensure_state_dir()?;
        let lock_path = dir.join(lock_name);
        let file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(&lock_path)
            .map_err(|e| format!("cannot open {}: {e}", lock_path.display()))?;
        match file.try_lock() {
            Ok(()) => {
                let path = dir.join(pid_name);
                write_pid(&path)?;
                Ok(Some(Instance {
                    _file: file,
                    _pid: PidFile { path },
                }))
            }
            Err(TryLockError::WouldBlock) => Ok(None),
            Err(TryLockError::Error(e)) => Err(format!("cannot lock {}: {e}", lock_path.display())),
        }
    }
}

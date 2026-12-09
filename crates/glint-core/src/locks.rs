//! Which processes hold a file, or files inside a folder, open: Windows' Restart Manager (`rstrtmgr.dll`) and
//! Win32 process inspection, in a few milliseconds. The menu's facts use it ("In use by Word").

use glint_win::CallError;
use std::path::PathBuf;

/// A process that has a file open.
#[derive(Clone, Debug)]
pub struct LockingProcess {
    /// The process id.
    pub pid: u32,
    /// The name for a menu. It is the program's own name, or its exe's file name when it has none.
    pub name: String,
    /** "app", "service", "explorer", "console", or "critical". */
    pub kind: String,
}

/// Who has files open.
#[derive(Clone, Debug)]
pub struct LockReport {
    /// One entry per process other than this one, apps first and then by name.
    pub processes: Vec<LockingProcess>,
}

/// Why Windows' Restart Manager didn't say who has the files open.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// A Restart Manager session couldn't be started.
    #[error("Couldn't start Windows Restart Manager session")]
    Start(#[source] CallError),
    /// The files couldn't be registered with the session.
    #[error("Couldn't register resources with Restart Manager")]
    Register(#[source] CallError),
    /// The session couldn't list the processes using them.
    #[error("Couldn't query locking processes")]
    List(#[source] CallError),
}

/// Who has `paths` open, on the calling thread: the aware probes run on threads of their own.
///
/// # Errors
///
/// Any error from `who_locks`.
pub fn who_locks_now(paths: &[PathBuf]) -> Result<LockReport, Error> {
    imp::who_locks(paths)
}

mod imp {
    use super::{Error, LockReport, LockingProcess};
    use glint_model::paths::into_text;
    use glint_win::restart_manager::{AppKind, Process, Session};
    use std::collections::{HashMap, VecDeque};
    use std::fs;
    use std::path::{Path, PathBuf};

    /// Maximum files sampled inside folders so inspecting a large folder stays interactive (<25 ms).
    const MAX_FOLDER_FILES: usize = 512;

    /// Priority boost for files inside a folder that are most likely to hold locks (.exe, .dll, .db, etc.).
    fn lock_priority(path: &Path) -> u8 {
        match path
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase)
            .as_deref()
        {
            Some("exe" | "dll" | "sys" | "ocx" | "node" | "pyd") => 0,
            Some("db" | "sqlite" | "sqlite3" | "wal" | "shm" | "lock" | "lck" | "log") => 1,
            _ => 2,
        }
    }

    /// Expands target paths into concrete file paths for `RmRegisterResources`.
    /// For directories, performs a bounded breadth-first walk so open files inside the folder are detected.
    fn collect_candidate_files(targets: &[PathBuf]) -> Vec<PathBuf> {
        let mut files = Vec::new();
        let mut queue = VecDeque::new();

        for raw in targets {
            let p = raw.clone();
            if p.is_dir() {
                queue.push_back((p, 0usize));
            } else if p.exists() {
                files.push(p);
            }
        }

        let mut discovered = Vec::new();
        while let Some((dir, depth)) = queue.pop_front() {
            if files.len() + discovered.len() >= MAX_FOLDER_FILES * 2 {
                break;
            }
            let Ok(read_dir) = fs::read_dir(&dir) else {
                continue;
            };
            for entry in read_dir.flatten() {
                let path = entry.path();
                let Ok(ft) = entry.file_type() else {
                    continue;
                };
                if ft.is_file() {
                    discovered.push(path);
                } else if ft.is_dir() && !ft.is_symlink() && depth < 4 && queue.len() < 128 {
                    queue.push_back((path, depth + 1));
                }
            }
        }

        discovered.sort_by_key(|p| lock_priority(p));
        let remaining = MAX_FOLDER_FILES.saturating_sub(files.len());
        files.extend(discovered.into_iter().take(remaining));
        files
    }

    /// A window, or a kind Windows doesn't name, is an app.
    fn kind_label(kind: AppKind) -> &'static str {
        match kind {
            AppKind::Service => "service",
            AppKind::Explorer => "explorer",
            AppKind::Console => "console",
            AppKind::Critical => "critical",
            AppKind::Unknown | AppKind::MainWindow | AppKind::OtherWindow => "app",
        }
    }

    fn kind_rank(kind: &str) -> u8 {
        match kind {
            "app" => 0,
            "console" => 1,
            "explorer" => 2,
            "service" => 3,
            _ => 4,
        }
    }

    /// Who has `paths` open, found through the Restart Manager.
    ///
    /// # Errors
    ///
    /// When the session can't be started, a file can't be registered or the list of processes can't be read.
    pub(super) fn who_locks(paths: &[PathBuf]) -> Result<LockReport, Error> {
        let candidates = collect_candidate_files(paths);
        if candidates.is_empty() {
            return Ok(LockReport { processes: Vec::new() });
        }

        let session = Session::start().map_err(Error::Start)?;
        session.register_files(&candidates).map_err(Error::Register)?;
        let found = session.processes().map_err(Error::List)?;

        Ok(LockReport {
            processes: locking_processes(found),
        })
    }

    /// One entry per process other than this one, apps first, then by name.
    fn locking_processes(found: Vec<Process>) -> Vec<LockingProcess> {
        let self_pid = std::process::id();
        let mut by_pid: HashMap<u32, LockingProcess> = HashMap::new();

        for process in found {
            let pid = process.id;
            if pid == 0 || pid == self_pid || by_pid.contains_key(&pid) {
                continue;
            }
            // As text for the menu's facts, such as "In use by Word".
            let mut name = into_text(&process.name).trim().to_string();
            if name.is_empty() {
                name = process
                    .image_path()
                    .as_deref()
                    .and_then(Path::file_name)
                    .map_or_else(|| "Process".to_string(), into_text);
            }
            let kind = kind_label(process.kind).to_string();

            by_pid.insert(pid, LockingProcess { pid, name, kind });
        }

        let mut processes: Vec<LockingProcess> = by_pid.into_values().collect();
        processes.sort_by(|a, b| {
            kind_rank(&a.kind)
                .cmp(&kind_rank(&b.kind))
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
                .then_with(|| a.pid.cmp(&b.pid))
        });
        processes
    }

    #[cfg(test)]
    #[expect(clippy::disallowed_methods, reason = "tests check their own paths as text")]
    mod tests {
        use super::*;
        use std::io::{self, BufRead, BufReader, Read, Write};
        use std::os::windows::fs::OpenOptionsExt;
        use std::process::{Command, Stdio};

        /// The file `holds_a_file_open` opens, set by the test that starts it.
        const FILE: &str = "GLINT_TEST_HOLD_OPEN";
        /// What it prints once the file is open. The test runner prints its own text first, on the same line.
        const OPENED: &str = "the file is open";

        /// A child process that keeps a file open until its stdin closes. Does nothing when run as a test.
        #[test]
        #[ignore = "the process another test starts"]
        fn holds_a_file_open() {
            let Some(path) = std::env::var_os(FILE) else { return };
            let _file = fs::OpenOptions::new()
                .read(true)
                .write(true)
                .share_mode(0)
                .open(path)
                .unwrap();
            // Written directly, because the test runner captures `println!`.
            writeln!(io::stdout(), "{OPENED}").unwrap();
            let _ = io::stdin().read_to_end(&mut Vec::new());
        }

        #[test]
        fn detects_process_locking_file() {
            let dir = std::env::temp_dir().join(format!("glint-lock-test-{}", std::process::id()));
            let _ = fs::create_dir_all(&dir);
            let raw_file = dir.join("locked.txt");
            fs::write(&raw_file, b"glint lock test").unwrap();
            // Resolve 8.3 short names (e.g. RUNNER~1 on GitHub Actions) to a full Win32 path for Restart Manager.
            let file = fs::canonicalize(&raw_file)
                .map(|p| PathBuf::from(p.to_string_lossy().trim_start_matches(r"\\?\")))
                .unwrap_or(raw_file);

            let mut child = Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "--ignored", "locks::imp::tests::holds_a_file_open"])
                .env(FILE, &file)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .unwrap();
            // Ends when the child says the file is open, or when the child exits. There is no time limit, because a
            // slow machine can take many seconds to start a process.
            let mut output = BufReader::new(child.stdout.take().unwrap()).lines();
            let opened = output.any(|line| line.is_ok_and(|line| line.contains(OPENED)));
            let report = who_locks(std::slice::from_ref(&file));
            let pid = child.id();
            // `wait` closes the child's stdin, which ends it.
            let _ = child.wait();
            let _ = fs::remove_dir_all(&dir);

            assert!(opened, "the child process didn't open locked.txt");
            assert!(
                report.unwrap().processes.iter().any(|p| p.pid == pid),
                "Restart Manager should detect child PID {pid} holding locked.txt"
            );
        }
    }
}

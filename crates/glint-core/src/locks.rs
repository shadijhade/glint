//! Which processes hold a file, or files inside a folder, open: Windows' Restart Manager (`rstrtmgr.dll`) and
//! Win32 process inspection, in a few milliseconds. The menu's facts use it ("In use by Word").

use std::path::PathBuf;

#[derive(Clone, Debug)]
pub struct LockingProcess {
    pub pid: u32,
    pub name: String,
    pub service: Option<String>,
    /** "app", "service", "explorer", "console", or "critical". */
    pub kind: String,
    pub exe: Option<String>,
    pub stoppable: bool,
    pub start_time_low: u32,
    pub start_time_high: u32,
}

#[derive(Clone, Debug)]
pub struct LockReport {
    pub processes: Vec<LockingProcess>,
    pub files_checked: usize,
    pub elapsed_ms: f64,
}

/// Why Windows' Restart Manager didn't say who has the files open, with its error code.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("Couldn't start Windows Restart Manager session (error {0})")]
    Start(u32),
    #[error("Couldn't register resources with Restart Manager (error {0})")]
    Register(u32),
    #[error("Couldn't query locking processes (error {0})")]
    List(u32),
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
    use std::collections::{HashMap, VecDeque};
    use std::ffi::OsStr;
    use std::fs;
    use std::os::windows::ffi::OsStrExt;
    use std::path::{Path, PathBuf};
    use std::ptr;
    use std::time::Instant;
    use windows::Win32::Foundation::{CloseHandle, ERROR_MORE_DATA, ERROR_SUCCESS, FILETIME};
    use windows::Win32::System::Threading::{
        OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
    };
    use windows::core::PWSTR;

    const CCH_RM_SESSION_KEY: usize = 32;
    const CCH_RM_MAX_APP_NAME: usize = 255;
    const CCH_RM_MAX_SVC_NAME: usize = 63;

    const RM_SERVICE: u32 = 3;
    const RM_EXPLORER: u32 = 4;
    const RM_CONSOLE: u32 = 5;
    const RM_CRITICAL: u32 = 1000;

    /// Maximum files sampled inside folders so inspecting a large folder stays interactive (<25 ms).
    const MAX_FOLDER_FILES: usize = 512;
    /// Maximum files passed per `RmRegisterResources` call.
    const RM_BATCH_SIZE: usize = 128;

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct RmUniqueProcess {
        dw_process_id: u32,
        process_start_time: FILETIME,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct RmProcessInfo {
        process: RmUniqueProcess,
        str_app_name: [u16; CCH_RM_MAX_APP_NAME + 1],
        str_service_short_name: [u16; CCH_RM_MAX_SVC_NAME + 1],
        application_type: u32,
        app_status: u32,
        ts_session_id: u32,
        b_restartable: i32,
    }

    impl Default for RmProcessInfo {
        fn default() -> Self {
            Self {
                process: RmUniqueProcess::default(),
                str_app_name: [0; CCH_RM_MAX_APP_NAME + 1],
                str_service_short_name: [0; CCH_RM_MAX_SVC_NAME + 1],
                application_type: 0,
                app_status: 0,
                ts_session_id: 0,
                b_restartable: 0,
            }
        }
    }

    #[link(name = "rstrtmgr")]
    unsafe extern "system" {
        fn RmStartSession(p_session_handle: *mut u32, dw_session_flags: u32, str_session_key: *mut u16) -> u32;
        fn RmEndSession(dw_session_handle: u32) -> u32;
        fn RmRegisterResources(
            dw_session_handle: u32,
            n_files: u32,
            rgs_file_names: *const *const u16,
            n_applications: u32,
            rg_applications: *const RmUniqueProcess,
            n_services: u32,
            rgs_service_names: *const *const u16,
        ) -> u32;
        fn RmGetList(
            dw_session_handle: u32,
            pn_proc_info_needed: *mut u32,
            pn_proc_info: *mut u32,
            rg_affected_apps: *mut RmProcessInfo,
            lpdw_reboot_reasons: *mut u32,
        ) -> u32;
    }

    struct RmSession(u32);

    impl RmSession {
        /// Starts a Restart Manager session.
        ///
        /// # Errors
        ///
        /// When Windows can't start the session.
        fn start() -> Result<Self, Error> {
            let mut handle = 0u32;
            let mut key = [0u16; CCH_RM_SESSION_KEY + 1];
            // SAFETY: `handle` is a local the call writes, and `key` has the `CCH_RM_SESSION_KEY + 1` units the call
            // asks for.
            let rc = unsafe { RmStartSession(&raw mut handle, 0, key.as_mut_ptr()) };
            if rc != ERROR_SUCCESS.0 {
                return Err(Error::Start(rc));
            }
            Ok(Self(handle))
        }
    }

    impl Drop for RmSession {
        fn drop(&mut self) {
            // SAFETY: the session is the one `RmStartSession` gave this value, ended once, here.
            unsafe {
                let _ = RmEndSession(self.0);
            }
        }
    }

    fn wide_nul(s: &OsStr) -> Vec<u16> {
        s.encode_wide().chain(Some(0)).collect()
    }

    fn from_wide_nul(buf: &[u16]) -> String {
        let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        String::from_utf16_lossy(&buf[..end]).trim().to_string()
    }

    fn query_process_exe(pid: u32) -> Option<String> {
        // SAFETY: the process handle is used only between its `OpenProcess` and its `CloseHandle`, both here; `buf` is
        // 1024 units long and `size` says so.
        unsafe {
            let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
            let mut buf = [0u16; 1024];
            let mut size = u32::try_from(buf.len()).unwrap_or(u32::MAX);
            let ok = QueryFullProcessImageNameW(handle, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &raw mut size);
            let _ = CloseHandle(handle);
            ok.ok()?;
            if size == 0 {
                None
            } else {
                Some(String::from_utf16_lossy(&buf[..size as usize]))
            }
        }
    }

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

    /// A window, or a kind the API adds later, is an app.
    fn kind_label(app_type: u32) -> &'static str {
        match app_type {
            RM_SERVICE => "service",
            RM_EXPLORER => "explorer",
            RM_CONSOLE => "console",
            RM_CRITICAL => "critical",
            _ => "app",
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
    pub fn who_locks(paths: &[PathBuf]) -> Result<LockReport, Error> {
        let start = Instant::now();
        if paths.is_empty() {
            return Ok(LockReport {
                processes: Vec::new(),
                files_checked: 0,
                elapsed_ms: 0.0,
            });
        }

        let candidates = collect_candidate_files(paths);
        let files_checked = candidates.len();
        if candidates.is_empty() {
            return Ok(LockReport {
                processes: Vec::new(),
                files_checked: 0,
                elapsed_ms: start.elapsed().as_secs_f64() * 1000.0,
            });
        }

        let session = RmSession::start()?;
        register_files(&session, &candidates)?;
        let infos = list_processes(&session)?;

        Ok(LockReport {
            processes: locking_processes(infos),
            files_checked,
            elapsed_ms: start.elapsed().as_secs_f64() * 1000.0,
        })
    }

    /// Registers every file with the Restart Manager session, a batch at a time.
    ///
    /// # Errors
    ///
    /// When Windows refuses to register a batch of files.
    ///
    /// # Panics
    ///
    /// If a batch holds more than `u32::MAX` files, which `RM_BATCH_SIZE` rules out.
    fn register_files(session: &RmSession, candidates: &[PathBuf]) -> Result<(), Error> {
        let wide_files: Vec<Vec<u16>> = candidates.iter().map(|p| wide_nul(p.as_os_str())).collect();
        for chunk in wide_files.chunks(RM_BATCH_SIZE) {
            let ptrs: Vec<*const u16> = chunk.iter().map(Vec::as_ptr).collect();
            // SAFETY: `ptrs` holds `ptrs.len()` pointers to NUL-terminated strings owned by `wide_files`, which
            // outlives the call; no applications or services are passed.
            let rc = unsafe {
                RmRegisterResources(
                    session.0,
                    u32::try_from(ptrs.len()).expect("a chunk holds at most RM_BATCH_SIZE files"),
                    ptrs.as_ptr(),
                    0,
                    ptr::null(),
                    0,
                    ptr::null(),
                )
            };
            if rc != ERROR_SUCCESS.0 {
                return Err(Error::Register(rc));
            }
        }
        Ok(())
    }

    /// The processes using the registered files, asking again with room for as many as the first answer said.
    ///
    /// # Errors
    ///
    /// When Windows can't list the processes.
    fn list_processes(session: &RmSession) -> Result<Vec<RmProcessInfo>, Error> {
        let mut needed = 0u32;
        let mut count = 0u32;
        let mut reasons = 0u32;
        let mut infos: Vec<RmProcessInfo> = Vec::new();

        for _ in 0..4 {
            // SAFETY: `count` is how many entries `infos` has room for whenever its pointer isn't null (the two are set
            // together, below); the other pointers are to locals.
            let rc = unsafe {
                RmGetList(
                    session.0,
                    &raw mut needed,
                    &raw mut count,
                    if infos.is_empty() {
                        ptr::null_mut()
                    } else {
                        infos.as_mut_ptr()
                    },
                    &raw mut reasons,
                )
            };
            if rc == ERROR_SUCCESS.0 {
                infos.truncate(count as usize);
                break;
            } else if rc == ERROR_MORE_DATA.0 {
                count = needed.max(1);
                infos.resize(count as usize, RmProcessInfo::default());
            } else {
                return Err(Error::List(rc));
            }
        }
        Ok(infos)
    }

    /// One entry per process other than this one, apps first, then by name.
    fn locking_processes(infos: Vec<RmProcessInfo>) -> Vec<LockingProcess> {
        let self_pid = std::process::id();
        let mut by_pid: HashMap<u32, LockingProcess> = HashMap::new();

        for info in infos {
            let pid = info.process.dw_process_id;
            if pid == 0 || pid == self_pid || by_pid.contains_key(&pid) {
                continue;
            }
            let exe = query_process_exe(pid);
            let mut name = from_wide_nul(&info.str_app_name);
            if name.is_empty() {
                name = exe
                    .as_deref()
                    .and_then(|p| Path::new(p).file_name())
                    .and_then(|n| n.to_str())
                    .unwrap_or("Process")
                    .to_string();
            }
            let svc = from_wide_nul(&info.str_service_short_name);
            let service = if svc.is_empty() { None } else { Some(svc) };
            let kind = kind_label(info.application_type).to_string();
            let stoppable = info.application_type != RM_CRITICAL;

            by_pid.insert(
                pid,
                LockingProcess {
                    pid,
                    name,
                    service,
                    kind,
                    exe,
                    stoppable,
                    start_time_low: info.process.process_start_time.dwLowDateTime,
                    start_time_high: info.process.process_start_time.dwHighDateTime,
                },
            );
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

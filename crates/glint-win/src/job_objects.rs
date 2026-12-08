//! Job objects: processes held together, which Windows ends when their job is closed.

use crate::abi::size_u32;
use crate::error::{CallError, Named};
use std::os::windows::io::{AsHandle, AsRawHandle, FromRawHandle, OwnedHandle};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, IsProcessInJob, JOB_OBJECT_LIMIT_ACTIVE_PROCESS,
    JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOB_OBJECT_LIMIT_PROCESS_MEMORY,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation, SetInformationJobObject,
};
use windows::core::{BOOL, PCWSTR};

/// A job, which ends the processes it holds when it is dropped, however the process that made it ends.
#[derive(Debug)]
pub struct Job(OwnedHandle);

impl Job {
    /// A job that also holds each of its processes to `memory` bytes and to no processes of their own, and ends one
    /// that crashes without Windows' error report.
    ///
    /// # Errors
    ///
    /// When Windows can't make the job or limit it.
    pub fn limited(memory: usize) -> Result<Self, CallError> {
        let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_PROCESS_MEMORY
            | JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
            | JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION
            | JOB_OBJECT_LIMIT_ACTIVE_PROCESS;
        info.BasicLimitInformation.ActiveProcessLimit = 1;
        info.ProcessMemoryLimit = memory;
        Self::with(&info)
    }

    /// A job that only ends what it holds.
    ///
    /// # Errors
    ///
    /// When Windows can't make the job or set it up.
    pub fn ending() -> Result<Self, CallError> {
        let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        Self::with(&info)
    }

    /// A new job with the limits that `info` sets.
    ///
    /// # Errors
    ///
    /// When Windows can't make the job or set its limits.
    fn with(info: &JOBOBJECT_EXTENDED_LIMIT_INFORMATION) -> Result<Self, CallError> {
        // SAFETY: no pointers. The handle it gives is owned below.
        let handle = unsafe { CreateJobObjectW(None, PCWSTR::null()) }.named("CreateJobObjectW")?;
        // SAFETY: a handle just made, which nothing else owns or closes.
        let job = Self(unsafe { OwnedHandle::from_raw_handle(handle.0) });
        // SAFETY: the job is open, and `info` is a live structure passed with its own size.
        unsafe {
            SetInformationJobObject(
                job.handle(),
                JobObjectExtendedLimitInformation,
                std::ptr::from_ref(info).cast(),
                size_u32::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>(),
            )
        }
        .named("SetInformationJobObject")?;
        Ok(job)
    }

    /// Puts `process` in the job.
    ///
    /// # Errors
    ///
    /// When Windows can't assign the process to the job.
    pub fn assign(&self, process: impl AsHandle) -> Result<(), CallError> {
        let process = HANDLE(process.as_handle().as_raw_handle());
        // SAFETY: the job is open as long as `self`, and the process's handle as long as its borrow.
        unsafe { AssignProcessToJobObject(self.handle(), process) }.named("AssignProcessToJobObject")
    }

    /// Whether `process` is in the job.
    ///
    /// # Errors
    ///
    /// When Windows can't tell.
    pub fn holds(&self, process: impl AsHandle) -> Result<bool, CallError> {
        let process = HANDLE(process.as_handle().as_raw_handle());
        let mut inside = BOOL::default();
        // SAFETY: the job is open as long as `self`, the process's handle as long as its borrow, and `inside` is a
        // local the call writes.
        unsafe { IsProcessInJob(process, Some(self.handle()), &raw mut inside) }.named("IsProcessInJob")?;
        Ok(inside.as_bool())
    }

    fn handle(&self) -> HANDLE {
        HANDLE(self.0.as_raw_handle())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};

    #[test]
    fn each_job_holds_what_it_is_given_and_ends_it_when_dropped() {
        for job in [Job::ending().unwrap(), Job::limited(64 << 20).unwrap()] {
            // cmd waits for a line on its standard input, which stays open, so it runs until the job ends it.
            let mut child = Command::new("cmd.exe")
                .args(["/d", "/c", "set /p line="])
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .spawn()
                .unwrap();
            assert!(!job.holds(&child).unwrap());
            job.assign(&child).unwrap();
            assert!(job.holds(&child).unwrap());
            drop(job);
            let until = Instant::now() + Duration::from_secs(10);
            while child.try_wait().unwrap().is_none() {
                assert!(Instant::now() < until, "the process outlived its job");
                std::thread::sleep(Duration::from_millis(20));
            }
        }
    }
}

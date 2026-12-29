//! Keeps a program and everything it starts together, so that stopping it stops all of them.
use crate::claude::NO_WINDOW;
use anyhow::{Context, Result};
use tokio::process::{Child, Command};
use windows::{
    Win32::{
        Foundation::{CloseHandle, HANDLE},
        System::{Diagnostics::ToolHelp::*, JobObjects::*, Threading::*},
    },
    core::Owned,
};

/// Dropping it ends every program in it. Windows does the same when the assistant itself dies.
pub struct Job(Owned<HANDLE>);

// A handle to a job may be used from any thread.
unsafe impl Send for Job {}
unsafe impl Sync for Job {}

impl Job {
    fn limit(&self, flags: JOB_OBJECT_LIMIT) -> Result<()> {
        let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        info.BasicLimitInformation.LimitFlags = flags;
        unsafe { SetInformationJobObject(*self.0, JobObjectExtendedLimitInformation, &raw const info as _, size_of_val(&info) as u32)? };
        Ok(())
    }

    /// The program came to its own end, so what it left running was meant to stay.
    pub fn release(self) {
        let _ = self.limit(JOB_OBJECT_LIMIT(0));
    }
}

/// Starts a program inside a new job. It is held still until it is in there, so no child can slip out.
pub fn spawn(c: &mut Command) -> Result<(Child, Job)> {
    let job = Job(unsafe { Owned::new(CreateJobObjectW(None, None)?) });
    job.limit(JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE)?;
    let child = c.creation_flags(NO_WINDOW | CREATE_SUSPENDED.0).kill_on_drop(true).spawn()?;
    let (pid, handle) = child.id().zip(child.raw_handle()).context("chương trình tắt ngay khi vừa mở")?;
    unsafe {
        AssignProcessToJobObject(*job.0, HANDLE(handle))?;
        let threads = Owned::new(CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0)?);
        let mut t = THREADENTRY32 { dwSize: size_of::<THREADENTRY32>() as u32, ..Default::default() };
        let mut more = Thread32First(*threads, &mut t).is_ok();
        while more {
            if t.th32OwnerProcessID == pid {
                let thread = OpenThread(THREAD_SUSPEND_RESUME, false, t.th32ThreadID)?;
                ResumeThread(thread);
                let _ = CloseHandle(thread);
            }
            more = Thread32Next(*threads, &mut t).is_ok();
        }
    }
    Ok((child, job))
}

use crate::error::{AppError, ErrorCode};
use std::path::Path;
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use tokio::process::{Child, ChildStderr, ChildStdout, Command};

#[cfg(windows)]
use std::ptr;
#[cfg(windows)]
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
#[cfg(windows)]
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
    SetInformationJobObject, TerminateJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
};
#[cfg(windows)]
use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

#[cfg(windows)]
struct JobHandle(HANDLE);

#[cfg(windows)]
unsafe impl Send for JobHandle {}

#[cfg(windows)]
unsafe impl Sync for JobHandle {}

#[cfg(windows)]
impl Drop for JobHandle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
}

#[derive(Clone)]
pub struct ProcessKillHandle {
    #[cfg(windows)]
    job: Arc<Mutex<Option<JobHandle>>>,
    pid: Option<u32>,
}

impl ProcessKillHandle {
    pub fn kill_tree(&self) {
        #[cfg(windows)]
        {
            let taken = self.job.lock().ok().and_then(|mut guard| guard.take());
            if let Some(job) = taken {
                unsafe {
                    TerminateJobObject(job.0, 1);
                }
                drop(job);
                return;
            }
            if let Some(pid) = self.pid {
                let mut cmd = std::process::Command::new("taskkill");
                cmd.args(["/PID", &pid.to_string(), "/T", "/F"])
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null());
                #[cfg(windows)]
                {
                    use std::os::windows::process::CommandExt;
                    cmd.creation_flags(CREATE_NO_WINDOW);
                }
                let _ = cmd.status();
            }
        }
        #[cfg(not(windows))]
        {
            let _ = self.pid;
        }
    }
}

pub struct ManagedProcess {
    pub pid: Option<u32>,
    child: Child,
    kill_handle: ProcessKillHandle,
}

impl ManagedProcess {
    pub fn kill_handle(&self) -> ProcessKillHandle {
        self.kill_handle.clone()
    }

    pub fn take_stdout(&mut self) -> Option<ChildStdout> {
        self.child.stdout.take()
    }

    pub fn take_stderr(&mut self) -> Option<ChildStderr> {
        self.child.stderr.take()
    }

    pub async fn wait(&mut self) -> Result<std::process::ExitStatus, AppError> {
        self.child.wait().await.map_err(|err| {
            AppError::new(ErrorCode::Internal, "Ошибка ожидания завершения процесса")
                .with_detail(err.to_string())
        })
    }

    pub async fn kill_tree(&mut self) {
        self.kill_handle.kill_tree();
        let _ = self.child.start_kill();
        let _ = self.child.wait().await;
    }
}

pub fn spawn_hidden_process(exe: &Path, args: &[String]) -> Result<ManagedProcess, AppError> {
    let mut cmd = Command::new(exe);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .env("PYTHONUTF8", "1")
        .env("PYTHONIOENCODING", "utf-8");

    #[cfg(windows)]
    {
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let child = cmd.spawn().map_err(|err| {
        AppError::new(
            ErrorCode::Internal,
            format!(
                "Не удалось запустить процесс {}",
                exe.file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("утилиты")
            ),
        )
        .with_detail(err.to_string())
    })?;

    let pid = child.id();

    #[cfg(windows)]
    let job_arc = {
        let mut assigned_job: Option<JobHandle> = None;
        if let Some(raw_proc) = child.raw_handle() {
            unsafe {
                let job = CreateJobObjectW(ptr::null(), ptr::null());
                if !job.is_null() {
                    let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
                    info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
                    let ok_limit = SetInformationJobObject(
                        job,
                        JobObjectExtendedLimitInformation,
                        &info as *const _ as *const core::ffi::c_void,
                        std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
                    );
                    let ok_assign = if ok_limit != 0 {
                        AssignProcessToJobObject(job, raw_proc as HANDLE)
                    } else {
                        0
                    };
                    if ok_assign != 0 {
                        assigned_job = Some(JobHandle(job));
                    } else {
                        CloseHandle(job);
                    }
                }
            }
        }
        Arc::new(Mutex::new(assigned_job))
    };

    let kill_handle = ProcessKillHandle {
        #[cfg(windows)]
        job: job_arc,
        pid,
    };

    Ok(ManagedProcess {
        pid,
        child,
        kill_handle,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use tokio::io::{AsyncBufReadExt, BufReader};

    #[cfg(windows)]
    #[tokio::test]
    async fn test_spawn_hidden_process_and_kill_tree_terminates_child_and_grandchild() {
        use windows_sys::Win32::Foundation::{CloseHandle, STILL_ACTIVE};
        use windows_sys::Win32::System::Threading::{
            GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
        };

        let script = "$p = Start-Process -FilePath 'cmd.exe' -ArgumentList '/c','ping -n 30 127.0.0.1 >nul' -WindowStyle Hidden -PassThru; Write-Output $p.Id; $p.WaitForExit()";
        let args = vec![
            "-NoProfile".to_string(),
            "-Command".to_string(),
            script.to_string(),
        ];

        let mut proc = spawn_hidden_process(&PathBuf::from("powershell.exe"), &args).unwrap();
        let parent_pid = proc.pid.expect("parent pid must exist");
        let stdout = proc.take_stdout().unwrap();
        let mut lines = BufReader::new(stdout).lines();
        let line = lines.next_line().await.unwrap().unwrap();
        let child_pid: u32 = line.trim().parse().unwrap();

        proc.kill_tree().await;
        tokio::time::sleep(std::time::Duration::from_millis(150)).await;

        let is_alive = |pid: u32| -> bool {
            unsafe {
                let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
                if h.is_null() {
                    return false;
                }
                let mut code = 0u32;
                let ok = GetExitCodeProcess(h, &mut code);
                CloseHandle(h);
                ok != 0 && code == STILL_ACTIVE as u32
            }
        };

        assert!(!is_alive(parent_pid), "parent process should be killed");
        assert!(!is_alive(child_pid), "grandchild process should be killed");
    }
}

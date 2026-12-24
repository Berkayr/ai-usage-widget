//! Child processes with a deadline and a bound on what they may print.
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use std::io::{self, Read};
use std::os::fd::AsFd;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdout, Command, Stdio};
use std::time::{Duration, Instant};

const MAX_OUTPUT: usize = 64 * 1024 * 1024;

pub fn is_executable(path: &Path) -> bool {
    path.metadata().is_ok_and(|info| info.is_file() && info.permissions().mode() & 0o111 != 0)
}

/// Find a command on `PATH`.
pub fn which(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_else(|| "/bin:/usr/bin".into());
    std::env::split_paths(&path)
        .map(|folder| if folder.as_os_str().is_empty() { PathBuf::from(".") } else { folder })
        .map(|folder| folder.join(name))
        .find(|candidate| is_executable(candidate))
}

/// Reads a pipe without blocking past a deadline, even when a descendant keeps the pipe open.
pub struct Output<P = ChildStdout> {
    pipe: P,
}

pub enum Chunk {
    Data(usize),
    End,
    Timeout,
}

impl<P: Read + AsFd> Output<P> {
    pub fn new(pipe: P) -> Self {
        Self { pipe }
    }

    pub fn read(&mut self, buffer: &mut [u8], deadline: Instant) -> io::Result<Chunk> {
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            let timeout = Timespec { tv_sec: left.as_secs() as i64, tv_nsec: left.subsec_nanos().into() };
            match poll(&mut [PollFd::new(&self.pipe, PollFlags::IN)], Some(&timeout)) {
                Ok(0) => return Ok(Chunk::Timeout),
                Ok(_) => {}
                Err(rustix::io::Errno::INTR) => continue,
                Err(error) => return Err(error.into()),
            }
            return Ok(match self.pipe.read(buffer)? {
                0 => Chunk::End,
                size => Chunk::Data(size),
            });
        }
    }
}

/// Kill the child if it is still running and collect its exit status.
pub fn stop(child: &mut Child) {
    let _ = child.kill();
    let _ = child.wait();
}

pub struct Finished {
    pub code: i32,
    pub stdout: Vec<u8>,
}

/// Run to completion and collect stdout; a timeout is a `TimedOut` error.
pub fn run(command: &mut Command, timeout: Duration) -> io::Result<Finished> {
    let deadline = Instant::now() + timeout;
    let mut child = command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn()?;
    let mut output = Output::new(child.stdout.take().expect("stdout is piped"));
    let mut stdout = Vec::new();
    let mut buffer = vec![0; 64 * 1024];
    let result = loop {
        match output.read(&mut buffer, deadline) {
            Ok(Chunk::Data(size)) if stdout.len() + size <= MAX_OUTPUT => stdout.extend_from_slice(&buffer[..size]),
            Ok(Chunk::Data(_)) => break Err(io::Error::other("Command printed too much")),
            Ok(Chunk::Timeout) => break Err(io::ErrorKind::TimedOut.into()),
            Ok(Chunk::End) => break wait_until(&mut child, deadline),
            Err(error) => break Err(error),
        }
    };
    if result.is_err() {
        stop(&mut child);
    }
    result.map(|code| Finished { code, stdout })
}

/// The exit code of a finished child; a signal is reported as its negative number.
pub fn exit_code(child: &mut Child) -> io::Result<Option<i32>> {
    Ok(child.try_wait()?.map(|status| status.code().unwrap_or_else(|| -status.signal().unwrap_or(1))))
}

pub fn wait_until(child: &mut Child, deadline: Instant) -> io::Result<i32> {
    loop {
        if let Some(code) = exit_code(child)? {
            return Ok(code);
        }
        if Instant::now() >= deadline {
            return Err(io::ErrorKind::TimedOut.into());
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Start a process that outlives this one and is not stopped by its terminal.
pub fn spawn_detached(command: &mut Command) -> io::Result<Child> {
    command.stdout(Stdio::null()).stderr(Stdio::null()).process_group(0).spawn()
}

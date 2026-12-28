//! Child processes: where they start, how they end.

use std::{
    io::{self, Read, Write},
    os::unix::process::CommandExt,
    process::{Child, Command, ExitStatus, Output, Stdio},
    sync::{Arc, Mutex, MutexGuard, PoisonError, mpsc},
    thread,
    time::{Duration, Instant},
};

use rustix::process::{
    Pid, Signal, WaitId, WaitIdOptions, kill_process, kill_process_group, setsid, waitid,
};

/// When a program ends, its output is in the pipes already. A program that it started in another session can keep
/// the pipes open for a long time.
const PIPES_AFTER_END: Duration = Duration::from_millis(250);

/// Starts all child processes on one thread.
///
/// A child gets the signal mask of the thread that starts it, and the background threads of GPUI block signals.
/// A server that starts there ignores SIGTERM. The thread of the launcher has the mask of the main thread.
#[derive(Clone)]
pub struct Launcher {
    jobs: mpsc::Sender<Job>,
    /// The programs of [`run`] that run now.
    runs: Arc<Mutex<Vec<Pid>>>,
}

type Job = (Command, mpsc::SyncSender<io::Result<Child>>);

impl Launcher {
    /// Call it on the main thread at program start. The thread ends when the last clone is dropped.
    #[expect(
        clippy::new_without_default,
        reason = "only the main thread may call it"
    )]
    pub fn new() -> Self {
        let (jobs, receiver) = mpsc::channel::<Job>();
        thread::Builder::new()
            .name("launcher".into())
            .spawn(move || {
                for (mut command, reply) in receiver {
                    let _ = reply.send(command.spawn());
                }
            })
            .expect("a thread for the launcher");
        Self {
            jobs,
            runs: Arc::default(),
        }
    }

    /// Kills the groups of the programs of [`run`] that still run. Call it when Verstack quits: the threads that
    /// would kill them at their timeout end with Verstack, and a login shell that reads its files would stay.
    pub fn end_runs(&self) {
        for &pid in self.runs().iter() {
            let _ = kill_process_group(pid, Signal::KILL);
            let _ = kill_process(pid, Signal::KILL);
        }
    }

    fn runs(&self) -> MutexGuard<'_, Vec<Pid>> {
        self.runs.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Starts the command on the thread of the launcher, in a new session.
    ///
    /// The session has no terminal. A child in a background group of a terminal stops when it reads the terminal
    /// (an interactive shell, or ssh that asks for a passphrase); without a terminal it fails at once. The child
    /// also leads a new process group with its own id, so [`Process::kill`] reaches the programs that it starts.
    pub fn spawn(&self, mut command: Command) -> io::Result<Child> {
        // SAFETY: the closure runs in the child between fork and exec. It calls only setsid(2), which is
        // async-signal-safe, and it does not allocate: `from_raw_os_error` keeps the number.
        #[expect(unsafe_code, reason = "std has no stable setsid for a child")]
        unsafe {
            command.pre_exec(|| {
                setsid()
                    .map(drop)
                    .map_err(|errno| io::Error::from_raw_os_error(errno.raw_os_error()))
            });
        }
        let (reply, result) = mpsc::sync_channel(1);
        self.jobs
            .send((command, reply))
            .map_err(|_| io::Error::other("the launcher has stopped"))?;
        result
            .recv()
            .map_err(|_| io::Error::other("the launcher has stopped"))?
    }
}

/// A child that leads its own session and process group.
pub(crate) struct Process {
    child: Child,
}

impl Process {
    /// The child must come from [`Launcher::spawn`].
    pub(crate) fn new(child: Child) -> Self {
        Self { child }
    }

    pub(crate) fn id(&self) -> u32 {
        self.child.id()
    }

    /// Whether the process has ended. It stays a zombie, so that no other process can take its id or the id of
    /// its group before [`Process::kill`].
    pub(crate) fn ended(&self) -> bool {
        let pid = Pid::from_child(&self.child);
        let options = WaitIdOptions::EXITED | WaitIdOptions::NOHANG | WaitIdOptions::NOWAIT;
        // An error means that nothing is left to wait for.
        !matches!(waitid(WaitId::Pid(pid), options), Ok(None))
    }

    /// Kills the process and all processes of its group, then reaps it.
    pub(crate) fn kill(mut self) -> Option<ExitStatus> {
        let pid = Pid::from_child(&self.child);
        // The group outlives its leader while children of the leader are in it.
        let _ = kill_process_group(pid, Signal::KILL);
        let _ = kill_process(pid, Signal::KILL);
        self.child.wait().ok()
    }

    /// Lets the process go on alone, also after Verstack quits. A thread reaps it when it ends: nothing waits for
    /// that thread.
    pub(crate) fn leave(mut self) {
        thread::spawn(move || self.child.wait());
    }

    /// Waits at most `time` for the process to end by itself, then kills its group.
    pub(crate) fn end_within(self, time: Duration) -> Option<ExitStatus> {
        let deadline = Instant::now() + time;
        while !self.ended() && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(5));
        }
        self.kill()
    }
}

/// Runs a short program and takes its output. After `timeout`, kills the group of the program.
///
/// The output can be cut: a program that the program started in another session can keep a pipe open after
/// the end. The caller must check that the output is whole.
pub(crate) fn run(launcher: &Launcher, command: Command, timeout: Duration) -> io::Result<Output> {
    run_with(launcher, command, None, timeout, &|| false).map(|ran| ran.output)
}

/// What [`run_with`] gives.
pub(crate) struct Ran {
    pub(crate) output: Output,
    /// Both pipes reached their end, so nothing of the output is missing.
    pub(crate) whole: bool,
}

/// As [`run`], with `input` on the standard input. Also kills the group when `stop` gives true, and then gives an
/// error of the kind `Interrupted`.
pub(crate) fn run_with(
    launcher: &Launcher,
    mut command: Command,
    input: Option<Vec<u8>>,
    timeout: Duration,
    stop: &dyn Fn() -> bool,
) -> io::Result<Ran> {
    let stdin = if input.is_some() {
        Stdio::piped()
    } else {
        Stdio::null()
    };
    command
        .stdin(stdin)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = launcher.spawn(command)?;
    let pid = Pid::from_child(&child);
    launcher.runs().push(pid);
    // The id leaves the list before the reap: after the reap, another process can take it.
    let reap = |process: Process| {
        let mut runs = launcher.runs();
        runs.retain(|&run| run != pid);
        process.kill()
    };
    // The input goes on its own thread: a program that writes much before it reads all of its input waits until
    // somebody reads its output. A program that ends early ends the write with an error.
    if let (Some(input), Some(mut pipe)) = (input, child.stdin.take()) {
        thread::spawn(move || pipe.write_all(&input));
    }
    let stdout = drain(child.stdout.take());
    let stderr = drain(child.stderr.take());
    let process = Process::new(child);
    let deadline = Instant::now() + timeout;
    while !process.ended() {
        let (kind, reason) = if stop() {
            (io::ErrorKind::Interrupted, "the program was stopped")
        } else if Instant::now() >= deadline {
            (io::ErrorKind::TimedOut, "the program did not end in time")
        } else {
            thread::sleep(Duration::from_millis(5));
            continue;
        };
        reap(process);
        return Err(io::Error::new(kind, reason));
    }
    let status = reap(process).ok_or_else(|| io::Error::other("cannot reap the program"))?;
    let deadline = deadline.min(Instant::now() + PIPES_AFTER_END);
    let (stdout, out_whole) = collect(&stdout, deadline);
    let (stderr, err_whole) = collect(&stderr, deadline);
    Ok(Ran {
        output: Output {
            status,
            stdout,
            stderr,
        },
        whole: out_whole && err_whole,
    })
}

/// Reads a pipe on its own thread: a program that fills a pipe waits until somebody reads it. The thread ends
/// when the pipe closes. After an error it sends an empty chunk.
fn drain(pipe: Option<impl Read + Send + 'static>) -> mpsc::Receiver<Vec<u8>> {
    let (chunks, receiver) = mpsc::channel();
    if let Some(mut pipe) = pipe {
        thread::spawn(move || {
            let mut buffer = vec![0; 64 << 10];
            loop {
                match pipe.read(&mut buffer) {
                    Ok(0) => break,
                    Ok(n) => {
                        if chunks.send(buffer[..n].to_vec()).is_err() {
                            break;
                        }
                    }
                    Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                    Err(_) => {
                        let _ = chunks.send(Vec::new());
                        break;
                    }
                }
            }
        });
    }
    receiver
}

/// The bytes of a pipe until it closes, or until `deadline`, and whether the pipe reached its end.
fn collect(chunks: &mpsc::Receiver<Vec<u8>>, deadline: Instant) -> (Vec<u8>, bool) {
    let mut bytes = Vec::new();
    loop {
        match chunks.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
            Ok(chunk) if chunk.is_empty() => return (bytes, false),
            Ok(chunk) => bytes.extend(chunk),
            Err(mpsc::RecvTimeoutError::Disconnected) => return (bytes, true),
            Err(mpsc::RecvTimeoutError::Timeout) => return (bytes, false),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_that_keeps_a_pipe_open_does_not_hold_the_output() {
        // perl takes a new session, so the kill of the group misses it, and it keeps the standard error open
        // for 5 s. It prints its id after setsid, and the shell prints this id after perl closed its output.
        let mut command = Command::new("/bin/sh");
        command.args([
            "-c",
            r#"pid=$(perl -MPOSIX -e 'setsid() or die; print "$$\n"; close STDOUT; sleep 5' &); printf 'out %s' "$pid""#,
        ]);
        let start = Instant::now();
        let output = run(&Launcher::new(), command, Duration::from_secs(4)).unwrap();
        let took = start.elapsed();
        let text = String::from_utf8_lossy(&output.stdout).into_owned();
        let daemon = text
            .strip_prefix("out ")
            .and_then(|id| Pid::from_raw(id.trim().parse().ok()?));
        if let Some(daemon) = daemon {
            let _ = kill_process(daemon, Signal::KILL);
        }
        assert!(daemon.is_some(), "the output is {text:?}");
        assert!(took < Duration::from_secs(2), "the run took {took:?}");
    }

    // Guards against an input and an output that wait for each other when both are larger than a pipe, and against
    // a stop that leaves the program running.
    #[test]
    fn a_large_input_does_not_block_and_a_stop_kills() {
        let launcher = Launcher::new();
        let input: Vec<u8> = (0..1_000_000u32).map(|i| b'a' + (i % 26) as u8).collect();
        let cat = Command::new("/bin/cat");
        let ran = run_with(
            &launcher,
            cat,
            Some(input.clone()),
            Duration::from_secs(5),
            &|| false,
        )
        .unwrap();
        assert!(ran.whole);
        assert!(
            ran.output.stdout == input,
            "cat gave {} bytes",
            ran.output.stdout.len()
        );

        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("id");
        let mut sleep = Command::new("/bin/sh");
        sleep
            .arg("-c")
            .arg(format!("echo $$ > '{}'; exec sleep 10", file.display()));
        let id = || {
            let text = std::fs::read_to_string(&file).ok()?;
            Pid::from_raw(text.trim().parse().ok()?)
        };
        let start = Instant::now();
        let error = run_with(&launcher, sleep, None, Duration::from_secs(10), &|| {
            id().is_some()
        })
        .err();
        struct Kill(Option<Pid>);
        impl Drop for Kill {
            fn drop(&mut self) {
                if let Some(pid) = self.0 {
                    let _ = kill_process(pid, Signal::KILL);
                }
            }
        }
        let pid = id();
        let _kill = Kill(pid);
        assert_eq!(
            error.map(|error| error.kind()),
            Some(io::ErrorKind::Interrupted)
        );
        assert!(
            start.elapsed() < Duration::from_secs(2),
            "the stop took {:?}",
            start.elapsed()
        );
        assert!(
            rustix::process::test_kill_process(pid.unwrap()).is_err(),
            "sleep still runs"
        );
    }

    /// The mistake: a quit leaves a login shell and its children, because the thread that waits for the shell
    /// ends with Verstack.
    #[test]
    fn the_end_of_runs_kills_the_groups_that_run() {
        let dir = tempfile::tempdir().unwrap();
        let ids = dir.path().join("ids");
        let mut command = Command::new("/bin/sh");
        command
            .arg("-c")
            .arg(format!("sleep 10 & echo $$ $! > '{}'; wait", ids.display()));
        let launcher = Launcher::new();
        let waiting = {
            let launcher = launcher.clone();
            thread::spawn(move || run(&launcher, command, Duration::from_secs(10)))
        };
        let deadline = Instant::now() + Duration::from_secs(5);
        let [shell, sleep] = loop {
            let ids: Vec<Pid> = std::fs::read_to_string(&ids)
                .unwrap_or_default()
                .split_whitespace()
                .filter_map(|id| Pid::from_raw(id.parse().ok()?))
                .collect();
            if let [shell, sleep] = ids[..] {
                break [shell, sleep];
            }
            assert!(Instant::now() < deadline, "the shell did not start");
            thread::sleep(Duration::from_millis(5));
        };
        // Also a failed test leaves no process.
        struct Kill(Pid);
        impl Drop for Kill {
            fn drop(&mut self) {
                let _ = kill_process_group(self.0, Signal::KILL);
            }
        }
        let _kill = Kill(shell);

        launcher.end_runs();
        assert!(waiting.join().unwrap().is_ok());
        // The sleep goes to launchd, which reaps it soon.
        let deadline = Instant::now() + Duration::from_secs(1);
        while rustix::process::test_kill_process(sleep).is_ok() {
            assert!(Instant::now() < deadline, "the child of the shell is left");
            thread::sleep(Duration::from_millis(5));
        }
    }
}

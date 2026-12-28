//! Test 4 of section 8 in `docs/specs/language-server.md`: after the end of a service, no process of it is left,
//! also when the server does not answer `shutdown` and has a child of its own.
//!
//! The binary starts itself again as a fake server, and the fake starts itself once more as its child.

use std::{
    env, fs,
    io::{self, BufRead, BufReader, Write},
    path::PathBuf,
    process::{self, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

use futures::executor::block_on;
use rustix::process::{Pid, Signal, kill_process, test_kill_process};
use verstack_language::{End, LanguageService, State};
use verstack_lsp::{Config, Launcher, Program, Server, Timeouts};

const ROLE: &str = "VERSTACK_FAKE_ROLE";
const PIDS: &str = "VERSTACK_FAKE_PIDS";
/// The fake processes end by themselves after this time, also when the test cannot kill them.
const LIFETIME: Duration = Duration::from_secs(10);

fn main() {
    match env::var(ROLE).as_deref() {
        Ok("server") => fake_server(),
        Ok("child") => thread::sleep(LIFETIME),
        _ => test(),
    }
}

fn test() {
    let dir = tempfile::tempdir().unwrap();
    let pids = Pids(dir.path().join("pids"));
    let config = Config {
        name: "fake".into(),
        program: Program::Path(env::current_exe().unwrap()),
        args: Vec::new(),
        root: dir.path().to_owned(),
        env: vec![
            (ROLE.into(), "server".into()),
            (PIDS.into(), pids.0.clone().into()),
        ],
        settings: Default::default(),
        language_id: "rust".into(),
        extensions: vec!["rs".into()],
        log: dir.path().join("log"),
        timeouts: Timeouts {
            shutdown: Duration::from_millis(200),
            exit: Duration::from_millis(200),
            quit: Duration::from_millis(50),
        },
    };
    let server = Server::new(Launcher::new(), config);
    server.start();
    let deadline = Instant::now() + Duration::from_secs(5);
    while server.status().state != State::Loading {
        assert!(
            Instant::now() < deadline,
            "the fake did not start: {:?}",
            server.status()
        );
        thread::sleep(Duration::from_millis(5));
    }
    let [fake, child] = pids.read();

    let start = Instant::now();
    block_on(server.shut_down(End::Close));
    let took = start.elapsed();
    assert!(took < Duration::from_secs(1), "the end took {took:?}");
    // The child of the fake goes to launchd, which reaps it soon.
    let deadline = Instant::now() + Duration::from_secs(1);
    while [fake, child].iter().any(|&pid| exists(pid)) {
        assert!(
            Instant::now() < deadline,
            "a process is left: {:?}",
            [exists(fake), exists(child)]
        );
        thread::sleep(Duration::from_millis(5));
    }
    println!("test the end leaves no process ... ok");
}

fn exists(pid: Pid) -> bool {
    test_kill_process(pid).is_ok()
}

/// The ids that the fake wrote. A drop kills them, so a failed test leaves no process.
struct Pids(PathBuf);

impl Pids {
    fn read(&self) -> [Pid; 2] {
        let text = fs::read_to_string(&self.0).unwrap();
        let ids: Vec<Pid> = text
            .split_whitespace()
            .filter_map(|id| Pid::from_raw(id.parse().ok()?))
            .collect();
        [ids[0], ids[1]]
    }
}

impl Drop for Pids {
    fn drop(&mut self) {
        if let Ok(text) = fs::read_to_string(&self.0) {
            for pid in text
                .split_whitespace()
                .filter_map(|id| Pid::from_raw(id.parse().ok()?))
            {
                let _ = kill_process(pid, Signal::KILL);
            }
        }
    }
}

/// Answers `initialize` and nothing else, and ignores `exit` and the end of its input.
#[expect(
    clippy::zombie_processes,
    reason = "the test kills the group of the fake with its child"
)]
fn fake_server() {
    thread::spawn(|| {
        thread::sleep(LIFETIME);
        process::exit(1);
    });
    let child = Command::new(env::current_exe().unwrap())
        .env(ROLE, "child")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    fs::write(
        env::var(PIDS).unwrap(),
        format!("{} {}", process::id(), child.id()),
    )
    .unwrap();
    let mut input = BufReader::new(io::stdin());
    while let Some(message) = read(&mut input) {
        if message.contains("\"initialize\"") {
            let body = r#"{"jsonrpc":"2.0","id":1,"result":{"capabilities":{"positionEncoding":"utf-8"}}}"#;
            let mut output = io::stdout();
            write!(output, "Content-Length: {}\r\n\r\n{body}", body.len()).unwrap();
            output.flush().unwrap();
        }
    }
    thread::sleep(LIFETIME);
}

fn read(input: &mut impl BufRead) -> Option<String> {
    let mut length = 0;
    loop {
        let mut line = String::new();
        if input.read_line(&mut line).ok()? == 0 {
            return None;
        }
        match line.trim().split_once(':') {
            Some((name, value)) if name.eq_ignore_ascii_case("content-length") => {
                length = value.trim().parse().ok()?
            }
            _ if line.trim().is_empty() => break,
            _ => {}
        }
    }
    let mut body = vec![0; length];
    input.read_exact(&mut body).ok()?;
    String::from_utf8(body).ok()
}

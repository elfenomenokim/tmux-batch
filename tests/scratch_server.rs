//! Every result must equal what a separate `tmux` run of the same command prints.
//! Skipped without tmux unless `TMUX_BATCH_REQUIRE_TMUX` is set (CI sets it).
#![forbid(unsafe_code)]
#![cfg(unix)]

use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::thread;
use std::time::Duration;

use tmux_batch::{Outcome, Tmux};

struct Server {
    dir: PathBuf,
    socket: String,
}

impl Server {
    fn start(name: &str) -> Option<Self> {
        // A Unix socket path is limited to about 100 bytes, so stay directly under /tmp.
        let dir = PathBuf::from(format!("/tmp/tmux-batch-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("scratch dir");
        let socket = dir.join("s").to_string_lossy().to_string();
        let server = Self { dir, socket };
        let started = server
            .command(&[
                "-f",
                "/dev/null",
                "new-session",
                "-d",
                "-x",
                "40",
                "-y",
                "4",
                "printf 'one\\n\\ntwo  \\n'; sleep 30",
            ])
            .status();
        if !started.is_ok_and(|s| s.success()) {
            assert!(
                std::env::var_os("TMUX_BATCH_REQUIRE_TMUX").is_none(),
                "tmux did not start"
            );
            return None;
        }
        thread::sleep(Duration::from_millis(500));
        Some(server)
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new("tmux");
        command.args(["-S", &self.socket]).args(args);
        command
    }

    fn single(&self, args: &[&str]) -> Outcome {
        let done = self
            .command(args)
            .stdin(Stdio::null())
            .output()
            .expect("tmux");
        Outcome {
            rc: done.status.code().expect("exit code"),
            stdout: String::from_utf8(done.stdout).expect("utf8"),
            stderr: String::from_utf8(done.stderr).expect("utf8"),
        }
    }

    fn assert_matches(&self, commands: &[Vec<&str>]) {
        let results = Tmux::new().socket(&self.socket).run(commands);
        for (command, result) in commands.iter().zip(&results) {
            assert_eq!(result.as_ref(), Some(&self.single(command)), "{command:?}");
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self
            .command(&["kill-server"])
            .stderr(Stdio::null())
            .status();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn results_match_single_runs_around_a_failure() {
    let Some(server) = Server::start("match") else {
        return;
    };
    server.assert_matches(&[
        vec!["capture-pane", "-p", "-t", "%0"],
        vec!["capture-pane", "-p", "-t", "%99"],
        vec!["display-message", "-p", "#{pane_id}"],
        vec!["list-panes", "-a", "-F", "#{pane_id};x"],
        vec!["display-message", "-p", "a;"],
        vec!["capture-pane", "-p", "-t", "%0"],
    ]);
}

/// tmux parses a whole list before it runs any of it, so one bad command refuses the good ones too.
#[test]
fn a_command_tmux_refuses_to_parse_does_not_spoil_the_others() {
    let Some(server) = Server::start("refused") else {
        return;
    };
    for bad in [vec!["no-such-command"], vec!["capture-pane", "-Z"]] {
        for position in 0..4 {
            let mut commands = vec![vec!["display-message", "-p", "ok"]; 4];
            commands[position] = bad.clone();
            server.assert_matches(&commands);
        }
    }
    let _ = Tmux::new().socket(&server.socket).run(&[
        vec!["set-option", "-g", "@count", "1"],
        vec!["no-such-command"],
        vec!["set-option", "-ag", "@count", "2"],
    ]);
    assert_eq!(
        server.single(&["show-options", "-gv", "@count"]).stdout,
        "12\n",
        "each ran once"
    );
}

#[test]
fn more_commands_than_one_tmux_message_holds() {
    let Some(server) = Server::start("many") else {
        return;
    };
    let rows: Vec<String> = (0..500).map(|n| format!("row {n}")).collect();
    let commands: Vec<Vec<&str>> = rows
        .iter()
        .map(|row| vec!["display-message", "-p", row])
        .collect();
    let results = Tmux::new().socket(&server.socket).run(&commands);
    for (row, result) in rows.iter().zip(results) {
        assert_eq!(result.expect("answered").stdout, format!("{row}\n"));
    }
    let (long, too_long) = ("x".repeat(9_000), "x".repeat(20_000));
    server.assert_matches(&[
        vec!["display-message", "-p", &long],
        vec!["display-message", "-p", &long],
        vec!["display-message", "-p", &too_long],
        vec!["display-message", "-p", "after"],
    ]);
}

#[test]
fn a_buffer_read_before_a_failure_keeps_its_own_status() {
    let Some(server) = Server::start("buffer") else {
        return;
    };
    for text in ["ends with a newline\n", "no newline"] {
        let mut load = server
            .command(&["load-buffer", "-"])
            .stdin(Stdio::piped())
            .spawn()
            .expect("load-buffer");
        load.stdin
            .take()
            .expect("stdin")
            .write_all(text.as_bytes())
            .expect("write");
        assert!(load.wait().expect("wait").success());
        server.assert_matches(&[
            vec!["save-buffer", "-"],
            vec!["capture-pane", "-p", "-t", "%99"],
            vec!["show-buffer"],
            vec!["display-message", "-p", "after"],
        ]);
    }
}

#[test]
fn the_cli_answers_one_request_and_serves_lines() {
    let Some(server) = Server::start("cli") else {
        return;
    };
    let request = format!(
        r#"{{"id":1,"key":"k","socket":"{}","commands":[["display-message","-p","hi"]]}}"#,
        server.socket
    );
    let ask = |args: &[&str], input: &str| {
        let mut child = Command::new(env!("CARGO_BIN_EXE_tmux-batch"))
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("tmux-batch");
        child
            .stdin
            .take()
            .expect("stdin")
            .write_all(input.as_bytes())
            .expect("write");
        String::from_utf8(child.wait_with_output().expect("output").stdout).expect("utf8")
    };
    let row = r#"{"results":[{"rc":0,"stderr":"","stdout":"hi\n"}]}"#;
    assert_eq!(ask(&[], &request), format!("{row}\n"));
    let replies = ask(&["serve"], &format!("{request}\n{request}\n"));
    let lines: Vec<serde_json::Value> = replies
        .lines()
        .map(|l| serde_json::from_str(l).expect("json"))
        .collect();
    assert_eq!(lines[0]["results"][0]["stdout"], "hi\n");
    assert_eq!(lines[1], serde_json::json!({"id": 1, "same": true}));
}

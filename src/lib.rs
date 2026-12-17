//! Run several tmux commands in one tmux exec and get each command's own result.
//!
//! The commands are sent as one list, `c1 ; display-message -p <marker> ; c2 ; ...`, and stdout is
//! split at the markers. tmux stops a list at its first failing command, so that command gets the exit
//! status and stderr, and the list resumes after it in a new exec. A marker in front tells a list that
//! started from one tmux refused whole (an unknown command, a bad flag, too long): nothing ran in a
//! refused list, so it is sent again in smaller pieces.
//!
//! ```no_run
//! let results = tmux_batch::Tmux::new().run(&[
//!     ["display-message", "-p", "#{session_name}"],
//!     ["display-message", "-p", "#{pane_id}"],
//! ]);
//! ```
//!
//! A `None` result means the outcome is unknown: the command may or may not have run. Retry a read;
//! check the state before you repeat a command that changes something.
#![forbid(unsafe_code)]

use std::io::Read;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// What one command printed, as a separate `tmux <command>` run would report it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outcome {
    pub rc: i32,
    pub stdout: String,
    pub stderr: String,
}

/// Which tmux to call and how long one exec may take.
#[derive(Debug, Clone)]
pub struct Tmux {
    program: String,
    socket: Option<String>,
    timeout: Duration,
}

impl Default for Tmux {
    fn default() -> Self {
        Self {
            program: "tmux".into(),
            socket: None,
            timeout: Duration::from_secs(5),
        }
    }
}

impl Tmux {
    /// `tmux` from `PATH`, its default socket and a 5 s timeout per exec.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Use another tmux binary.
    #[must_use]
    pub fn program(mut self, program: impl Into<String>) -> Self {
        self.program = program.into();
        self
    }

    /// Talk to the server on this socket path (`tmux -S`).
    #[must_use]
    pub fn socket(mut self, socket: impl Into<String>) -> Self {
        self.socket = Some(socket.into());
        self
    }

    /// Kill an exec that runs longer than this.
    #[must_use]
    pub fn timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    /// Run the commands in order and return one entry per command.
    ///
    /// An entry is `None` for an empty command, output that is not UTF-8, a marker found where it
    /// should not be, a timeout or a failed exec. After a timeout or a failed exec the remaining
    /// commands are not run.
    #[must_use]
    pub fn run<C, A>(&self, commands: &[C]) -> Vec<Option<Outcome>>
    where
        C: AsRef<[A]>,
        A: AsRef<str>,
    {
        let commands: Vec<Vec<&str>> = commands
            .iter()
            .map(|c| c.as_ref().iter().map(AsRef::as_ref).collect())
            .collect();
        let mut results: Vec<Option<Outcome>> = vec![None; commands.len()];
        let nonce = nonce();
        let mut start = 0;
        // How many commands the next list may hold; smaller after a list that tmux refused.
        let mut limit = usize::MAX;
        while start < commands.len() {
            let command = &commands[start];
            if command.is_empty() {
                // `tmux` with no command would create and attach a session.
                start += 1;
                continue;
            }
            let end = list_end(&commands, start, limit, &nonce);
            if end - start < 2 {
                let mut argv = self.argv();
                argv.extend(command.iter().map(ToString::to_string));
                let Some(outcome) = exec(&argv, self.timeout) else {
                    return results;
                };
                if outcome.rc == 0 {
                    limit = limit.saturating_mul(2);
                }
                results[start] = outcome.decode();
                start += 1;
                continue;
            }
            let begin = format!("tmux-batch {nonce} begin");
            let mut argv = self.argv();
            argv.extend(["display-message".into(), "-p".into(), begin.clone()]);
            for (offset, command) in commands[start..end].iter().enumerate() {
                argv.push(";".into());
                argv.extend(command.iter().map(ToString::to_string));
                argv.extend([
                    ";".into(),
                    "display-message".into(),
                    "-p".into(),
                    marker(&nonce, start + offset),
                ]);
            }
            let Some(mut done) = exec(&argv, self.timeout).and_then(Exec::decode) else {
                return results;
            };
            let Some(rest) = done
                .stdout
                .strip_prefix(&format!("{begin}\n"))
                .map(str::to_string)
            else {
                if !refused(&done) {
                    return results;
                }
                limit = (end - start) / 2;
                continue;
            };
            done.stdout = rest;
            limit = limit.saturating_mul(2);
            let (finished, collided) = split(&done.stdout, &nonce, start, end - start);
            if collided {
                return results;
            }
            let count = finished.len();
            for (offset, out) in finished.into_iter().enumerate() {
                results[start + offset] = Some(Outcome {
                    rc: 0,
                    stdout: out,
                    stderr: String::new(),
                });
            }
            if count == end - start {
                if done.rc != 0 {
                    // Every marker printed yet tmux failed: no command can own that status.
                    for result in &mut results[start..end] {
                        *result = None;
                    }
                    return results;
                }
                start = end;
                continue;
            }
            if done.rc == 0 {
                return results; // A list that stopped early must have failed.
            }
            let failed = start + count;
            // Output after the last marker belongs to the command that failed.
            let tail = if count == 0 {
                done.stdout.as_str()
            } else {
                let last = format!("{}\n", marker(&nonce, failed - 1));
                done.stdout.rsplit_once(&last).map_or("", |(_, rest)| rest)
            };
            results[failed] = Some(Outcome {
                rc: done.rc,
                stdout: tail.to_string(),
                stderr: done.stderr,
            });
            start = failed + 1;
        }
        results
    }

    fn argv(&self) -> Vec<String> {
        let mut argv = vec![self.program.clone()];
        if let Some(socket) = &self.socket {
            argv.extend(["-S".into(), socket.clone()]);
        }
        argv
    }
}

struct Exec {
    rc: i32,
    stdout: Vec<u8>,
    stderr: Vec<u8>,
}

impl Exec {
    fn decode(self) -> Option<Outcome> {
        Some(Outcome {
            rc: self.rc,
            stdout: String::from_utf8(self.stdout).ok()?,
            stderr: String::from_utf8(self.stderr).ok()?,
        })
    }
}

fn drain(mut pipe: impl Read + Send + 'static) -> mpsc::Receiver<Vec<u8>> {
    let (send, receive) = mpsc::channel();
    thread::spawn(move || {
        let mut buffer = Vec::new();
        if pipe.read_to_end(&mut buffer).is_ok() {
            let _ = send.send(buffer);
        }
    });
    receive
}

/// One exec within the timeout; `None` on a timeout, a signal or a failed spawn.
fn exec(argv: &[String], timeout: Duration) -> Option<Exec> {
    let mut child = Command::new(&argv[0])
        .args(&argv[1..])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .ok()?;
    let (Some(out), Some(err)) = (child.stdout.take(), child.stderr.take()) else {
        let _ = child.kill();
        let _ = child.wait();
        return None;
    };
    let (out, err) = (drain(out), drain(err));
    let deadline = Instant::now().checked_add(timeout);
    let left = || deadline.map_or(timeout, |at| at.saturating_duration_since(Instant::now()));
    let code = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status.code(),
            Ok(None) if !left().is_zero() => thread::sleep(Duration::from_millis(1)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
        }
    };
    let rc = code?;
    // Another process can keep the pipes open after the client exits, so reading is bounded too.
    let grace = Duration::from_millis(500);
    let stdout = out.recv_timeout(left().max(grace)).ok()?;
    let stderr = err.recv_timeout(left().max(grace)).ok()?;
    Some(Exec { rc, stdout, stderr })
}

/// The end of the list that starts at `start`: at most `limit` commands that can share a list and fit
/// in one message to the server. tmux refuses a message over 16 KiB with "command too long".
fn list_end(commands: &[Vec<&str>], start: usize, limit: usize, nonce: &str) -> usize {
    const BYTES: usize = 15_000;
    // "; display-message -p <marker>" with room for the index, and the marker in front.
    let overhead = nonce.len() + 64;
    let mut size = overhead;
    let mut end = start;
    while end < commands.len() && end - start < limit && chainable(&commands[end]) {
        size += overhead + commands[end].iter().map(|arg| arg.len() + 1).sum::<usize>();
        if size > BYTES {
            break;
        }
        end += 1;
    }
    end
}

/// Whether tmux turned the whole list down before its first command, so it is safe to send again.
/// A server that went away may have run part of it.
fn refused(done: &Outcome) -> bool {
    let gone = ["server exited", "lost server"]
        .iter()
        .any(|text| done.stderr.contains(text));
    done.rc != 0 && done.stdout.is_empty() && !done.stderr.is_empty() && !gone
}

/// Whether the command can share a tmux command list with others.
///
/// tmux reads an argument that ends in `;` as a separator and a lone brace as a block. `save-buffer`
/// and `show-buffer` write through the client's file channel, and tmux 3.5a then drops the output of
/// the next command in the list. `kill-server` takes the markers down with it. Such a command gets an
/// exec of its own.
fn chainable(command: &[&str]) -> bool {
    let Some(&name) = command.first() else {
        return false;
    };
    let writes_buffer = ["save-buffer", "show-buffer"]
        .iter()
        .any(|full| name.len() >= 6 && full.starts_with(name))
        || name == "saveb"
        || name == "showb";
    let kills_server = name.len() >= 8 && "kill-server".starts_with(name);
    !writes_buffer
        && !kills_server
        && command
            .iter()
            .all(|arg| !arg.ends_with(';') && *arg != "{" && *arg != "}")
}

fn marker(nonce: &str, index: usize) -> String {
    format!("tmux-batch {nonce} {index}")
}

fn nonce() -> String {
    static CALLS: AtomicU64 = AtomicU64::new(0);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let call = CALLS.fetch_add(1, Ordering::Relaxed);
    format!("{:x}-{nanos:x}-{call:x}", std::process::id())
}

/// Split one exec's stdout at the markers of commands `[start, start + count)`.
/// Returns the finished outputs and whether a marker appeared where it should not.
fn split(stdout: &str, nonce: &str, start: usize, count: usize) -> (Vec<String>, bool) {
    let mut finished = Vec::new();
    let mut lines: Vec<&str> = Vec::new();
    let prefix = format!("tmux-batch {nonce} ");
    if stdout.is_empty() {
        return (finished, false);
    }
    let Some(text) = stdout.strip_suffix('\n') else {
        return (finished, true);
    };
    for line in text.split('\n') {
        if line.starts_with(&prefix) {
            if line != marker(nonce, start + finished.len()) || finished.len() >= count {
                return (finished, true);
            }
            finished.push(if lines.is_empty() {
                String::new()
            } else {
                lines.join("\n") + "\n"
            });
            lines.clear();
        } else if line.contains(&prefix) {
            // Output without a final newline ran into its marker.
            return (finished, true);
        } else {
            lines.push(line);
        }
    }
    // Output after the last marker belongs to the command that failed.
    (finished, false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_keeps_blank_lines_and_trailing_newlines() {
        let out = format!("one\n\ntwo\n\n{}\n{}\nx\n", marker("n", 0), marker("n", 1));
        let (finished, collided) = split(&out, "n", 0, 3);
        assert!(!collided);
        assert_eq!(finished, vec!["one\n\ntwo\n\n".to_string(), String::new()]);
    }

    #[test]
    fn split_flags_a_marker_out_of_place() {
        let out = format!("{}\n", marker("n", 1));
        assert!(split(&out, "n", 0, 2).1);
        assert!(split("no newline", "n", 0, 1).1);
        assert!(split(&format!("tail{}\n", marker("n", 0)), "n", 0, 1).1);
    }

    #[test]
    fn separators_blocks_and_buffer_writers_run_alone() {
        assert!(chainable(&["capture-pane", "-p", "-t", "%1"]));
        assert!(chainable(&["show-options", "-g"]));
        assert!(!chainable(&["display-message", "-p", "a;"]));
        assert!(!chainable(&["if-shell", "{"]));
        for name in [
            "save-buffer",
            "show-buffer",
            "saveb",
            "showb",
            "show-b",
            "kill-server",
        ] {
            assert!(!chainable(&[name]), "{name}");
        }
        assert!(!chainable(&[]));
    }

    #[test]
    fn a_missing_binary_answers_nothing() {
        let results = Tmux::new()
            .program("/nonexistent/tmux")
            .run(&[["list-sessions"], ["list-panes"]]);
        assert_eq!(results, vec![None, None]);
    }
}

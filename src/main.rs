//! `tmux-batch` reads one JSON request on stdin and prints one JSON answer; `tmux-batch serve` answers
//! one request per line until stdin closes. See README.md for the request and answer fields.
#![forbid(unsafe_code)]

use std::collections::HashMap;
use std::io::{BufRead, Read, Write};
use std::process::ExitCode;
use std::time::Duration;

use serde_json::{json, Value};
use tmux_batch::{Outcome, Tmux};

const USAGE: &str = "usage: tmux-batch < request.json | tmux-batch serve | tmux-batch --version";

fn parse(input: &Value) -> Result<(Tmux, Vec<Vec<String>>), String> {
    let text = |key: &str| match input.get(key) {
        None => Ok(None),
        Some(value) => value
            .as_str()
            .map(Some)
            .ok_or_else(|| format!("{key} must be a string")),
    };
    let mut tmux = Tmux::new();
    if let Some(program) = text("tmux")? {
        tmux = tmux.program(program);
    }
    if let Some(socket) = text("socket")? {
        tmux = tmux.socket(socket);
    }
    if let Some(value) = input.get("timeout_ms") {
        let millis = value
            .as_u64()
            .ok_or("timeout_ms must be a non-negative integer")?;
        tmux = tmux.timeout(Duration::from_millis(millis));
    }
    let commands = input
        .get("commands")
        .and_then(Value::as_array)
        .ok_or("commands must be an array")?
        .iter()
        .map(|command| {
            command
                .as_array()
                .ok_or("each command must be an array")?
                .iter()
                .map(|arg| {
                    arg.as_str()
                        .map(str::to_string)
                        .ok_or("arguments must be strings")
                })
                .collect::<Result<Vec<_>, _>>()
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok((tmux, commands))
}

fn rows(results: &[Option<Outcome>]) -> Value {
    results
        .iter()
        .map(|result| {
            result.as_ref().map_or(
                Value::Null,
                |o| json!({"rc": o.rc, "stdout": o.stdout, "stderr": o.stderr}),
            )
        })
        .collect()
}

/// Last answer per caller key; a repeat answer is sent as `{"same":true}` instead of the rows.
#[derive(Default)]
struct Seen {
    answers: HashMap<String, Vec<Option<Outcome>>>,
}

impl Seen {
    const LIMIT: usize = 64;

    fn answer(&mut self, key: Option<&str>, results: Vec<Option<Outcome>>) -> Value {
        let Some(key) = key else {
            return json!({"results": rows(&results)});
        };
        let complete = results.iter().all(Option::is_some);
        if complete && self.answers.get(key) == Some(&results) {
            return json!({"same": true});
        }
        let value = json!({"results": rows(&results)});
        if complete {
            if self.answers.len() >= Self::LIMIT && !self.answers.contains_key(key) {
                self.answers.clear();
            }
            self.answers.insert(key.to_string(), results);
        } else {
            self.answers.remove(key);
        }
        value
    }
}

/// One request per stdin line, one answer per line, each carrying the request's `id`.
fn serve() -> ExitCode {
    let mut seen = Seen::default();
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout().lock();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        let request = serde_json::from_str::<Value>(&line);
        let id = request
            .as_ref()
            .ok()
            .and_then(|value| value.get("id"))
            .cloned()
            .unwrap_or(Value::Null);
        let mut answer = match request
            .as_ref()
            .map_err(ToString::to_string)
            .and_then(parse)
        {
            Ok((tmux, commands)) => {
                let key = request
                    .as_ref()
                    .ok()
                    .and_then(|value| value.get("key"))
                    .and_then(Value::as_str);
                seen.answer(key, tmux.run(&commands))
            }
            Err(error) => json!({"error": error}),
        };
        answer["id"] = id;
        if writeln!(stdout, "{answer}")
            .and_then(|()| stdout.flush())
            .is_err()
        {
            return ExitCode::from(1);
        }
    }
    ExitCode::SUCCESS
}

fn once() -> ExitCode {
    let mut raw = Vec::new();
    let parsed = std::io::stdin()
        .read_to_end(&mut raw)
        .map_err(|e| e.to_string())
        .and_then(|_| serde_json::from_slice::<Value>(&raw).map_err(|e| e.to_string()))
        .and_then(|value| parse(&value));
    let (tmux, commands) = match parsed {
        Ok(parsed) => parsed,
        Err(error) => {
            eprintln!("tmux-batch: {error}");
            return ExitCode::from(2);
        }
    };
    let answer = json!({ "results": rows(&tmux.run(&commands)) });
    if writeln!(std::io::stdout().lock(), "{answer}").is_err() {
        return ExitCode::from(1);
    }
    ExitCode::SUCCESS
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        [] => once(),
        ["serve"] => serve(),
        ["--version" | "-V"] => {
            println!("tmux-batch {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        ["--help" | "-h"] => {
            println!("{USAGE}");
            ExitCode::SUCCESS
        }
        _ => {
            eprintln!("{USAGE}");
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seen_sends_same_only_for_a_complete_repeat() {
        let mut seen = Seen::default();
        let ok = || {
            vec![Some(Outcome {
                rc: 0,
                stdout: "a\n".into(),
                stderr: String::new(),
            })]
        };
        assert!(seen.answer(Some("k"), ok()).get("results").is_some());
        assert_eq!(seen.answer(Some("k"), ok()), json!({"same": true}));
        assert!(seen.answer(None, ok()).get("results").is_some());
        assert!(seen.answer(Some("k"), vec![None]).get("results").is_some());
        assert!(
            seen.answer(Some("k"), ok()).get("results").is_some(),
            "an unanswered command forgets the key"
        );
        let changed = vec![Some(Outcome {
            rc: 0,
            stdout: "b\n".into(),
            stderr: String::new(),
        })];
        assert!(seen.answer(Some("k"), changed).get("results").is_some());
    }

    #[test]
    fn tmux_and_socket_are_optional_but_typed() {
        assert!(parse(&json!({"commands": []})).is_ok());
        assert!(parse(&json!({"tmux": 1, "commands": []})).is_err());
        assert!(parse(&json!({"timeout_ms": -1, "commands": []})).is_err());
        assert!(parse(&json!({"commands": [["a", 1]]})).is_err());
        assert!(parse(&json!({})).is_err());
    }
}

<div align="center">

<img src="https://raw.githubusercontent.com/elfenomenokim/tmux-batch/main/docs/logo.svg" width="96" alt="three stacked bars: commands in one batch">

# tmux-batch

A command-line tool and Rust library that runs several tmux commands in one tmux exec and returns each command's own result.

[한국어](README.ko.md) · Rust

[![crates.io](https://img.shields.io/crates/v/tmux-batch)](https://crates.io/crates/tmux-batch)
[![license](https://img.shields.io/github/license/elfenomenokim/tmux-batch)](LICENSE)
[![tests](https://github.com/elfenomenokim/tmux-batch/actions/workflows/tests.yml/badge.svg)](https://github.com/elfenomenokim/tmux-batch/actions/workflows/tests.yml)

[Install](#install) · [Quick start](#quick-start) · [Reference](#reference) · [Limits](#limits)

</div>

Capturing 20 panes took a median 11.7 ms with tmux-batch and 107.6 ms with 20 separate `tmux` execs on
an Apple M5 Pro with tmux 3.5a ([docs/bench/result.json](docs/bench/result.json), 30 runs).

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/elfenomenokim/tmux-batch/main/docs/demo/result-dark.png">
    <img src="https://raw.githubusercontent.com/elfenomenokim/tmux-batch/main/docs/demo/result.png" width="820" alt="tmux-batch answering three commands, the second of which fails">
  </picture>
</p>

## Install

```sh
cargo install tmux-batch --locked
```

You need Rust and tmux. We ran it on macOS with tmux 3.5a. The CI workflow targets Ubuntu and macOS.

As a library:

```toml
[dependencies]
tmux-batch = "0.1"
```

## Quick start

Three commands, the middle one against a pane that does not exist. `socket` is the server's socket
path; leave it out to use the default server.

```console
$ cat request.json
{"socket":"s","commands":[["display-message","-p","#{session_name}"],["capture-pane","-p","-t","%9"],["capture-pane","-p","-t","%0"]]}
$ tmux-batch < request.json
{"results":[{"rc":0,"stderr":"","stdout":"demo\n"},{"rc":1,"stderr":"can't find pane: %9\n","stdout":""},{"rc":0,"stderr":"","stdout":"build passed\n\n\n\n\n\n"}]}
```

The failure stays with the command that failed, and the third command still ran.

A program that polls keeps one process open. With a `key`, an unchanged answer comes back as one
short line:

```console
$ tmux-batch serve < two-identical-requests.jsonl
{"id":1,"results":[{"rc":0,"stderr":"","stdout":"demo\n"},{"rc":1,"stderr":"can't find pane: %9\n","stdout":""},{"rc":0,"stderr":"","stdout":"build passed\n\n\n\n\n\n"}]}
{"id":2,"same":true}
```

From Rust:

```rust
use tmux_batch::Tmux;

let results = Tmux::new()
    .socket("/tmp/tmux-1000/default")
    .run(&[
        ["capture-pane", "-p", "-t", "%0"],
        ["capture-pane", "-p", "-t", "%1"],
    ]);
for result in results {
    match result {
        Some(outcome) if outcome.rc == 0 => print!("{}", outcome.stdout),
        Some(outcome) => eprint!("{}", outcome.stderr),
        None => eprintln!("unknown: run it yourself"),
    }
}
```

## Why

A program that watches tmux usually starts one `tmux` process per question. tmux accepts a list
(`tmux c1 \; c2`), but then you get one stdout, one exit status, and the list stops at the first
error. tmux-batch puts a marker after each command, splits stdout at the markers, gives the exit
status and stderr to the command that failed, and resumes the list after it. tmux also refuses a
whole list for one unknown command, bad flag or too much text; nothing has run then, so tmux-batch
sends it again in smaller pieces and only the bad command fails.

```mermaid
flowchart LR
    A["commands: c1, c2, c3"] --> B["one exec: marker ; c1 ; marker ; c2 ; marker ; c3 ; marker"]
    B --> C{"did tmux stop early?"}
    C -- no --> D["split stdout at markers"]
    C -- "yes, at c2" --> E["c1 is done, c2 gets rc and stderr"]
    E --> F["new exec from c3"]
```

Compared with what you may already use:

- [Control mode](https://github.com/tmux/tmux/wiki/Control-Mode) (`tmux -C`) keeps one client
  attached and also reports events. It is the better choice for a long-lived UI. You parse its
  protocol yourself, and a client has to attach to a session.
- [tmux_interface](https://crates.io/crates/tmux_interface) wraps tmux commands in typed Rust
  builders. It covers far more of the command surface; tmux-batch only batches and splits.
- A shell script with `\;` needs no install, but cannot tell which command failed.

## Reference

### Request

| Field | Meaning |
|---|---|
| `commands` | Required. A list of commands, each a list of arguments |
| `socket` | Socket path (`tmux -S`). Default: tmux's own |
| `tmux` | tmux binary. Default: `tmux` from `PATH` |
| `timeout_ms` | Limit for one exec. Default 5000 |
| `id` | `serve` only: copied into the answer |
| `key` | `serve` only: answer `{"same":true}` when every command answered and nothing changed since the last answer for this key (up to 64 keys) |

### Answer

`{"results":[...]}` with one entry per command: `{"rc":0,"stdout":"...","stderr":""}` or `null`.
In `serve` mode a bad line gets `{"id":...,"error":"..."}`.

Exit codes: 0 answered, 1 stdout could not be written, 2 bad input or arguments.

## Limits

- **`null` means unknown.** The command may or may not have run: a timeout, a failed exec, output
  that is not UTF-8, or an empty command. Retry a read. For a command that changes something, check
  the state first.
- A command with an argument ending in `;`, a lone `{` or `}`, and `save-buffer`, `show-buffer` or
  `kill-server` get an exec of their own. The result is still exact; you save nothing on that command. tmux 3.5a
  drops the next command's output after a buffer write inside a list.
- A command that succeeds inside a list reports an empty `stderr`, even if tmux wrote a warning.
- A long request is cut into several execs, because tmux takes about 16 KB at a time (roughly 150
  short commands).
- All commands in one request go to one server, in order, and later commands still run after one
  fails. This differs from `tmux c1 \; c2`, which stops.
- The check for aliases of `save-buffer` and `show-buffer` does not know your `command-alias` entries.
- Not built for Windows: there is no native tmux there.

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md); `cargo test` runs against a scratch tmux server.

## Licence

[MIT](LICENSE).

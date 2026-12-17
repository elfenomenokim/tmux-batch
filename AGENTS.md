# tmux-batch: notes for agents

## Set up for a user

1. Check the prerequisites:
   - `tmux -V` prints a version (for example `tmux 3.5a`). If not: `brew install tmux` or
     `sudo apt-get install tmux`.
   - `cargo --version` prints a version. If not, install Rust from https://rustup.rs.
2. Install:
   ```sh
   cargo install --git https://github.com/elfenomenokim/tmux-batch --locked
   ```
3. Steps only the person can do: typing their password if `sudo apt-get` asks. Say: "Please enter
   your password so I can install tmux."
4. Prove it works (starts a throwaway server and removes it):
   ```sh
   tmux -S /tmp/tb-check -f /dev/null new-session -d 'sleep 30'
   echo '{"socket":"/tmp/tb-check","commands":[["display-message","-p","ok"]]}' | tmux-batch
   tmux -S /tmp/tb-check kill-server
   ```
   Success: `{"results":[{"rc":0,"stderr":"","stdout":"ok\n"}]}`
5. If it fails:
   - `tmux-batch: command not found`: add `~/.cargo/bin` to `PATH`.
   - `{"results":[null]}`: tmux was not found or did not answer in time. Pass `"tmux":"/full/path"`.
   - `rc` 1 with `no server running` or `error connecting`: the `socket` path is wrong.

## Working in the repo

- `src/lib.rs`: batching, marker split, exec with timeout. `src/main.rs`: JSON CLI and `serve`.
- `tests/scratch_server.rs`: compares batched results with single `tmux` runs on its own server.

```sh
cargo test
cargo clippy --all-targets -- -D warnings
cargo build --release && python3 docs/bench/bench.py > docs/bench/result.json
```

Rules a test will not catch:

- `#![forbid(unsafe_code)]` stays.
- Answer fields are a wire format. Add fields; do not rename them.
- A result must equal what a separate run prints, or be `null`. Never guess.
- Send commands again only when the marker in front of the list is missing: that list never ran.
- Tests use their own socket. Never point them at the user's tmux server.

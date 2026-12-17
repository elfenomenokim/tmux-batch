# Contributing to tmux-batch

Fixes and reports are welcome. You do not need to ask before opening a pull request for a bug fix.

## Before you start

- **A bug:** open an [issue](https://github.com/elfenomenokim/tmux-batch/issues/new/choose) with the command, its output, your platform
  and the version.
- **A bigger change:** open an issue first so we can agree on the shape.
- **A security problem:** do not open a public issue. See [SECURITY.md](SECURITY.md).

## Set up

```sh
git clone https://github.com/elfenomenokim/tmux-batch
cd tmux-batch
cargo test
cargo clippy --all-targets -- -D warnings
cargo build --release
```

## What a good patch has

- **A test against a scratch tmux server** that compares the batched result with a separate `tmux` run.
- **The JSON fields kept compatible**: callers read them line by line.
- **A line under Unreleased** in [CHANGELOG.md](CHANGELOG.md) when a user will notice.
- **The platforms you did not test**, written in the pull request.

## Review

Every pull request runs an automatic DeepSeek review. Ask for another pass with `@claude review` in
a comment. If a finding looks wrong, say why in the pull request.

## Licence

Contributions are licensed under the MIT licence in [LICENSE](LICENSE).

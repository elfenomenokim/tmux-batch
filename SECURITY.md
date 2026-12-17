# Security policy

## Supported versions

Security fixes go into the latest release. Upgrade before reporting, in case the problem is already
fixed.

## Reporting a vulnerability

Report it privately, not in a public issue: use the
[Report a vulnerability](https://github.com/elfenomenokim/tmux-batch/security/advisories/new) form on the repository's Security tab.

Include the command, the version (`tmux-batch --version`), your platform, and what an attacker could do with
the result. You get a reply within a few days.

## In scope

- A result that reports another command's output or exit status.
- Output of one pane or command able to forge the result of another.
- A command executed that the caller did not send.

## Not a vulnerability

- Running whatever tmux commands the request contains, including `run-shell`. Treat the request as
  code: build it in your program, never from untrusted text.
- Reading panes on a socket your user can already open.

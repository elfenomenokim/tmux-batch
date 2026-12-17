<div align="center">

<img src="https://raw.githubusercontent.com/elfenomenokim/tmux-batch/main/docs/logo.svg" width="96" alt="three stacked bars: commands in one batch">

# tmux-batch

tmux 명령 여러 개를 tmux 한 번 실행으로 돌리고, 명령마다 결과를 따로 돌려주는 CLI 겸 Rust 라이브러리입니다.

[English](README.md) · Rust

[![crates.io](https://img.shields.io/crates/v/tmux-batch)](https://crates.io/crates/tmux-batch)
[![license](https://img.shields.io/github/license/elfenomenokim/tmux-batch)](LICENSE)
[![tests](https://github.com/elfenomenokim/tmux-batch/actions/workflows/tests.yml/badge.svg)](https://github.com/elfenomenokim/tmux-batch/actions/workflows/tests.yml)

[설치](#설치) · [빠른 시작](#빠른-시작) · [레퍼런스](#레퍼런스) · [한계](#한계)

</div>

창 20개를 캡처할 때 중앙값이 tmux-batch는 11.7ms, `tmux`를 20번 따로 실행하면 107.6ms였습니다.
Apple M5 Pro, tmux 3.5a에서 30회 측정했습니다([docs/bench/result.json](docs/bench/result.json)).

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="https://raw.githubusercontent.com/elfenomenokim/tmux-batch/main/docs/demo/result-dark.png">
    <img src="https://raw.githubusercontent.com/elfenomenokim/tmux-batch/main/docs/demo/result.png" width="820" alt="명령 3개 중 두 번째가 실패해도 결과가 명령별로 나오는 tmux-batch 출력">
  </picture>
</p>

## 설치

```sh
cargo install tmux-batch --locked
```

Rust와 tmux가 필요합니다. macOS와 tmux 3.5a에서 실행해 확인했고, CI 워크플로는 Ubuntu와 macOS를
대상으로 합니다.

라이브러리로 쓸 때:

```toml
[dependencies]
tmux-batch = "0.1"
```

## 빠른 시작

명령 세 개 중 가운데 것은 없는 pane을 가리킵니다. `socket`은 서버 소켓 경로이고, 빼면 기본 서버를
씁니다.

```console
$ cat request.json
{"socket":"s","commands":[["display-message","-p","#{session_name}"],["capture-pane","-p","-t","%9"],["capture-pane","-p","-t","%0"]]}
$ tmux-batch < request.json
{"results":[{"rc":0,"stderr":"","stdout":"demo\n"},{"rc":1,"stderr":"can't find pane: %9\n","stdout":""},{"rc":0,"stderr":"","stdout":"build passed\n\n\n\n\n\n"}]}
```

실패는 실패한 명령에만 남고, 세 번째 명령도 실행됩니다.

계속 확인하는 프로그램은 프로세스 하나를 띄워 두면 됩니다. `key`를 주면 바뀐 게 없을 때 짧은 한
줄만 돌아옵니다.

```console
$ tmux-batch serve < two-identical-requests.jsonl
{"id":1,"results":[{"rc":0,"stderr":"","stdout":"demo\n"},{"rc":1,"stderr":"can't find pane: %9\n","stdout":""},{"rc":0,"stderr":"","stdout":"build passed\n\n\n\n\n\n"}]}
{"id":2,"same":true}
```

Rust에서:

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

## 왜 만들었나

tmux를 지켜보는 프로그램은 보통 질문 하나마다 `tmux` 프로세스를 새로 띄웁니다. tmux는 명령 목록
(`tmux c1 \; c2`)도 받지만, 그러면 stdout과 종료 코드가 하나로 합쳐지고 첫 오류에서 멈춥니다.
tmux-batch는 명령마다 표식을 끼워 넣고 stdout을 표식에서 자릅니다. 종료 코드와 stderr는 실패한
명령에 붙이고, 그다음 명령부터 이어서 실행합니다. 모르는 명령이나 잘못된 옵션이 하나라도 있거나
내용이 너무 길면 tmux는 목록 전체를 거절합니다. 이때는 실행된 것이 없으므로 더 작게 나눠 다시
보내고, 잘못된 명령만 실패로 남깁니다.

```mermaid
flowchart LR
    A["명령 c1, c2, c3"] --> B["실행 한 번: 표식 ; c1 ; 표식 ; c2 ; 표식 ; c3 ; 표식"]
    B --> C{"중간에 멈췄나"}
    C -- 아니오 --> D["표식에서 stdout 분리"]
    C -- "예, c2에서" --> E["c1 완료, c2에 rc와 stderr"]
    E --> F["c3부터 새로 실행"]
```

비슷한 방법과의 차이:

- [control mode](https://github.com/tmux/tmux/wiki/Control-Mode)(`tmux -C`)는 클라이언트 하나를
  붙여 두고 이벤트도 알려 줍니다. 오래 떠 있는 UI라면 이쪽이 낫습니다. 대신 프로토콜을 직접
  해석해야 하고 세션에 attach해야 합니다.
- [tmux_interface](https://crates.io/crates/tmux_interface)는 tmux 명령을 타입이 있는 Rust
  빌더로 감쌉니다. 지원하는 명령 범위가 훨씬 넓습니다. tmux-batch는 묶어 실행하고 나누는 일만
  합니다.
- `\;`를 쓴 셸 스크립트는 설치가 필요 없지만 어느 명령이 실패했는지 알 수 없습니다.

## 레퍼런스

### 요청

| 필드 | 뜻 |
|---|---|
| `commands` | 필수. 명령 목록이며, 명령은 인자 목록입니다 |
| `socket` | 소켓 경로(`tmux -S`). 기본값은 tmux 기본 소켓 |
| `tmux` | tmux 실행 파일. 기본값은 `PATH`의 `tmux` |
| `timeout_ms` | 실행 한 번의 제한 시간. 기본 5000 |
| `id` | `serve` 전용. 응답에 그대로 담깁니다 |
| `key` | `serve` 전용. 모든 명령이 응답했고 같은 key의 직전 응답과 같으면 `{"same":true}` (key 최대 64개) |

### 응답

`{"results":[...]}`에 명령마다 `{"rc":0,"stdout":"...","stderr":""}` 또는 `null`이 하나씩
들어갑니다. `serve` 모드에서 잘못된 줄은 `{"id":...,"error":"..."}`를 받습니다.

종료 코드: 0 응답함, 1 stdout 쓰기 실패, 2 입력이나 인자 오류.

## 한계

- **`null`은 "알 수 없음"입니다.** 시간 초과, 실행 실패, UTF-8이 아닌 출력, 빈 명령일 때이며 그
  명령은 실행됐을 수도 있습니다. 읽기 명령은 다시 실행하면 됩니다. 상태를 바꾸는 명령은 먼저 상태를
  확인하세요.
- `;`로 끝나는 인자, 홀로 쓴 `{`나 `}`, `save-buffer`, `show-buffer`, `kill-server`는 따로 실행합니다.
  결과는 정확하지만 그 명령에서는 이득이 없습니다. tmux 3.5a는 목록 안에서 버퍼를 출력한 뒤 다음
  명령의 출력을 버립니다.
- 목록 안에서 성공한 명령의 `stderr`는 tmux가 경고를 냈더라도 빈 값입니다.
- 긴 요청은 여러 번에 나눠 보냅니다. tmux가 한 번에 받는 양이 약 16KB(짧은 명령 150개 정도)이기
  때문입니다.
- 요청 하나의 명령은 같은 서버에 순서대로 가며, 하나가 실패해도 나머지는 실행됩니다. 첫 오류에서
  멈추는 `tmux c1 \; c2`와 다릅니다.
- 직접 만든 `command-alias`로 부른 `save-buffer`/`show-buffer`는 알아보지 못합니다.
- Windows용은 없습니다. Windows에는 네이티브 tmux가 없습니다.

## 기여

[CONTRIBUTING.md](CONTRIBUTING.md)를 보세요. `cargo test`는 임시 tmux 서버를 상대로 돕니다.

## 라이선스

[MIT](LICENSE).

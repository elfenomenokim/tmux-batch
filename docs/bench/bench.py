#!/usr/bin/env python3
"""Time 20 pane captures as 20 tmux execs and as one tmux-batch call, on a scratch tmux server.

    python3 docs/bench/bench.py [path/to/tmux-batch] > docs/bench/result.json
"""
import json
import os
import platform
import shutil
import statistics
import subprocess
import sys
import tempfile
import time

PANES, RUNS = 20, 30


def main():
    binary = sys.argv[1] if len(sys.argv) > 1 else "target/release/tmux-batch"
    tmux = shutil.which("tmux")
    if tmux is None:
        sys.exit("tmux not found")
    scratch = tempfile.mkdtemp(prefix="tbb", dir="/tmp")
    base = [tmux, "-S", os.path.join(scratch, "s")]
    try:
        subprocess.run(base + ["-f", "/dev/null", "new-session", "-d", "-x", "200", "-y", "50", "seq 200; sleep 300"], check=True)
        for _ in range(PANES - 1):
            subprocess.run(base + ["new-window", "-d", "seq 200; sleep 300"], check=True)
        time.sleep(1)
        panes = subprocess.run(base + ["list-panes", "-a", "-F", "#{pane_id}"], capture_output=True, text=True, check=True).stdout.split()
        commands = [["capture-pane", "-p", "-t", pane] for pane in panes]
        request = json.dumps({"tmux": tmux, "socket": os.path.join(scratch, "s"), "commands": commands})

        def separate():
            return [subprocess.run(base + c, capture_output=True, text=True, check=True).stdout for c in commands]

        def batched():
            done = subprocess.run([binary], input=request, capture_output=True, text=True, check=True)
            return [row["stdout"] for row in json.loads(done.stdout)["results"]]

        if separate() != batched():
            sys.exit("results differ")
        # Take turns, so other work on the machine slows both alike.
        samples = {"separate_execs": [], "tmux_batch": []}
        for _ in range(RUNS):
            for name, call in (("separate_execs", separate), ("tmux_batch", batched)):
                start = time.perf_counter()
                call()
                samples[name].append((time.perf_counter() - start) * 1000)
        times = {name: {"median_ms": round(statistics.median(s), 1), "min_ms": round(min(s), 1)} for name, s in samples.items()}
        version = subprocess.run([tmux, "-V"], capture_output=True, text=True, check=True).stdout.strip()
        print(json.dumps({"panes": len(panes), "runs": RUNS, "system": platform.system(), "machine": platform.machine(),
                          "tmux": version, "python": platform.python_version(), **times}, indent=2))
    finally:
        subprocess.run(base + ["kill-server"], capture_output=True)
        shutil.rmtree(scratch, ignore_errors=True)


if __name__ == "__main__":
    main()

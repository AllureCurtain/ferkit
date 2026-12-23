"""Exercise a staged FerKit installation without accessing the user's preferences."""

import argparse
import json
import os
from pathlib import Path
import statistics
import subprocess
import tomllib


def run(*args, payload=None):
    return subprocess.run(args, input=payload, check=True, text=True, stdout=subprocess.PIPE, timeout=60).stdout


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("bin_dir", type=Path)
    parser.add_argument("--launcher", type=Path)
    parser.add_argument("--cli-only", action="store_true")
    args = parser.parse_args()
    suffix = ".exe" if os.name == "nt" else ""
    cli = args.bin_dir.resolve() / ("ferkit" + suffix)
    version = tomllib.loads((Path(__file__).resolve().parents[1] / "Cargo.toml").read_text(encoding="utf-8"))["workspace"]["package"]["version"]
    assert run(cli, "--version").strip() == f"ferkit {version}"
    assert len(json.loads(run(cli, "--describe"))) == 112
    config = tomllib.loads(run(cli, "mcp", "print-config", "--client", "codex"))
    assert config["mcp_servers"]["ferkit"]["args"] == ["mcp"]
    assert run(cli, "-n", "pipe", "base64-encode | base64-decode", "FerKit") == "FerKit"
    sample = json.dumps({"value": "x" * 65523})
    times = []
    for _ in range(11):
        report = json.loads(run(cli, "--output", "json", "detect", payload=sample))
        assert report["meta"]["detected_type"] == "json-format"
        times.append(report["meta"]["duration_ms"])
    median = statistics.median(times)
    print(f"FerKit {version} · 64 KiB detection median {median:.3f} ms")
    assert median < 5, "Smart Detection exceeded 5 ms"
    if not args.cli_only:
        gui = args.launcher or args.bin_dir / ("ferkit-gui" + suffix)
        output = run(gui.resolve(), "--smoke-test")
        assert "FerKit GUI ready" in output, output
        print(output.strip())


if __name__ == "__main__":
    main()

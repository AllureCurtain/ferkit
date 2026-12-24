"""Exercise a staged FerKit installation without accessing the user's preferences."""

import argparse
import json
import os
from pathlib import Path
import re
import statistics
import subprocess

try:
    import tomllib
except ModuleNotFoundError:  # Python 3.10 (e.g. ubuntu-22.04)
    tomllib = None


def run(*args, payload=None):
    proc = subprocess.Popen(
        args,
        stdin=subprocess.PIPE if payload is not None else subprocess.DEVNULL,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
    )
    try:
        stdout, stderr = proc.communicate(input=payload, timeout=60)
    except subprocess.TimeoutExpired:
        proc.kill()
        try:
            stdout, stderr = proc.communicate(timeout=5)
        except subprocess.TimeoutExpired:
            stdout, stderr = "", "<timed out waiting for pipes after kill>"
        raise RuntimeError(
            f"Command timed out after 60s: {args}\nstdout: {stdout}\nstderr: {stderr}"
        ) from None
    if proc.returncode != 0:
        raise RuntimeError(
            f"Command exited with {proc.returncode}: {args}\nstdout: {stdout}\nstderr: {stderr}"
        )
    return stdout


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("bin_dir", type=Path)
    parser.add_argument("--launcher", type=Path)
    parser.add_argument("--cli-only", action="store_true")
    args = parser.parse_args()
    suffix = ".exe" if os.name == "nt" else ""
    cli = args.bin_dir.resolve() / ("ferkit" + suffix)
    cargo_toml = (Path(__file__).resolve().parents[1] / "Cargo.toml").read_text(encoding="utf-8")
    if tomllib is not None:
        version = tomllib.loads(cargo_toml)["workspace"]["package"]["version"]
    else:
        match = re.search(r'(?m)^version\s*=\s*"([^"]+)"', cargo_toml)
        assert match, "workspace version not found in Cargo.toml"
        version = match.group(1)
    assert run(cli, "--version").strip() == f"ferkit {version}"
    assert len(json.loads(run(cli, "--describe"))) == 162
    codex_toml = run(cli, "mcp", "print-config", "--client", "codex")
    if tomllib is not None:
        config = tomllib.loads(codex_toml)
        assert config["mcp_servers"]["ferkit"]["args"] == ["mcp"]
    else:
        assert "[mcp_servers.ferkit]" in codex_toml, codex_toml
        assert 'args = ["mcp"]' in codex_toml, codex_toml
    assert run(cli, "-n", "pipe", "base64-encode | base64-decode", "FerKit") == "FerKit"
    sample = json.dumps({"value": "x" * 65523})
    times = []
    for _ in range(11):
        report = json.loads(run(cli, "--output", "json", "detect", payload=sample))
        assert report["meta"]["detected_type"] == "json-format"
        times.append(report["meta"]["duration_ms"])
    median = statistics.median(times)
    print(f"FerKit {version} · 64 KiB detection median {median:.3f} ms", flush=True)
    assert median < 5, "Smart Detection exceeded 5 ms"
    if not args.cli_only:
        gui = args.launcher or args.bin_dir / ("ferkit-gui" + suffix)
        print(f"Launching GUI smoke test: {gui.resolve()}", flush=True)
        output = run(gui.resolve(), "--smoke-test")
        assert "FerKit GUI ready" in output, output
        print(output.strip(), flush=True)


if __name__ == "__main__":
    main()

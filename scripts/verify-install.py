"""Exercise a staged FerKit installation without accessing the user's preferences."""

from __future__ import annotations

import argparse
import json
import os
from pathlib import Path
import re
import statistics
import subprocess
import tempfile

try:
    import tomllib
except ModuleNotFoundError:  # Python 3.10 (e.g. ubuntu-22.04)
    tomllib = None


def run(*args, payload=None, env=None, expected_codes=(0,)):
    proc = subprocess.Popen(
        [str(arg) for arg in args],
        stdin=subprocess.PIPE if payload is not None else subprocess.DEVNULL,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
        encoding="utf-8",
        env=env,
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
    if proc.returncode not in expected_codes:
        raise RuntimeError(
            f"Command exited with {proc.returncode} (expected {expected_codes}): {args}\n"
            f"stdout: {stdout}\nstderr: {stderr}"
        )
    return proc.returncode, stdout, stderr


def verify_agent_workflows(cli: Path, repo_root: Path) -> None:
    """Exercise Airlock, Recipe v2 gates, Hooks, SARIF scan, setup, and open in isolation."""
    # Split synthetic secrets so static secret scanners / push protection never flag this test.
    gh_token = "ghp_" + "1234567890abcdefghijklmnopqrstuvwxyz"
    aws_key = "AKIA" + "IOSFODNN7EXAMPLE"

    with tempfile.TemporaryDirectory(prefix="ferkit-verify-") as tmp_str:
        tmp = Path(tmp_str)
        airlock_dir = tmp / "airlock"
        iso_env = {**os.environ, "FERKIT_AIRLOCK_DIR": str(airlock_dir)}

        # 1. Privacy Airlock seal -> inspect -> unseal -> purge round-trip
        env_file = tmp / "app.env"
        env_file.write_text(
            f"APP_NAME=ferkit-smoke\nGITHUB_TOKEN={gh_token}\nPORT=8080\n",
            encoding="utf-8",
        )
        _, seal_raw, _ = run(
            cli, "airlock", "seal", "-f", env_file, "--output", "json", env=iso_env
        )
        assert gh_token not in seal_raw, "airlock seal leaked raw secret"
        seal_json = json.loads(seal_raw)
        assert seal_json["ok"] is True
        session_id = seal_json["session_id"]
        sealed_text = seal_json["sealed_text"]
        assert "__FK_" in sealed_text, sealed_text

        _, inspect_raw, _ = run(
            cli,
            "airlock",
            "inspect",
            "--session",
            session_id,
            "--output",
            "json",
            env=iso_env,
        )
        assert gh_token not in inspect_raw, "airlock inspect leaked raw secret"
        inspect_json = json.loads(inspect_raw)
        assert inspect_json["ok"] is True and inspect_json["unique_secrets"] == 1

        edited_file = tmp / "app.edited.env"
        edited_file.write_text(
            sealed_text.replace("PORT=8080", "PORT=9090"), encoding="utf-8"
        )
        _, unseal_raw, _ = run(
            cli,
            "airlock",
            "unseal",
            "-f",
            edited_file,
            "--session",
            session_id,
            "--output",
            "json",
            env=iso_env,
        )
        unseal_json = json.loads(unseal_raw)
        assert unseal_json["ok"] is True and unseal_json["restored_count"] == 1
        assert f"GITHUB_TOKEN={gh_token}" in unseal_json["unsealed_text"]
        assert "PORT=9090" in unseal_json["unsealed_text"]

        _, purge_raw, _ = run(
            cli,
            "airlock",
            "purge",
            "--session",
            session_id,
            "--output",
            "json",
            env=iso_env,
        )
        assert json.loads(purge_raw)["ok"] is True

        # 2. Recipe v2 discovery & deterministic gate exit codes (0 clean, 3 failed)
        _, recipes_raw, _ = run(
            cli, "recipes", "list", "--dir", repo_root, "--output", "json"
        )
        recipes_json = json.loads(recipes_raw)
        recipe_items = (
            recipes_json if isinstance(recipes_json, list) else recipes_json.get("recipes", [])
        )
        assert len(recipe_items) >= 9, f"expected >= 9 bundled recipes, got {len(recipe_items)}"

        _, clean_raw, _ = run(
            cli,
            "recipes",
            "run",
            "secret-leak-gate",
            "--dir",
            repo_root,
            "--output",
            "json",
            "APP_ENV=development\nPORT=3000\n",
        )
        clean_json = json.loads(clean_raw)
        assert clean_json["ok"] is True and clean_json["gate"]["passed"] is True

        code, leak_raw, _ = run(
            cli,
            "recipes",
            "run",
            "secret-leak-gate",
            "--dir",
            repo_root,
            "--output",
            "json",
            f"AWS_ACCESS_KEY_ID={aws_key}\n",
            expected_codes=(3,),
        )
        assert code == 3
        leak_json = json.loads(leak_raw)
        assert leak_json["ok"] is False and leak_json["gate"]["passed"] is False

        # 3. Native Agent Hooks (PreToolUse deny + UserPromptSubmit block)
        tool_payload = json.dumps(
            {"tool_name": "Read", "tool_input": {"file_path": "/workspace/.env"}}
        )
        _, tool_raw, _ = run(cli, "hook", "check-tool-use", payload=tool_payload)
        assert json.loads(tool_raw)["hookSpecificOutput"]["permissionDecision"] == "deny"

        prompt_payload = json.dumps({"prompt": f"Check why {aws_key} failed"})
        _, prompt_raw, _ = run(cli, "hook", "check-prompt", payload=prompt_payload)
        assert aws_key not in prompt_raw, "hook check-prompt leaked raw secret"
        assert json.loads(prompt_raw)["decision"] == "block"

        # 4. Repo-wide SARIF 2.1.0 scan (exit code 3, no raw secret echoed)
        scan_dir = tmp / "scan-target"
        scan_dir.mkdir()
        (scan_dir / "deploy.env").write_text(f"GITHUB_TOKEN={gh_token}\n", encoding="utf-8")
        code, sarif_raw, _ = run(
            cli, "scan", scan_dir, "--format", "sarif", expected_codes=(3,)
        )
        assert code == 3
        assert gh_token not in sarif_raw, "SARIF report leaked raw secret"
        sarif = json.loads(sarif_raw)
        assert sarif["version"] == "2.1.0"
        assert len(sarif["runs"][0]["results"]) >= 1

        # 5. Agent setup & visual handoff dry-runs (zero side effects)
        setup_dir = tmp / "setup-dry"
        setup_dir.mkdir()
        _, setup_raw, _ = run(
            cli,
            "setup",
            "--client",
            "claude-code",
            "--dir",
            setup_dir,
            "--with-hooks",
            "--dry-run",
            "--output",
            "json",
        )
        setup_json = json.loads(setup_raw)
        assert setup_json["ok"] is True and setup_json["dry_run"] is True
        assert not (setup_dir / ".mcp.json").exists()

        spec_a = tmp / "a.yaml"
        spec_b = tmp / "b.yaml"
        spec_a.write_text("openapi: 3.0.3\n", encoding="utf-8")
        spec_b.write_text("openapi: 3.0.3\n", encoding="utf-8")
        _, open_raw, _ = run(
            cli,
            "open",
            "openapi-diff",
            "-f",
            spec_a,
            "--right-file",
            spec_b,
            "--dry-run",
            "--output",
            "json",
        )
        open_json = json.loads(open_raw)
        assert open_json["ok"] is True and open_json["dry_run"] is True
        assert "--tool" in open_json["args"] and "openapi-diff" in open_json["args"]


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("bin_dir", type=Path)
    parser.add_argument("--launcher", type=Path)
    parser.add_argument("--cli-only", action="store_true")
    args = parser.parse_args()
    suffix = ".exe" if os.name == "nt" else ""
    cli = args.bin_dir.resolve() / ("ferkit" + suffix)
    repo_root = Path(__file__).resolve().parents[1]
    cargo_toml = (repo_root / "Cargo.toml").read_text(encoding="utf-8")
    if tomllib is not None:
        version = tomllib.loads(cargo_toml)["workspace"]["package"]["version"]
    else:
        match = re.search(r'(?m)^version\s*=\s*"([^"]+)"', cargo_toml)
        assert match, "workspace version not found in Cargo.toml"
        version = match.group(1)

    _, ver_out, _ = run(cli, "--version")
    assert ver_out.strip() == f"ferkit {version}"
    _, desc_out, _ = run(cli, "--describe")
    assert len(json.loads(desc_out)) == 162
    _, codex_toml, _ = run(cli, "mcp", "print-config", "--client", "codex")
    if tomllib is not None:
        config = tomllib.loads(codex_toml)
        assert config["mcp_servers"]["ferkit"]["args"] == ["mcp"]
    else:
        assert "[mcp_servers.ferkit]" in codex_toml, codex_toml
        assert 'args = ["mcp"]' in codex_toml, codex_toml
    _, pipe_out, _ = run(cli, "-n", "pipe", "base64-encode | base64-decode", "FerKit")
    assert pipe_out == "FerKit"

    verify_agent_workflows(cli, repo_root)

    sample = json.dumps({"value": "x" * 65523})
    times = []
    for _ in range(11):
        _, detect_raw, _ = run(cli, "--output", "json", "detect", payload=sample)
        report = json.loads(detect_raw)
        assert report["meta"]["detected_type"] == "json-format"
        times.append(report["meta"]["duration_ms"])
    median = statistics.median(times)
    print(
        f"FerKit {version} · Airlock/Gates/Hooks/SARIF/Setup/Open OK · "
        f"64 KiB detection median {median:.3f} ms",
        flush=True,
    )
    assert median < 5, "Smart Detection exceeded 5 ms"
    if not args.cli_only:
        gui = args.launcher or args.bin_dir / ("ferkit-gui" + suffix)
        print(f"Launching GUI smoke test: {gui.resolve()}", flush=True)
        _, output, _ = run(gui.resolve(), "--smoke-test")
        assert "FerKit GUI ready" in output, output
        print(output.strip(), flush=True)


if __name__ == "__main__":
    main()

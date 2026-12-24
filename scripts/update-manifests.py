#!/usr/bin/env python3
"""Update FerKit package-manager manifests from a release SHA256SUMS.txt file.

Usage:
    python3 scripts/update-manifests.py --version 0.1.0 --checksums path/to/SHA256SUMS.txt [--dry-run]
"""

from __future__ import annotations

import argparse
import json
import pathlib
import re
import sys

REPO_URL = "https://github.com/AllureCurtain/ferkit"
SHA256_TOKEN_RE = r"(?:[0-9a-fA-F]{64}|REPLACE_WITH_SHA256_FROM_RELEASE_SHA256SUMS_TXT)"
SEMVER_RE = re.compile(r"^\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?(?:\+[0-9A-Za-z.-]+)?$")
CHECKSUM_LINE_RE = re.compile(r"^\s*([0-9a-fA-F]{64})\s+\*?(.+?)\s*$")


def parse_checksums(path: pathlib.Path) -> dict[str, str]:
    checksums: dict[str, str] = {}
    for lineno, line in enumerate(path.read_text(encoding="utf-8").splitlines(), start=1):
        stripped = line.strip()
        if not stripped or stripped.startswith("#"):
            continue
        match = CHECKSUM_LINE_RE.match(line)
        if not match:
            raise ValueError(f"{path}:{lineno}: invalid sha256sum line: {line!r}")
        digest = match.group(1).lower()
        filename = pathlib.PurePosixPath(match.group(2).replace("\\", "/")).name
        checksums[filename] = digest
    return checksums


def replace_once(text: str, pattern: str, replacement: str, label: str) -> str:
    updated, count = re.subn(pattern, replacement, text, count=1, flags=re.MULTILINE)
    if count != 1:
        raise ValueError(f"Expected 1 match for {label}, found {count}")
    return updated


def update_homebrew_formula(text: str, version: str, mac_sha: str, linux_sha: str) -> str:
    text = replace_once(
        text,
        r'^(\s*version\s+)"[^"]+"',
        rf'\g<1>"{version}"',
        "homebrew formula version",
    )
    text = replace_once(
        text,
        rf'(macos-universal\.tar\.gz"\n\s*sha256\s+"){SHA256_TOKEN_RE}(")',
        rf"\g<1>{mac_sha}\g<2>",
        "homebrew formula macOS sha256",
    )
    text = replace_once(
        text,
        rf'(linux-x64\.tar\.gz"\n\s*sha256\s+"){SHA256_TOKEN_RE}(")',
        rf"\g<1>{linux_sha}\g<2>",
        "homebrew formula Linux sha256",
    )
    return text


def update_homebrew_cask(text: str, version: str, dmg_sha: str) -> str:
    text = replace_once(
        text,
        r'^(\s*version\s+)"[^"]+"',
        rf'\g<1>"{version}"',
        "homebrew cask version",
    )
    text = replace_once(
        text,
        rf'^(\s*sha256\s+"){SHA256_TOKEN_RE}(")',
        rf"\g<1>{dmg_sha}\g<2>",
        "homebrew cask sha256",
    )
    return text


def update_scoop_manifest(text: str, version: str, zip_sha: str) -> str:
    data = json.loads(text)
    data["version"] = version
    arch64 = data["architecture"]["64bit"]
    arch64["url"] = f"{REPO_URL}/releases/download/v{version}/ferkit-{version}-windows-x64.zip"
    arch64["hash"] = zip_sha
    return json.dumps(data, indent=2) + "\n"


def update_winget_version(text: str, version: str) -> str:
    return replace_once(
        text,
        r"^(PackageVersion:\s*)\S+",
        rf"\g<1>{version}",
        "winget version manifest PackageVersion",
    )


def update_winget_installer(text: str, version: str, msi_sha: str) -> str:
    msi_url = f"{REPO_URL}/releases/download/v{version}/FerKit-{version}-windows-x64.msi"
    text = replace_once(
        text,
        r"^(PackageVersion:\s*)\S+",
        rf"\g<1>{version}",
        "winget installer PackageVersion",
    )
    text = replace_once(
        text,
        r"^(\s*InstallerUrl:\s*)\S+",
        rf"\g<1>{msi_url}",
        "winget installer InstallerUrl",
    )
    text = replace_once(
        text,
        rf"^(\s*InstallerSha256:\s*){SHA256_TOKEN_RE}",
        rf"\g<1>{msi_sha.upper()}",
        "winget installer InstallerSha256",
    )
    return text


def update_winget_locale(text: str, version: str) -> str:
    notes_url = f"{REPO_URL}/releases/tag/v{version}"
    text = replace_once(
        text,
        r"^(PackageVersion:\s*)\S+",
        rf"\g<1>{version}",
        "winget locale PackageVersion",
    )
    text = replace_once(
        text,
        r"^(ReleaseNotesUrl:\s*)\S+",
        rf"\g<1>{notes_url}",
        "winget locale ReleaseNotesUrl",
    )
    return text


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        description="Update Homebrew, Scoop, and Winget manifests from SHA256SUMS.txt."
    )
    parser.add_argument("--version", required=True, help="Release version (e.g. 0.1.0)")
    parser.add_argument(
        "--checksums",
        required=True,
        type=pathlib.Path,
        help="Path to release SHA256SUMS.txt",
    )
    parser.add_argument(
        "--dry-run",
        action="store_true",
        help="Print planned manifest updates without writing files",
    )
    parser.add_argument(
        "--root",
        type=pathlib.Path,
        default=pathlib.Path(__file__).resolve().parent.parent,
        help="Repository root containing packaging/ (defaults to repo root)",
    )
    args = parser.parse_args(argv)

    version = args.version.lstrip("v")
    if not SEMVER_RE.match(version):
        print(f"error: invalid version: {args.version!r}", file=sys.stderr)
        return 2

    if not args.checksums.is_file():
        print(f"error: checksums file not found: {args.checksums}", file=sys.stderr)
        return 2

    checksums = parse_checksums(args.checksums)
    required = {
        "macos_tar": f"ferkit-{version}-macos-universal.tar.gz",
        "linux_tar": f"ferkit-{version}-linux-x64.tar.gz",
        "macos_dmg": f"FerKit-{version}.dmg",
        "win_zip": f"ferkit-{version}-windows-x64.zip",
        "win_msi": f"FerKit-{version}-windows-x64.msi",
    }
    missing = [name for name in required.values() if name not in checksums]
    if missing:
        print(
            f"error: missing required artifacts in {args.checksums}: {', '.join(missing)}",
            file=sys.stderr,
        )
        return 1

    root: pathlib.Path = args.root
    updates: list[tuple[pathlib.Path, str, str]] = [
        (
            root / "packaging/homebrew/ferkit.rb",
            update_homebrew_formula(
                (root / "packaging/homebrew/ferkit.rb").read_text(encoding="utf-8"),
                version,
                checksums[required["macos_tar"]],
                checksums[required["linux_tar"]],
            ),
            f"version={version}, macOS={checksums[required['macos_tar']][:12]}..., Linux={checksums[required['linux_tar']][:12]}...",
        ),
        (
            root / "packaging/homebrew/ferkit-cask.rb",
            update_homebrew_cask(
                (root / "packaging/homebrew/ferkit-cask.rb").read_text(encoding="utf-8"),
                version,
                checksums[required["macos_dmg"]],
            ),
            f"version={version}, dmg={checksums[required['macos_dmg']][:12]}...",
        ),
        (
            root / "packaging/scoop/ferkit.json",
            update_scoop_manifest(
                (root / "packaging/scoop/ferkit.json").read_text(encoding="utf-8"),
                version,
                checksums[required["win_zip"]],
            ),
            f"version={version}, zip={checksums[required['win_zip']][:12]}...",
        ),
        (
            root / "packaging/winget/AllureCurtain.FerKit.yaml",
            update_winget_version(
                (root / "packaging/winget/AllureCurtain.FerKit.yaml").read_text(encoding="utf-8"),
                version,
            ),
            f"version={version}",
        ),
        (
            root / "packaging/winget/AllureCurtain.FerKit.installer.yaml",
            update_winget_installer(
                (root / "packaging/winget/AllureCurtain.FerKit.installer.yaml").read_text(
                    encoding="utf-8"
                ),
                version,
                checksums[required["win_msi"]],
            ),
            f"version={version}, msi={checksums[required['win_msi']][:12].upper()}...",
        ),
        (
            root / "packaging/winget/AllureCurtain.FerKit.locale.en-US.yaml",
            update_winget_locale(
                (root / "packaging/winget/AllureCurtain.FerKit.locale.en-US.yaml").read_text(
                    encoding="utf-8"
                ),
                version,
            ),
            f"version={version}",
        ),
    ]

    mode = "DRY-RUN" if args.dry_run else "UPDATED"
    for path, new_content, summary in updates:
        old_content = path.read_text(encoding="utf-8")
        changed = old_content != new_content
        rel = path.relative_to(root)
        status = f"{mode} (changed)" if changed else f"{mode} (unchanged)"
        print(f"[{status}] {rel}: {summary}")
        if not args.dry_run and changed:
            path.write_text(new_content.replace("\r\n", "\n"), encoding="utf-8", newline="\n")

    return 0


if __name__ == "__main__":
    raise SystemExit(main())

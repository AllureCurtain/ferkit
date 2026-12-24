# FerKit Release & Code-Signing Guide

This document explains how to dry-run, sign, tag, and publish cross-platform FerKit releases via [release.yml](../.github/workflows/release.yml) and sync downstream package-manager manifests under [packaging/](../packaging/).

## 1. Release Artifacts

Each run of `.github/workflows/release.yml` builds, verifies, and checksums 6 release artifacts plus `SHA256SUMS.txt`:

| Platform | Artifact | Verification in Workflow |
|---|---|---|
| macOS Universal (`arm64` + `x86_64`) | `FerKit-<ver>.dmg` | `hdiutil verify`, `codesign --verify --deep --strict`, `lipo -verify_arch` (`arm64` & `x86_64`), `verify-install.py` + `ferkit-gui --smoke-test` |
| macOS Universal CLI | `ferkit-<ver>-macos-universal.tar.gz` | `codesign --verify --strict` |
| Windows x64 Installer | `FerKit-<ver>-windows-x64.msi` | WiX v3 build, `0.0.0 -> <ver>` per-user upgrade, `verify-install.py` + `ferkit-gui.exe --smoke-test`, clean uninstall |
| Windows x64 Portable | `ferkit-<ver>-windows-x64.zip` | `verify-install.py --cli-only` |
| Linux x64 (`ubuntu-22.04`, glibc 2.35+) | `FerKit-<ver>-linux-x64.AppImage` | `--appimage-extract`, `xvfb-run` + `verify-install.py` + `ferkit-gui --smoke-test` |
| Linux x64 Portable | `ferkit-<ver>-linux-x64.tar.gz` | `verify-install.py --cli-only` |

The final `release` job verifies all 6 files against `SHA256SUMS.txt` and runs `scripts/update-manifests.py --dry-run` against the generated checksums to catch any filename or manifest-template drift before publishing.

## 2. Dry-Run Verification (Before Tagging)

Trigger a full non-publishing dry-run from `main`:

```bash
gh workflow run release.yml --ref main
```

A `workflow_dispatch` run builds and verifies all 6 artifacts, uploads `SHA256SUMS.txt` as the `release-checksums` artifact, and **does not** create a GitHub Release.

## 3. Optional Code Signing & Notarization Secrets

Code signing and notarization are opt-in via GitHub Actions repository secrets. When unset (for forks or pre-release dry-runs), macOS falls back to ad-hoc signing (`-`) and Windows skips Authenticode signing cleanly.

### macOS Apple Developer ID + Notarization

Configure these secrets under **Settings -> Secrets and variables -> Actions**:

| Secret | Required For | Description |
|---|---|---|
| `APPLE_DEVELOPER_CERT_P12` | Signing | Base64-encoded Developer ID Application `.p12` certificate (`base64 -i cert.p12 \| pbcopy`) |
| `APPLE_DEVELOPER_CERT_PASSWORD` | Signing | Export password for the `.p12` certificate |
| `APPLE_DEVELOPER_IDENTITY` | Signing | Exact identity name, e.g. `Developer ID Application: Your Name (TEAMID)` |
| `APPLE_ID` | Notarization | Apple ID email used with `xcrun notarytool` |
| `APPLE_TEAM_ID` | Notarization | 10-character Apple Developer Team ID |
| `APPLE_APP_PASSWORD` | Notarization | App-specific password generated at appleid.apple.com |

The workflow imports the certificate into a temporary keychain under `$RUNNER_TEMP`, signs `ferkit`, `ferkit-gui`, and `FerKit.app` with `--options runtime --timestamp`, submits and staples the DMG when notarization secrets are present, and deletes the temporary keychain in an `always()` cleanup step.

### Windows Authenticode Signing

| Secret | Required For | Description |
|---|---|---|
| `WINDOWS_CERT_PFX` | Signing | Base64-encoded code-signing `.pfx` certificate (`[Convert]::ToBase64String([IO.File]::ReadAllBytes('cert.pfx'))`) |
| `WINDOWS_CERT_PASSWORD` | Signing | Password for the `.pfx` certificate |
| `WINDOWS_TIMESTAMP_URL` | Optional | RFC 3161 timestamp authority URL (defaults to `http://timestamp.digicert.com`) |

When configured, `signtool.exe` signs `ferkit.exe` and `ferkit-gui.exe` before packaging the ZIP and MSI, and then signs `FerKit-<ver>-windows-x64.msi` before running the MSI install/upgrade/uninstall check. The temporary `.pfx` is removed in a `finally` block immediately after signing.

## 4. Cutting a Release Tag & Updating Package Managers

1. Ensure `Cargo.toml` (`[workspace.package].version`) and `CHANGELOG.md` are updated and `CI & Cross-Platform Build` is green on `main`.
2. Tag and push:
   ```bash
   git tag v0.1.0
   git push origin v0.1.0
   ```
3. Once the `Release` workflow publishes the GitHub Release and `SHA256SUMS.txt`, download `SHA256SUMS.txt` and sync Homebrew, Scoop, and Winget manifests in one command:
   ```bash
   gh release download v0.1.0 -p SHA256SUMS.txt -D /tmp
   python3 scripts/update-manifests.py --version 0.1.0 --checksums /tmp/SHA256SUMS.txt
   ```
4. Review `git diff packaging/`, commit the updated manifests, and submit/sync them to the Homebrew tap, Scoop bucket, and `microsoft/winget-pkgs`.

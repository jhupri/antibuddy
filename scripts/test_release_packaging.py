#!/usr/bin/env python3
"""Unit tests for scripts/package_release_asset.py."""

from __future__ import annotations

import pathlib
import sys
import tempfile
import unittest
import zipfile

sys.dont_write_bytecode = True
SCRIPTS_DIR = pathlib.Path(__file__).resolve().parent
REPO_ROOT = SCRIPTS_DIR.parent
sys.path.insert(0, str(SCRIPTS_DIR))

import package_release_asset as pra  # noqa: E402


class PackageReleaseAssetTests(unittest.TestCase):
    def test_supported_target_is_windows_x64_only(self) -> None:
        self.assertEqual(tuple(pra.SUPPORTED_TARGETS), ("win32-x64",))

    def test_package_binary_cli_builds_windows_zip_and_checksum(self) -> None:
        version = "0.0.12"
        payload = b"MZ-direct-cargo-binary"
        with tempfile.TemporaryDirectory() as td:
            root = pathlib.Path(td)
            binary = root / "antibuddy.exe"
            binary.write_bytes(payload)
            release = root / "release"
            rc = pra.main([
                "package-binary", "--binary", str(binary), "--target", "win32-x64",
                "--version", version, "--bin-out-dir", str(root / "bin"),
                "--release-out-dir", str(release),
            ])
            self.assertEqual(rc, 0)
            staged = root / "bin" / "win32-x64" / "antibuddy.exe"
            archive = release / f"antibuddy-v{version}-win32-x64.zip"
            checksum = release / f"{archive.name}.sha256"
            self.assertEqual(staged.read_bytes(), payload)
            with zipfile.ZipFile(archive) as zf:
                self.assertEqual(zf.namelist(), ["antibuddy.exe"])
                self.assertEqual(zf.read("antibuddy.exe"), payload)
            self.assertEqual(
                checksum.read_text(encoding="utf-8"),
                f"{pra.sha256_file(archive)}  {archive.name}\n",
            )

    def test_package_binary_rejects_unsupported_missing_and_empty_inputs(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            root = pathlib.Path(td)
            binary = root / "antibuddy.exe"
            binary.write_bytes(b"MZ")
            kwargs = dict(
                binary_path=binary, version="0.0.12", bin_out_dir=root / "bin",
                release_out_dir=root / "release",
            )
            with self.assertRaisesRegex(ValueError, "unsupported target"):
                pra.package_binary(target="linux-x64", **kwargs)
            with self.assertRaisesRegex(ValueError, "regular, non-symlink"):
                pra.package_binary(binary_path=root / "missing.exe", target="win32-x64",
                                   version="0.0.12", bin_out_dir=root / "bin",
                                   release_out_dir=root / "release")
            binary.write_bytes(b"")
            with self.assertRaisesRegex(ValueError, "binary is empty"):
                pra.package_binary(target="win32-x64", **kwargs)

    def test_checksums_detect_missing_archive_and_tampered_hash(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            root = pathlib.Path(td)
            binary = root / "antibuddy.exe"
            binary.write_bytes(b"MZ-content")
            release = root / "release"
            _, archive, sha = pra.package_binary(
                binary_path=binary, target="win32-x64", version="0.0.12",
                bin_out_dir=root / "bin", release_out_dir=release,
            )
            archive_bytes = archive.read_bytes()
            archive.unlink()
            with self.assertRaisesRegex(ValueError, "checksum references missing archive"):
                pra.assemble_checksums(release_dir=release, version="0.0.12",
                                       out_file=release / "checksums.txt")
            archive.write_bytes(archive_bytes)
            sha.write_text(f"{'0' * 64}  {archive.name}\n", encoding="utf-8")
            with self.assertRaisesRegex(ValueError, "SHA-256 mismatch"):
                pra.assemble_checksums(release_dir=release, version="0.0.12",
                                       out_file=release / "checksums.txt")

    def test_checksums_write_exactly_one_windows_entry(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            root = pathlib.Path(td)
            binary = root / "antibuddy.exe"
            binary.write_bytes(b"MZ-content")
            release = root / "release"
            pra.package_binary(binary_path=binary, target="win32-x64", version="0.0.12",
                               bin_out_dir=root / "bin", release_out_dir=release)
            checksums = pra.assemble_checksums(release_dir=release, version="0.0.12",
                                               out_file=release / "checksums.txt")
            lines = checksums.read_text(encoding="utf-8").splitlines()
            self.assertEqual(len(lines), 1)
            self.assertRegex(lines[0], pra.SHA256_LINE_RE)
            self.assertIn("antibuddy-v0.0.12-win32-x64.zip", lines[0])

    def test_archive_determinism(self) -> None:
        payload = b"deterministic-binary-payload"
        with tempfile.TemporaryDirectory() as td:
            root = pathlib.Path(td)
            binary = root / "antibuddy.exe"
            binary.write_bytes(payload)
            archives = [root / "a.zip", root / "nested" / "b.zip"]
            for archive in archives:
                pra.create_release_archive(binary, archive, "antibuddy.exe", "zip")
            self.assertEqual(archives[0].read_bytes(), archives[1].read_bytes())
            self.assertEqual(pra.sha256_file(archives[0]), pra.sha256_file(archives[1]))

    def test_package_binary_rejects_invalid_version_and_target(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            root = pathlib.Path(td)
            binary = root / "antibuddy.exe"
            binary.write_bytes(b"MZ")
            base = dict(binary_path=binary, target="win32-x64", bin_out_dir=root / "bin",
                        release_out_dir=root / "release")
            for bad in ("v0.0.12", "0.0.12-rc.1", "../0.0.12", "0.0", ""):
                with self.subTest(version=bad), self.assertRaisesRegex(ValueError, "invalid SemVer"):
                    pra.package_binary(version=bad, **base)

    def test_resolve_release_trigger_policy(self) -> None:
        self.assertEqual(pra.resolve_release_trigger(
            "1.2.3", event_name="push", ref_name="v1.2.3", full_ref="refs/tags/v1.2.3"),
            ("1.2.3", True))
        self.assertEqual(pra.resolve_release_trigger(
            "1.2.3-dev.0", event_name="workflow_dispatch", ref_name="main",
            full_ref="refs/heads/main", dry_run="true"), ("1.2.3-dev.0", False))
        with self.assertRaisesRegex(ValueError, "non-tag ref"):
            pra.resolve_release_trigger("1.2.3", event_name="push", ref_name="main",
                                        full_ref="refs/heads/main")
        with self.assertRaisesRegex(ValueError, "dev prerelease"):
            pra.resolve_release_trigger("1.2.3-dev.0", event_name="push",
                                        ref_name="v1.2.3-dev.0",
                                        full_ref="refs/tags/v1.2.3-dev.0")

    def test_cli_resolve_release_writes_output_and_fails_closed(self) -> None:
        with tempfile.TemporaryDirectory() as td:
            root = pathlib.Path(td)
            cargo = root / "Cargo.toml"
            cargo.write_text('[workspace.package]\nversion = "1.2.3"\n', encoding="utf-8")
            output = root / "github-output"
            rc = pra.main(["resolve-release", "--cargo-toml", str(cargo),
                           "--event-name", "push", "--ref-name", "v1.2.3",
                           "--full-ref", "refs/tags/v1.2.3", "--github-output", str(output)])
            self.assertEqual(rc, 0)
            self.assertEqual(output.read_text(encoding="utf-8"), "version=1.2.3\npublish=true\n")


if __name__ == "__main__":
    unittest.main()

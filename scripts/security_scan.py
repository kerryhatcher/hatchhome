"""Run security checks on publishable source and print secret locations only."""

import argparse
import json
import os
import shutil
import subprocess
import sys
from pathlib import Path
from tempfile import TemporaryDirectory


def snapshot(root: Path, destination: Path) -> None:
    names = subprocess.check_output(
        ["git", "ls-files", "--cached", "--others", "--exclude-standard", "--deduplicate", "-z"],
        cwd=root,
    )
    for name in names.split(b"\0"):
        if not name:
            continue
        relative = Path(os.fsdecode(name))
        source = root / relative
        if (
            not source.is_file()
            or source.is_symlink()
            or not source.resolve().is_relative_to(root)
        ):
            continue
        target = destination / relative
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(source, target)


def print_secret_location(finding: dict, source: str) -> None:
    data = finding.get("SourceMetadata", {}).get("Data", {})
    location = data.get("Git") or data.get("Filesystem") or {}
    report = {
        "source": source,
        "file": location.get("file", "(unknown)"),
        "line": location.get("line"),
        "detector": finding.get("DetectorName", "(unknown)"),
    }
    print(json.dumps(report))


def trufflehog(args: list[str], source: str, root: Path) -> bool:
    with subprocess.Popen(
        [
            "trufflehog", *args, "--json", "--no-verification",
            "--fail", "--fail-on-scan-errors", "--log-level=-1",
        ],
        cwd=root,
        stdout=subprocess.PIPE,
        text=True,
    ) as scan:
        findings = False
        invalid = False
        for line in scan.stdout:
            try:
                finding = json.loads(line)
            except json.JSONDecodeError:
                invalid = True
                continue
            print_secret_location(finding, source)
            findings = True
        result = scan.wait()
        if invalid or result not in (0, 183):
            print(f"TruffleHog could not complete the {source} scan (exit {result}).", file=sys.stderr)
            return False
        if findings or result == 183:
            print(f"TruffleHog found potential secrets in {source}.", file=sys.stderr)
            return False
    return True


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("check", choices=("all", "trivy", "secrets", "actions"))
    parser.add_argument("--base", default="", help="Limit the Git secret scan to commits after this base")
    args = parser.parse_args()
    root = Path(subprocess.check_output(
        ["git", "rev-parse", "--show-toplevel"], text=True
    ).strip()).resolve()
    checks = ("trivy", "secrets", "actions") if args.check == "all" else (args.check,)
    tools = {"trivy": "trivy", "secrets": "trufflehog", "actions": "actionlint"}
    missing = [tools[check] for check in checks if not shutil.which(tools[check])]
    if missing:
        parser.error(f"Install the required tools: {', '.join(missing)}")

    results = []
    with TemporaryDirectory(prefix="hatchhome-scan-") as work:
        directory = Path(work)
        if "trivy" in checks or "secrets" in checks:
            snapshot(root, directory)
        if "trivy" in checks:
            print("Scanning dependencies and configuration with Trivy", flush=True)
            results.append(subprocess.run([
                "trivy", "fs", "--scanners", "vuln,misconfig", "--severity", "HIGH,CRITICAL",
                "--exit-code", "1", "--no-progress", str(directory),
            ], cwd=directory).returncode == 0)
        if "secrets" in checks:
            print("Scanning working files and Git commits with TruffleHog", flush=True)
            results.append(trufflehog(["filesystem", str(directory)], "working files", root))
            history = ["git", root.as_uri(), "--branch", "HEAD"]
            if args.base:
                history.extend(("--since-commit", args.base))
            results.append(trufflehog(history, "Git history", root))
        if "actions" in checks:
            print("Linting GitHub Actions with actionlint", flush=True)
            results.append(subprocess.run(["actionlint", "-color"], cwd=root).returncode == 0)
    return 0 if all(results) else 1


if __name__ == "__main__":
    raise SystemExit(main())

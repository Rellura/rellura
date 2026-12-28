#!/usr/bin/env python3
"""Writes the licenses of every library that is built into Rellura.

third-party-licenses.py [output file]

Texts come from the source of each crate, as Cargo.lock pins it. A crate that ships
no text is listed with its license and the place of its source.
"""

import json
import re
import subprocess
import sys
from pathlib import Path

TARGET = "x86_64-unknown-linux-gnu"
TEXT = re.compile(r"(licen[sc]e|copying|copyright|notice|unlicense|ofl)", re.IGNORECASE)
ROOT = Path(__file__).resolve().parent.parent


def cargo(*arguments: str) -> str:
    command = ["cargo", *arguments, "--locked"]
    return subprocess.run(
        command, cwd=ROOT, check=True, stdout=subprocess.PIPE, text=True
    ).stdout


def built_in() -> set[tuple[str, str]]:
    """Name and version of what ends up in the program, without build tools."""
    tree = cargo(
        "tree", "-p", "player-ui", "-e", "normal", "--target", TARGET,
        "--prefix", "none", "--format", "{p}",
    )
    found = set()
    for line in tree.splitlines():
        name, version, *_ = line.split()
        found.add((name, version.removeprefix("v")))
    return found


def license_texts(folder: Path, named: str | None) -> list[Path]:
    paths = {path for path in folder.iterdir() if TEXT.match(path.name)}
    # Some crates keep all texts in one folder.
    files = {path for path in paths if path.is_file()}
    for sub in (path for path in paths if path.is_dir()):
        files.update(path for path in sub.rglob("*") if path.is_file())
    if named and (folder / named).is_file():
        files.add(folder / named)
    return sorted(files)


def main() -> None:
    wanted = built_in()
    metadata = json.loads(
        cargo("metadata", "--format-version", "1", "--filter-platform", TARGET)
    )
    packages = sorted(
        (
            package
            for package in metadata["packages"]
            # Without a source it is one of our own crates.
            if package["source"] and (package["name"], package["version"]) in wanted
        ),
        key=lambda package: (package["name"], package["version"]),
    )
    # Many crates carry the same text, so each is printed once.
    texts: dict[str, list[str]] = {}
    lines = [
        "Rellura is built with the libraries below. Rellura itself is licensed under",
        "GPL-3.0-or-later. The program contains Slint under GPL-3.0-only.",
        "The Inter font is under the SIL Open Font License. The Rust standard library is",
        "under MIT OR Apache-2.0, https://github.com/rust-lang/rust.",
        "",
    ]
    for package in packages:
        name = f"{package['name']} {package['version']}"
        folder = Path(package["manifest_path"]).parent
        files = license_texts(folder, package["license_file"])
        license_name = package["license"] or "see its text"
        origin = package["repository"] or f"https://crates.io/crates/{package['name']}"
        lines.append(f"{name}: {license_name}, {origin}")
        if not files:
            lines.append("    (its source holds no license text)")
        for file in files:
            text = file.read_text(encoding="utf-8", errors="replace").strip()
            texts.setdefault(text, []).append(f"{name}: {file.relative_to(folder)}")
    font = ROOT / "crates/ui/ui/fonts/OFL.txt"
    texts.setdefault(font.read_text(encoding="utf-8").strip(), []).append("Inter font")
    for text, users in texts.items():
        lines += ["", "=" * 78, *users, "-" * 78, "", text]
    result = "\n".join(lines) + "\n"
    if len(sys.argv) > 1:
        Path(sys.argv[1]).write_text(result, encoding="utf-8")
    else:
        sys.stdout.write(result)


if __name__ == "__main__":
    main()

#!/usr/bin/env python3
"""Writes the licenses of everything the app contains into one text file.

  scripts/licenses.py FILE

Needs cargo-about: cargo install --locked cargo-about --features cli
"""

import json
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TARGET = "aarch64-apple-darwin"
RULE = "-" * 80

INTRO = """Diff Viewer contains the software and assets below, under their own licenses.

The source code of every crate listed here is available at
https://crates.io/crates/<name>/<version>. This includes option-ext, which is
licensed under the Mozilla Public License 2.0.
"""

# Files in this repository.
OWN = [
    ("Icons from Lucide", "crates/dv-app/assets/LICENSE-LUCIDE"),
    ("File icons from Seti UI", "crates/dv-app/assets/icons/files/LICENSE-SETI"),
    ("Cascadia Code", "crates/dv-app/assets/fonts/LICENSE-CASCADIA-CODE"),
    ("Fira Code", "crates/dv-app/assets/fonts/LICENSE-FIRA-CODE"),
    ("JetBrains Mono", "crates/dv-app/assets/fonts/LICENSE-JETBRAINS-MONO"),
    ("Syntax highlighting colors from Primer", "crates/dv-app/assets/LICENSE-PRIMER"),
    ("TypeScript", "crates/dv-navigation/vendor/typescript-LICENSE.txt"),
    ("TypeScript: third-party notices", "crates/dv-navigation/vendor/typescript-ThirdPartyNoticeText.txt"),
]


def run(*args, cwd=ROOT):
    return subprocess.run(args, cwd=cwd, check=True, stdout=subprocess.PIPE, text=True).stdout


def section(title, text):
    return f"{RULE}\n{title}\n{RULE}\n\n{text.strip()}\n\n"


def linked():
    """The crates in the app, without this repository's: name, version and folder."""
    tree = run("cargo", "tree", "--locked", "-p", "dv-app", "-e", "normal", "--target", TARGET, "--prefix", "none", "-f", "{p}")
    names = {tuple(line.split()[:2]) for line in tree.splitlines() if line}
    packages = json.loads(run("cargo", "metadata", "--locked", "--format-version", "1"))["packages"]
    for p in sorted(packages, key=lambda p: (p["name"], p["version"])):
        if (p["name"], "v" + p["version"]) in names and p["publish"] != []:
            yield p["name"], p["version"], Path(p["manifest_path"]).parent


def notices():
    """Copyright notices beside the crates' licenses, and licenses of code inside them."""
    for name, version, folder in linked():
        for file in sorted(folder.rglob("*")):
            inside = file.relative_to(folder)
            if {"tests", "examples", "benches"} & set(inside.parts[:-1]) or "-tests" in inside.parts[0] or not file.is_file():
                continue
            notice = re.fullmatch(r"(NOTICE|COPYRIGHT)(\.(txt|md))?", file.name, re.I)
            nested = len(inside.parts) > 1 and re.fullmatch(r"(LICEN[CS]E|COPYING)([-.](?!rs$|svg$).*)?", file.name, re.I)
            if notice or nested:
                yield section(f"{name} {version}: {inside}", file.read_text(errors="replace"))


def rust():
    home = Path(run("rustc", "--print", "sysroot").strip())
    for folder in [home, home / "share/doc/rust"]:
        if (folder / "LICENSE-MIT").is_file():
            return section("The Rust standard library", (folder / "LICENSE-MIT").read_text())
    sys.exit(f"no license of the Rust standard library in {home}")


def main():
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    crates = run(
        "cargo", "about", "generate", "--locked", "-c", str(ROOT / "scripts/licenses/about.toml"),
        str(ROOT / "scripts/licenses/crates.hbs"), cwd=ROOT / "crates/dv-app",
    )
    for name, version, _ in linked():
        if f"\n  {name} {version} (" not in crates:
            sys.exit(f"no license for {name} {version}")
    parts = [INTRO + "\n"]
    parts += [section(title, (ROOT / file).read_text()) for title, file in OWN]
    parts += [rust(), run("cargo", "run", "--quiet", "--locked", "-p", "dv-core", "--example", "syntax_licenses"), crates]
    parts += notices()
    Path(sys.argv[1]).write_text("".join(parts))


main()

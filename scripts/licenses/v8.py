#!/usr/bin/env python3
"""Collects the licenses of V8 and of what its library contains into v8.txt, beside this script.

  scripts/licenses/v8.py

The crate leaves them out, so they come from the repositories that the library is built from, for the
version in Cargo.lock. The crates that it uses are not among them: scripts/licenses.py has those.
"""

import re
import subprocess
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
RULE = "-" * 80
SOURCE = "https://github.com/denoland/rusty_v8.git"
# What isn't in the library: it builds or tests it, or is Chromium's allocator, which is left out.
NOT_IN_IT = {"build", "buildtools", "third_party/jinja2", "third_party/markupsafe", "third_party/partition_alloc", "third_party/rust", "tools/clang", "tools/win"}
UNUSED = re.compile(r"(^|/)(tests?|testing|tools|benchmarks?|docs|examples|samples|scripts|fuzz(ing|test)?|subproject|googletest|jsoncpp|colorama|valgrind|vtune)(/|$)")
LICENSE = re.compile(r"(LICEN[CS]E|COPYING|NOTICE)([-.].*)?(?<!\.cc)(?<!\.h)(?<!\.html)", re.I)


class Repository:
    """One commit of a repository, without the files that aren't asked for."""

    def __init__(self, url, commit, folder):
        self.folder = folder
        folder.mkdir(parents=True)
        self.git("init", "--quiet")
        self.git("remote", "add", "origin", url)
        self.git("fetch", "--quiet", "--depth", "1", "--filter=blob:none", "origin", commit)
        self.files = [line.split(None, 3) for line in self.git("ls-tree", "-r", "FETCH_HEAD").splitlines()]

    def git(self, *args):
        return subprocess.run(["git", *args], cwd=self.folder, check=True, stdout=subprocess.PIPE).stdout.decode(errors="replace")

    def read(self, path):
        return self.git("show", f"FETCH_HEAD:{path}")

    def licenses(self):
        for _, kind, _, path in self.files:
            if kind == "blob" and LICENSE.fullmatch(path.rpartition("/")[2]) and not UNUSED.search(path):
                yield path, self.read(path).strip()


def main():
    lock = (HERE.parent.parent / "Cargo.lock").read_text()
    version = re.search(r'^name = "v8"\nversion = "(.*)"$', lock, re.M)[1]
    with tempfile.TemporaryDirectory() as temporary:
        library = Repository(SOURCE, f"refs/tags/v{version}", Path(temporary) / "library")
        urls = dict(re.findall(r"path = (\S+)\n\s*url = (\S+)", library.read(".gitmodules")))
        commits = {path: commit for _, kind, commit, path in library.files if kind == "commit"}
        # One text can be that of several parts.
        places = {}
        for path, commit in commits.items():
            if path in NOT_IN_IT:
                continue
            name = path.removeprefix("third_party/").removesuffix("/src")
            found = 0
            for file, text in Repository(urls[path], commit, Path(temporary) / name).licenses():
                places.setdefault(text, []).append(f"{name}: {file}")
                found += 1
            print(f"{found:3} {name}")
            if not found:
                raise SystemExit(f"no license in {urls[path]}")
    parts = [f"V8 {version}, with the licenses of what it contains\n\n"]
    parts += [f"{RULE}\n" + "\n".join(names) + f"\n{RULE}\n\n{text}\n\n" for text, names in places.items()]
    (HERE / "v8.txt").write_text("".join(parts))


main()

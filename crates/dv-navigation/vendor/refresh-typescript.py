#!/usr/bin/env python3
"""Refresh the exact npm artifacts embedded by the TypeScript provider."""

import base64
import gzip
import hashlib
import io
import json
from pathlib import Path
import tarfile
from urllib.request import urlopen


VERSION = "6.0.3"
INTEGRITY = (
    "y2TvuxSZPDyQakkFRPZHKFm+KKVqIisdg9/CZwm9ftvKXLP8NRWj38/ODjNbr43Sso"
    "XqNuAisEf1GdCxqWcdBw=="
)
VENDOR = Path(__file__).resolve().parent


def main():
    url = f"https://registry.npmjs.org/typescript/-/typescript-{VERSION}.tgz"
    with urlopen(url, timeout=60) as response:
        archive = response.read()
    if base64.b64encode(hashlib.sha512(archive).digest()).decode() != INTEGRITY:
        raise SystemExit("TypeScript archive did not match the pinned npm integrity")

    with tarfile.open(fileobj=io.BytesIO(archive), mode="r:gz") as package:
        def contents(name):
            with package.extractfile(f"package/{name}") as source:
                return source.read()

        manifest = json.loads(contents("package.json"))
        if manifest["name"] != "typescript" or manifest["version"] != VERSION:
            raise SystemExit("Unexpected TypeScript package metadata")
        libraries = {}
        for member in sorted(package.getmembers(), key=lambda entry: entry.name):
            path = Path(member.name)
            if path.parent.as_posix() == "package/lib" and path.name.startswith("lib") and path.name.endswith(".d.ts"):
                libraries[path.name] = contents(f"lib/{path.name}").decode("utf-8-sig")
        if "lib.d.ts" not in libraries:
            raise SystemExit("The TypeScript package contains no standard library")

        artifacts = {
            "typescript.js.gz": contents("lib/typescript.js"),
            "typescript-libs.json.gz": json.dumps(
                libraries, ensure_ascii=False, separators=(",", ":"), sort_keys=True
            ).encode("utf-8"),
        }
        for name, data in artifacts.items():
            with (VENDOR / name).open("wb") as target, gzip.GzipFile(
                filename="", fileobj=target, mode="wb", compresslevel=9, mtime=0
            ) as compressed:
                compressed.write(data)
        for name in ("LICENSE.txt", "ThirdPartyNoticeText.txt"):
            (VENDOR / f"typescript-{name}").write_bytes(contents(name))


if __name__ == "__main__":
    main()

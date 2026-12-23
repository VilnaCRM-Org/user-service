#!/usr/bin/env python3
"""Fail when .qlty/qlty.toml, which `make validate-invariants` does not read, names another Rust than rust-toolchain.toml.

Usage: check-toolchain-copies.py [<root>]      Exit status: 0 the two are equal, 1 they differ or one is missing.
"""
import pathlib
import sys
import tomllib


def versions(root):
    with (root / "rust-toolchain.toml").open("rb") as file:
        pinned = tomllib.load(file)["toolchain"]["channel"]
    with (root / ".qlty/qlty.toml").open("rb") as file:
        copy = tomllib.load(file).get("runtimes", {}).get("enabled", {}).get("rust")
    return pinned, copy


def main(argv):
    pinned, copy = versions(pathlib.Path(argv[0] if argv else "."))
    if pinned != copy:
        print(f"check-toolchain-copies: rust-toolchain.toml pins {pinned}, .qlty/qlty.toml enables {copy}; "
              "change them together", file=sys.stderr)
        return 1
    print(f"check-toolchain-copies: Qlty uses the pinned toolchain {pinned}")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))

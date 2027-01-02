#!/usr/bin/env python3
"""Writes the licenses and notices of the Rust code and the fonts of the program (from Wasabi).

    packaging/notices.py [--target TRIPLE] FOLDER

Started by the packaging scripts of each system. It writes in FOLDER:

- RustCrates.txt: the crates linked for this target (by default: this machine) and their texts;
- RustStandardLibrary.html: the notices of the standard library, provided with Rust;
- the license of each font of assets/fonts.

It fails when the texts it finds do not cover the license declared by a crate: look for them where
the crate is developed, then add them to packaging/notices/ and to SUPPLEMENTS.
It needs cargo and Python 3.9 (that of the container), nothing else.
"""

import argparse
import html
import json
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TEXTS = ROOT / "packaging" / "notices"

# From the same author as power-llama: no notice to give.
OWN = "https://github.com/power-llama/"

# Crates published without their license: start of their repository -> folder of TEXTS, whose
# files come from that repository.
SUPPLEMENTS = {
    "https://github.com/AccessKit/accesskit": "accesskit",
    "https://github.com/DoumanAsh/clipboard-win": "clipboard-win",
    # Their repositories have none either: the text of the MIT license, that they declare, with their
    # author.
    "http://github.com/SSheldon/rust-block": "block",
    "http://github.com/SSheldon/rust-dispatch": "dispatch",
    "https://github.com/emilk/egui": "egui",
    "https://github.com/madsmtm/objc2": "objc2",
    "https://github.com/aclysma/profiling": "profiling",
    "https://github.com/SSheldon/malloc_buf": "malloc_buf",
    "https://github.com/pdeljanov/Symphonia": "symphonia",
    "https://github.com/bytecodealliance/wasmtime": "wasmtime",
    # They leave the choice between the MIT license and this one, whose text is always the same.
    "https://github.com/projectfluent/fluent-langneg-rs": "apache-2.0",
    "https://github.com/rustaudio/sample": "apache-2.0",
    "https://github.com/Serial-ATA/lofty-rs": "apache-2.0",
    "https://github.com/zbraniecki/pluralrules": "apache-2.0",
}

# Files to add that their name does not reveal: in the crate, or in TEXTS.
EXTRAS = {
    "epaint_default_fonts": [
        (TEXTS, "epaint_default_fonts/COPYRIGHT"),
        (None, "fonts/Hack-Regular.txt"),
        (None, "fonts/UFL.txt"),
    ],
    # From the repository of wasmtime, which they do not name.
    "cranelift-assembler-x64": [(TEXTS, "wasmtime/LICENSE")],
    "wasmtime-internal-core": [(TEXTS, "wasmtime/LICENSE")],
    # The only protocol of this crate that winit uses. It is under the LGPL, unlike the crate.
    "wayland-protocols-plasma": [(None, "plasma-wayland-protocols/src/protocols/blur.xml")],
}

# Crates of the standard library for other systems, without a license file.
FOREIGN_CRATES = ("fortanix-sgx-abi-", "r-efi-", "vex-sdk-", "wasip1-")

LICENCE_FILE = re.compile(r"(un)?licen[cs]e|copying|copyright|notice|ofl\.txt|.*-license\.txt", re.I)
# Not in the program.
SKIPPED_FOLDERS = {"assets", "benches", "examples", "tests"}

# What proves that a file has the text of a license, and not only its name.
PROOFS = {
    "0BSD": "Permission to use, copy, modify, and/or distribute this software for any purpose",
    "Apache-2.0": "TERMS AND CONDITIONS FOR USE, REPRODUCTION, AND DISTRIBUTION",
    "Apache-2.0 WITH LLVM-exception": "LLVM Exceptions to the Apache 2.0 License",
    "BSD-2-Clause": "Redistributions in binary form must reproduce the above copyright notice",
    "BSD-3-Clause": "endorse or promote products derived from this software",
    "BSL-1.0": "Boost Software License - Version 1.0",
    "CC0-1.0": "CC0 1.0 Universal",
    "CDLA-Permissive-2.0": "Community Data License Agreement - Permissive - Version 2.0",
    "ISC": "the above copyright notice and this permission notice appear in all copies",
    "MIT": "Permission is hereby granted, free of charge, to any person obtaining a copy",
    "MIT-0": "Permission is hereby granted, free of charge, to any person obtaining a copy",
    "MPL-2.0": "Mozilla Public License Version 2.0",
    "OFL-1.1": "SIL OPEN FONT LICENSE Version 1.1",
    "Ubuntu-font-1.0": "UBUNTU FONT LICENCE Version 1.0",
    "Unicode-3.0": "UNICODE LICENSE V3",
    "Unlicense": "This is free and unencumbered software released into the public domain",
    "Zlib": "This software is provided 'as-is', without any express or implied warranty",
}


def run(*command):
    result = subprocess.run(command, cwd=ROOT, stdout=subprocess.PIPE, encoding="utf-8")
    if result.returncode != 0:
        sys.exit(f"Failed: {' '.join(command)}")
    return result.stdout


def linked_crates(target):
    """The packages of other authors linked to the program, sorted."""
    tree = run("cargo", "tree", "--locked", "--target", target,
               "-e", "normal,no-proc-macro", "--prefix", "none", "--format", "{p}")
    linked = {tuple(line.split()[:2]) for line in tree.splitlines() if line.strip()}
    metadata = json.loads(run("cargo", "metadata", "--locked", "--format-version", "1",
                              "--filter-platform", target))
    crates = [package for package in metadata["packages"]
              if (package["name"], f"v{package['version']}") in linked]
    if len(crates) != len(linked):
        sys.exit(f"cargo tree gives {len(linked)} crates, cargo metadata knows {len(crates)} of them.")
    members = set(metadata["workspace_members"])
    return sorted((c for c in crates if c["id"] not in members and OWN not in (c["source"] or "")),
                  key=lambda c: (c["name"], c["version"]))


def licence_files(crate):
    """(name to show, path) of the texts of a crate."""
    folder = Path(crate["manifest_path"]).parent
    found = set()
    if crate["license_file"]:
        found.add(folder / crate["license_file"])
    for path in folder.rglob("*"):
        inside = path.relative_to(folder)
        if (LICENCE_FILE.match(path.name) and path.suffix != ".rs" and path.is_file()
                and inside.parts[0] not in SKIPPED_FOLDERS):
            found.add(path)
    at_top = any(path.parent == folder for path in found)
    files = sorted((path.relative_to(folder).as_posix(), path) for path in found)
    if not at_top:
        for repository, name in SUPPLEMENTS.items():
            if (crate["repository"] or "").startswith(repository):
                files += [(path.name, path) for path in sorted((TEXTS / name).iterdir())]
    for base, name in EXTRAS.get(crate["name"], []):
        files.append((name, (base or folder) / name))
    return files


def flat(text):
    """The text without what varies between copies: line ends, spaces, comments, quotes."""
    text = re.sub(r"[“”‘’`\"]", "'", text)
    return " ".join(re.sub(r"[#*]|//", " ", text).split())


def is_covered(expression, texts):
    """Do `texts` (flat, in lower case) have the licenses that an SPDX expression demands?"""
    tokens = re.findall(r"[()]|[^\s()]+", expression.replace("/", " OR "))

    def any_of():
        covered = all_of()
        while tokens and tokens[0] == "OR":
            tokens.pop(0)
            covered = all_of() or covered
        return covered

    def all_of():
        covered = one()
        while tokens and tokens[0] == "AND":
            tokens.pop(0)
            covered = one() and covered
        return covered

    def one():
        token = tokens.pop(0)
        if token == "(":
            covered = any_of()
            tokens.pop(0)
            return covered
        if tokens and tokens[0] == "WITH":
            token = f"{token} WITH {tokens[1]}"
            del tokens[:2]
        proof = PROOFS.get(token)
        return proof is not None and any(flat(proof).lower() in text for text in texts)

    covered = any_of()
    return covered and not tokens


def notices(crates, target):
    """The content of RustCrates.txt."""
    numbers = {}  # flat text -> number
    texts = []  # (text, crates that use it)
    summary = []
    missing = []
    for crate in crates:
        label = f"{crate['name']} {crate['version']}"
        licence = crate["license"]
        used = {}
        for name, path in licence_files(crate):
            text = path.read_text(encoding="utf-8", errors="replace").strip()
            key = flat(text)
            # Of a choice of licenses, never the GPL: is_covered checks that there is another one.
            if not key or key.startswith("GNU GENERAL PUBLIC LICENSE"):
                continue
            if key not in numbers:
                numbers[key] = len(texts) + 1
                texts.append((text, []))
            number = numbers[key]
            if number not in used:
                used[number] = name
                texts[number - 1][1].append(f"{label} ({name})")
        if not licence or not is_covered(licence, [key.lower() for key, n in numbers.items() if n in used]):
            missing.append(f"  {label}: {licence or 'no declared license'}, {crate['repository']}, "
                           f"found: {', '.join(used.values()) or 'nothing'}")
            continue
        source = crate["repository"] or f"https://crates.io/crates/{crate['name']}"
        summary.append(f"{label}\n    {licence}\n    {source}\n"
                       f"    Texts: {', '.join(str(number) for number in sorted(used))}\n")
    if missing:
        sys.exit("Crates without the text of their license (see packaging/notices.py):\n" + "\n".join(missing))

    line = "=" * 80
    parts = [
        f"power-llama contains the {len(summary)} Rust crates below ({target}), fonts included.\n"
        "Each is followed by its license and the numbers of its texts, given after the list.\n"
        "\"OR\" leaves the choice of the license. Sources are at the given addresses.\n",
        "\n".join(summary),
    ]
    for number, (text, users) in enumerate(texts, 1):
        parts.append(f"{line}\nText {number}, for:\n" + "\n".join(f"  {user}" for user in users)
                     + f"\n{line}\n\n{text}\n")
    return "\n".join(parts)


def standard_library_notices():
    """The content of RustStandardLibrary.html."""
    sysroot = Path(run("rustc", "--print", "sysroot").strip())
    page = sysroot / "share/doc/rust/COPYRIGHT-library.html"
    if not page.is_file():
        sys.exit(f"Notices of the Rust standard library not found: {page}")
    text = page.read_text(encoding="utf-8")
    if "https://crates.io/crates/" in text:
        return text
    # The Rust of distributions: its page omits the crates of the standard library, provided
    # with its sources.
    vendor = sysroot / "lib/rustlib/src/rust/library/vendor"
    crates = sorted(path for path in vendor.glob("*") if path.is_dir())
    if not crates:
        sys.exit(f"No crate in the notices of the standard library, nor in {vendor}: install rust-src.")
    parts = []
    for crate in crates:
        files = sorted(path for path in crate.iterdir() if LICENCE_FILE.match(path.name))
        if not files and not crate.name.startswith(FOREIGN_CRATES):
            sys.exit(f"Crate of the standard library without its license: {crate}")
        if files:
            parts.append(f"<h3>{html.escape(crate.name)}</h3>")
        for path in files:
            content = html.escape(path.read_text(encoding="utf-8", errors="replace"))
            parts.append(f"<p><b>{html.escape(path.name)}</b></p>\n<pre>\n{content}</pre>")
    if text.count("</body>") != 1:
        sys.exit(f"Unexpected content: {page}")
    return text.replace("</body>", "\n".join(parts) + "\n</body>")


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--target", help="triple of the target (by default: this machine)")
    parser.add_argument("folder", type=Path)
    arguments = parser.parse_args()
    target = arguments.target or re.search(r"^host: (.+)$", run("rustc", "-vV"), re.M).group(1)

    text = notices(linked_crates(target), target)
    standard_library = standard_library_notices()
    arguments.folder.mkdir(parents=True, exist_ok=True)
    (arguments.folder / "RustCrates.txt").write_bytes(text.encode("utf-8"))
    (arguments.folder / "RustStandardLibrary.html").write_bytes(standard_library.encode("utf-8"))
    for font in sorted((ROOT / "assets" / "fonts").glob("*.ttf")):
        licence = font.with_name(f"{font.stem}-OFL.txt")
        if not licence.is_file():
            sys.exit(f"Font without its license: {font}")
        (arguments.folder / licence.name).write_bytes(licence.read_bytes())


if __name__ == "__main__":
    main()

"""Collect the locked Windows runtime graph and its notices without a web service."""
from collections import defaultdict
import json
from pathlib import Path
import re
import subprocess
import sys

TARGET = "x86_64-pc-windows-msvc"
ROOT = Path(__file__).resolve().parents[1]

# These crates ship an MIT declaration without the text in the .crate.
# Upstream copyright lines were checked against the Cargo VCS revisions.
# For convert_case and seahash, credit their published Cargo authors.
MIT = {
    "blade-graphics 0.7.1": "Copyright (c) 2022 Dzmitry Malyshau",
    "blade-util 0.3.0": "Copyright (c) 2022 Dzmitry Malyshau",
    "blake2s_simd 1.0.5": "Copyright (c) 2018 Jack O'Connor",
    "convert_case 0.4.0": "Authors: David Purdum",
    "rust-i18n-support 3.1.5": "Copyright (c) 2021 Longbridge",
    "seahash 4.1.0": "Authors: ticki, Tom Almeida",
    "taffy 0.9.0": ("Copyright retained by the original authors. Forked from "
                    "https://github.com/vislyhq/stretch, copyright 2018 Visly Inc."),
    "tree-sitter 0.25.10": "Copyright (c) 2018-2024 Max Brunsfeld",
    "tree-sitter-json 0.24.8": "Copyright (c) 2014 Max Brunsfeld",
}


def read(path):
    return path.read_text(encoding="utf-8-sig").strip()


def cargo(*args):
    return subprocess.check_output(["cargo", *args, "--locked"], cwd=ROOT, encoding="utf-8")


def collect():
    packages = json.loads(cargo("metadata", "--format-version", "1",
                                "--filter-platform", TARGET))["packages"]
    tree = cargo("tree", "--prefix", "none", "--target", TARGET, "-p", "anova-app",
                 "--edges", "normal")
    # Only include third-party runtime crates, excluding local paths and proc macros.
    runtime = {line.removesuffix(" (*)").replace(" v", " ", 1)
               for line in tree.splitlines() if " (" not in line.removesuffix(" (*)")}
    sources = {p["name"] + " " + p["version"]: p for p in packages if p["source"]}
    if not runtime or not runtime.issubset(sources):
        raise ValueError(f"Unresolved runtime graph: {runtime - sources.keys()}")
    mit = read(Path(sources["rust-i18n 3.1.5"]["manifest_path"]).with_name("LICENSE"))
    mit = mit[mit.index("Permission is hereby granted"):]
    notices = defaultdict(list)
    summary = ["AnovaFiles Windows runtime notices", "",
               "SQLite is bundled. https://www.sqlite.org/copyright.html",
               "The unrar-rs decoder has additional restrictions. See unrar-rs.txt.",
               "Rust standard library notices are in COPYRIGHT-library.html.", ""]
    for key in sorted(runtime):
        package = sources[key]
        folder = Path(package["manifest_path"]).parent
        license_id = package["license"]
        if package["name"] == "unrar-rs":
            if read(folder / "LICENSE") != read(ROOT / "docs/licenses/unrar-rs.txt"):
                raise ValueError("Review the changed unrar-rs license")
            license_id = "see unrar-rs.txt"
        if not license_id:
            raise ValueError(f"Review the license of {key}")
        summary.append(f"{key} | {license_id} | {package['repository'] or ''}")
        texts = [read(p) for p in sorted(folder.iterdir()) if p.is_file() and
                 re.match(r"^(unlicen[cs]e|licen[cs]e|copying|notice|copyright)", p.name, re.I)]
        if package["name"] == "crc-turbo":
            combine = read(folder / "src/combine.rs")
            texts.append(combine[combine.index("/* crccomb.c"):combine.index("use crate::")])
        if not texts:
            if key in MIT:
                texts.append(MIT[key] + "\n\n" + mit)
            elif "Apache-2.0" in license_id and "AND" not in license_id:
                texts.append(read(ROOT / "LICENSE"))
            elif license_id == "CC0-1.0":
                texts.append(read(Path(sources["notify 7.0.0"]["manifest_path"])
                                  .with_name("LICENSE-CC0")))
            else:
                raise ValueError(f"Missing license text for {key}")
        for text in texts:
            notices[text].append(key)
    for text, names in notices.items():
        summary.extend(["", "-" * 72, ", ".join(names), "", text])
    print(f"Collected {len(notices)} notices for {len(runtime)} Rust dependencies")
    return "\n".join(summary) + "\n"


if __name__ == "__main__":
    Path(sys.argv[1]).write_text(collect(), encoding="utf-8", newline="\n")

"""Collect license texts shipped in the locked macOS crates."""
import json
from pathlib import Path
import subprocess

packages = {}
for arch in ("aarch64",):
    data = subprocess.check_output([
        "cargo", "metadata", "--locked", "--offline", "--format-version", "1",
        "--filter-platform", arch + "-apple-darwin",
    ])
    for package in json.loads(data)["packages"]:
        packages[package["id"]] = package

texts = {}
for package in sorted(packages.values(), key=lambda p: p["name"]):
    if not package["source"]:
        continue
    name = package["name"] + " " + package["version"]
    print(name, package["license"], package["repository"] or "")
    root = Path(package["manifest_path"]).parent
    for path in sorted(root.rglob("*")):
        if not path.is_file():
            continue
        if path.name.lower().startswith(("license", "licence", "copying", "notice")) or (
            path.parent.name == "fonts" and path.suffix == ".txt"
        ):
            content = path.read_text(errors="replace").strip()
            if content:
                texts.setdefault(content, []).append(name)
for content, names in texts.items():
    print("\n", ", ".join(names), "\n", content, sep="\n")

#!/usr/bin/env python3
"""Validate and pack every mod under `mods/<id>/` into a standard Sunrise/Starling `.smod` package."""

from __future__ import annotations

import argparse
import json
import pathlib
import sys
import tomllib
import zipfile

ROOT = pathlib.Path(__file__).resolve().parent.parent
MODS_DIR = ROOT / "mods"
INCLUDE_FILES = ("sunrise-mod.toml", "Cargo.toml", "Cargo.lock", "pack.png", "LICENSE")
INCLUDE_DIRS = ("src", "assets", "data")


def validate_mod(mod_dir: pathlib.Path) -> tuple[str, str]:
    manifest_path = mod_dir / "sunrise-mod.toml"
    if not manifest_path.is_file():
        raise ValueError(f"{mod_dir}: missing sunrise-mod.toml")
    manifest = tomllib.loads(manifest_path.read_text(encoding="utf-8"))
    mod_id = manifest.get("id")
    version = manifest.get("version")
    if not mod_id or not version:
        raise ValueError(f"{manifest_path}: id and version are required")
    if manifest.get("builtin"):
        raise ValueError(f"{manifest_path}: standalone .smod must not set builtin = true")
    native = manifest.get("native")
    if isinstance(native, dict):
        for req in ("game", "sunrise"):
            if not native.get(req):
                raise ValueError(f"{manifest_path}: [native] requires '{req}'")
    for json_file in sorted(mod_dir.rglob("*.json")):
        json.loads(json_file.read_text(encoding="utf-8"))
    return str(mod_id), str(version)


def pack_mod(mod_dir: pathlib.Path, out_dir: pathlib.Path) -> pathlib.Path:
    mod_id, version = validate_mod(mod_dir)
    out_dir.mkdir(parents=True, exist_ok=True)
    archive = out_dir / f"{mod_id}-{version}.smod"
    with zipfile.ZipFile(archive, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as zf:
        for fname in INCLUDE_FILES:
            fpath = mod_dir / fname
            if fpath.is_file():
                zf.write(fpath, fname)
        for dname in INCLUDE_DIRS:
            dpath = mod_dir / dname
            if not dpath.is_dir():
                continue
            for file in sorted(p for p in dpath.rglob("*") if p.is_file()):
                if "__pycache__" in file.parts or file.name.startswith("."):
                    continue
                zf.write(file, file.relative_to(mod_dir).as_posix())
    return archive


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out", default=str(ROOT / "dist"), help="Output directory for .smod files")
    parser.add_argument("mods", nargs="*", help="Specific mod folder names (default: all under mods/)")
    args = parser.parse_args()

    out_dir = pathlib.Path(args.out)
    targets = (
        [MODS_DIR / name for name in args.mods]
        if args.mods
        else sorted(p for p in MODS_DIR.iterdir() if p.is_dir() and not p.name.startswith("."))
    )
    if not targets:
        print("No mods found under mods/", file=sys.stderr)
        return 1
    for mod_dir in targets:
        archive = pack_mod(mod_dir, out_dir)
        print(f"Packed {archive} ({archive.stat().st_size} bytes)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())

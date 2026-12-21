#!/usr/bin/env python3
"""Writes the licence texts of every crate built into Halyard to the file named by argv[1]."""
import json, subprocess, sys
from pathlib import Path

host = next(l.split()[1] for l in subprocess.check_output(["rustc", "-vV"], text=True).splitlines() if l.startswith("host:"))
meta = json.loads(subprocess.check_output(["cargo", "metadata", "--format-version=1", "--locked", "--filter-platform", host], encoding="utf-8"))
texts = {}
for p in sorted(meta["packages"], key=lambda p: (p["name"], p["version"])):
    if p["name"].startswith("halyard"):
        continue
    name, here = f'{p["name"]} {p["version"]} ({p["license"] or "see its files"})', Path(p["manifest_path"]).parent
    # A crate in a workspace may keep its licence at the top of the repository.
    for folder in (here, here.parent, here.parent.parent):
        found = [f for f in sorted(folder.iterdir()) if f.is_file() and f.name.upper().startswith(("LICENSE", "LICENCE", "COPYING", "NOTICE", "THIRD_PARTY_NOTICES"))]
        if found or p["source"] is None or p["source"].startswith("registry"):
            break
    # Fonts and other data inside Rune's crates carry their own.
    if (p["source"] or "").startswith("git"):
        found += [f for f in sorted(here.rglob("*")) if f.is_file() and f.parent != here and any(w in f.name.upper() for w in ("OFL", "LICENSE", "FONT_NOTICE"))]
    if not found:
        texts.setdefault("(The crate ships no licence file.)", []).append(name)
    for f in found:
        texts.setdefault(f.read_text(encoding="utf-8", errors="replace").strip(), []).append(name)
with open(sys.argv[1], "w", encoding="utf-8") as out:
    out.write("Halyard is built with the software below. Each text applies to the crates named above it.\n")
    for text, names in sorted(texts.items(), key=lambda t: t[1][0]):
        out.write("\n" + "=" * 78 + "\n" + "\n".join(dict.fromkeys(names)) + "\n" + "-" * 78 + "\n" + text + "\n")
print(f"{len(meta['packages'])} crates, {len(texts)} texts")

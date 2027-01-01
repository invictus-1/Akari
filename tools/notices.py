"""Collect the licence texts of everything built into Akari.

python tools/notices.py          writes licenses/THIRD-PARTY.txt
python tools/notices.py --check  says whether it is up to date
"""
import json
import subprocess
import sys
from pathlib import Path

TARGET = "x86_64-pc-windows-msvc"
OUT = Path("licenses/THIRD-PARTY.txt")
# Packages that come without their licence file: the text from their project's page, in licenses/crates.
ELSEWHERE = {"accesskit": "accesskit", "clipboard-win": "clipboard-win", "lyon": "lyon", "rspolib": "rspolib", "taffy": "taffy"}


def packages():
    """What is really linked for this target, without build tools."""
    def cargo(*args):
        return subprocess.run(["cargo", *args, "--offline", "--locked"], check=True, capture_output=True).stdout.decode()
    tree = cargo("tree", "-e", "normal", "--target", TARGET, "--prefix", "none", "--format", "{p}")
    linked = {tuple(l.split()[:2]) for l in tree.splitlines() if l.strip()}
    return sorted((p for p in json.loads(cargo("metadata", "--format-version=1"))["packages"]
                   if (p["name"], "v" + p["version"]) in linked and p["name"] != "akari"),
                  key=lambda p: (p["name"], p["version"]))


def texts(package):
    folder = Path(package["manifest_path"]).parent
    found = []
    for entry in sorted(folder.iterdir()):
        if entry.name.lower().startswith(("license", "licence", "copying", "copyright", "notice", "unlicense")):
            found += sorted(p for p in entry.rglob("*") if p.is_file()) if entry.is_dir() else [entry]
    return found


missing = []
shared = {}


def put(title, text):
    # The same text is written once, under everything that uses it.
    text = text.removeprefix("\ufeff").replace("\r\n", "\n").strip()
    if not text:
        raise SystemExit(f"Empty licence: {title}")
    if title not in shared.setdefault(text, []):
        shared[text].append(title)


parts = packages()
for p in parts:
    title = f"{p['name']} {p['version']} ({p['license']})"
    files = texts(p) or [Path(f"licenses/crates/{t}.txt") for n, t in ELSEWHERE.items() if p["name"].split("_")[0] == n]
    if not files:
        missing.append(title + "  " + str(p["repository"]))
    for f in files:
        put(title, f.read_text("utf-8"))
if missing:
    raise SystemExit("No licence text:\n" + "\n".join(missing))
for f in sorted(Path("licenses/parts").glob("*.txt")):
    title, _, text = f.read_text("utf-8").partition("\n")
    put(title, text)
line = "=" * 72
head = f"Akari is built with {len(parts)} Rust packages and the work of others named here.\nThese are their licences.\n"
data = "\n".join([head] + [f"{line}\n" + "\n".join(t) + f"\n{line}\n\n{text}\n" for text, t in shared.items()]).encode()
if "--check" in sys.argv:
    if not OUT.is_file() or OUT.read_bytes() != data:
        raise SystemExit("licenses/THIRD-PARTY.txt is out of date: python tools/notices.py")
    print("Licences are up to date.")
else:
    OUT.parent.mkdir(exist_ok=True)
    OUT.write_bytes(data)
    print(OUT, len(data), "bytes")

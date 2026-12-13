"""Maakt THIRD-PARTY-LICENSES.md: de licenties van alles wat in md-view.exe terechtkomt.

Gebruik (vanuit de repo-map, na `cargo fetch`):

    python tools/third_party.py

- Crates: alle gewone (geen build- of dev-)afhankelijkheden voor Windows x64, via `cargo metadata`.
  Proc-macro-crates (en wat alleen zij gebruiken) draaien alleen bij het compileren en tellen niet mee.
  De licentieteksten komen uit de broncode van de crates in de Cargo-cache.
  Gelijke teksten worden één keer opgenomen, met de crates die ze gebruiken erbij.
- Oniguruma: de C-bibliotheek die onig_sys meebouwt, met zijn eigen COPYING.
- two-face: de licenties van de meegeleverde syntaxdefinities die vermelding vereisen
  (uit generated/acknowledgements_full.bin in de crate).
"""
import hashlib
import json
import re
import struct
import subprocess
import sys
import zlib
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "THIRD-PARTY-LICENSES.md"
TARGET = "x86_64-pc-windows-msvc"
LICENSE_RE = re.compile(r"^(licen[cs]e|copying|notice|unlicense|copyright)", re.I)


def metadata():
    out = subprocess.run(
        ["cargo", "metadata", "--format-version", "1", "--locked", "--filter-platform", TARGET,
         "--manifest-path", str(ROOT / "Cargo.toml")],
        check=True, capture_output=True, text=True, encoding="utf-8").stdout
    return json.loads(out)


def runtime_packages(meta):
    """Pakketten die via gewone afhankelijkheden in de exe komen (zonder de root zelf)."""
    pkgs = {p["id"]: p for p in meta["packages"]}
    nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
    root = meta["resolve"]["root"]
    def proc_macro(pid):  # draait alleen tijdens het compileren, komt niet in de exe
        return any("proc-macro" in t["kind"] for t in pkgs[pid]["targets"])

    seen, todo = set(), [root]
    while todo:
        cur = todo.pop()
        for dep in nodes[cur]["deps"]:
            if any(k["kind"] is None for k in dep["dep_kinds"]) and dep["pkg"] not in seen \
                    and not proc_macro(dep["pkg"]):
                seen.add(dep["pkg"])
                todo.append(dep["pkg"])
    return sorted((pkgs[i] for i in seen), key=lambda p: (p["name"].lower(), p["version"]))


def license_files(pkg):
    d = Path(pkg["manifest_path"]).parent
    files = sorted(f for f in d.iterdir() if f.is_file() and LICENSE_RE.match(f.name))
    if pkg["name"] == "onig_sys":  # meegebouwde C-bibliotheek
        files += [f for f in (d / "oniguruma").glob("COPYING*") if f.is_file()]
    return files


def norm(text):
    return re.sub(r"\s+", " ", text).strip()


# ---------------------------------------------------------------- two-face

class Reader:
    """Minimale lezer voor bincode 1.x (zoals syntect::dumps gebruikt)."""

    def __init__(self, data):
        self.data, self.pos = data, 0

    def u32(self):
        v = struct.unpack_from("<I", self.data, self.pos)[0]
        self.pos += 4
        return v

    def u64(self):
        v = struct.unpack_from("<Q", self.data, self.pos)[0]
        self.pos += 8
        return v

    def string(self):
        n = self.u64()
        s = self.data[self.pos:self.pos + n].decode("utf-8")
        self.pos += n
        return s


# Volgorde van two_face::acknowledgement::LicenseType
LICENSE_TYPES = ["Sublime", "MIT", "BSD-2-Clause", "BSD-2-Clause (FreeBSD)", "Unlicense",
                 "BSD-3-Clause", "Apache-2.0", "WTFPL"]
NEEDS_ACK = {"MIT", "BSD-2-Clause", "BSD-2-Clause (FreeBSD)", "BSD-3-Clause", "Apache-2.0"}


def two_face_syntaxes(pkg):
    path = Path(pkg["manifest_path"]).parent / "generated" / "acknowledgements_full.bin"
    r = Reader(zlib.decompress(path.read_bytes()))
    lists = []
    for _ in range(2):  # for_syntaxes, for_themes
        items = []
        for _ in range(r.u64()):
            ty = LICENSE_TYPES[r.u32()]
            text = r.string()
            rel = r.string()
            items.append((ty, text, rel))
        lists.append(items)
    if r.pos != len(r.data):
        raise SystemExit(f"two-face: onverwacht formaat ({len(r.data) - r.pos} bytes over)")
    # md-view gebruikt alleen de syntaxen (kleuren komen uit eigen CSS), niet de thema's.
    return [x for x in lists[0] if x[0] in NEEDS_ACK]


# ---------------------------------------------------------------- uitvoer

def fence(text):
    return "````text\n" + text.rstrip() + "\n````\n"


def main():
    meta = metadata()
    pkgs = runtime_packages(meta)

    texts = {}  # hash -> (tekst, [crates])
    missing = []
    for p in pkgs:
        label = f"{p['name']} {p['version']}"
        files = license_files(p)
        if not files:
            missing.append(p)
        for f in files:
            text = f.read_text(encoding="utf-8", errors="replace")
            key = hashlib.sha256(norm(text).encode()).hexdigest()
            name = label if f.parent.name != "oniguruma" else f"{label} (Oniguruma, {f.name})"
            texts.setdefault(key, [text, []])[1].append(name)

    md = ["# Licenties van derden\n",
          "md-view.exe bevat code van de onderstaande projecten. Hun licenties staan hieronder.",
          "Dit bestand is gemaakt met `python tools/third_party.py`; maak het opnieuw na een update van de crates.\n",
          "## Crates\n",
          "| Crate | Versie | Licentie | Bron |", "|---|---|---|---|"]
    for p in pkgs:
        repo = p.get("repository") or f"https://crates.io/crates/{p['name']}"
        md.append(f"| {p['name']} | {p['version']} | {p.get('license') or '?'} | {repo} |")
    md.append("")

    md.append("## Licentieteksten\n")
    for text, users in sorted(texts.values(), key=lambda t: (t[1][0].lower())):
        md.append(f"### {', '.join(users)}\n")
        md.append(fence(text))

    if missing:
        md.append("## Crates zonder licentiebestand\n")
        md.append("Deze crates leveren geen licentiebestand mee; de licentie staat in hun Cargo.toml:\n")
        for p in missing:
            md.append(f"- {p['name']} {p['version']}: {p.get('license') or '?'}")
        md.append("")

    tf = next((p for p in pkgs if p["name"] == "two-face"), None)
    if tf:
        syn = two_face_syntaxes(tf)
        md.append("## Syntaxdefinities (via two-face)\n")
        md.append("De syntaxkleuring gebruikt syntaxdefinities uit het "
                  "[bat-project](https://github.com/sharkdp/bat), meegeleverd door two-face "
                  f"{tf['version']}. Hieronder de definities waarvan de licentie vermelding vereist.\n")
        for ty, text, rel in syntaxes_sorted(syn):
            md.append(f"<details>\n<summary>{rel} ({ty})</summary>\n")
            md.append(fence(text))
            md.append("</details>\n")

    OUT.write_text("\n".join(md), encoding="utf-8", newline="\n")
    print(f"{OUT.name}: {len(pkgs)} crates, {len(texts)} unieke licentieteksten, "
          f"{len(missing)} zonder licentiebestand"
          + (f", {len(syn)} syntaxdefinities" if tf else ""))
    for p in missing:
        print(f"  zonder licentiebestand: {p['name']} {p['version']} ({p.get('license')})")


def syntaxes_sorted(items):
    return sorted(items, key=lambda x: x[2].lower())


if __name__ == "__main__":
    sys.exit(main())

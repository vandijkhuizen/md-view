"""Maakt THIRD-PARTY-LICENSES.md: de licenties van alles wat in md-view.exe terechtkomt.

Gebruik (vanuit de repo-map, na `cargo fetch`):

    python tools/third_party.py

- Rust-standaardbibliotheek (std, core, alloc): zit in elke Rust-exe; staat niet in `cargo metadata`.
- Crates: alle gewone en build-afhankelijkheden voor Windows x64 (geen dev-), via `cargo metadata`.
  Per crate staat erbij of hij in de exe komt of alleen bij het bouwen draait (build-scripts,
  proc-macro's). Ook die laatste tellen mee: zij kunnen code of gegevens in de exe zetten,
  zoals de HTML-entiteiten uit `entities` die comrak bij het bouwen inbakt.
  De licentieteksten komen uit de broncode van de crates in de Cargo-cache.
  Gelijke teksten worden één keer opgenomen, met de crates die ze gebruiken erbij.
- Oniguruma: de C-bibliotheek die onig_sys meebouwt, met zijn eigen COPYING.
- two-face: de licenties van de meegeleverde syntaxdefinities die vermelding vereisen
  (uit generated/acknowledgements_full.bin in de crate).
- Mermaid: de JavaScript-bundel voor diagrammen en de npm-pakketten die erin zitten
  (src/vendor/mermaid/LICENSES.md, gemaakt met tools/mermaid.py).

Met --check wordt niets geschreven: het script meldt alleen of het bestand verouderd is
(exitcode 1). De CI gebruikt dat voor een waarschuwing.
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


IN_EXE, BUILD = "in exe", "bij bouwen"


def _walk(meta, kinds, skip=lambda pid: False):
    nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
    seen, todo = set(), [meta["resolve"]["root"]]
    while todo:
        cur = todo.pop()
        for dep in nodes[cur]["deps"]:
            pid = dep["pkg"]
            if pid in seen or skip(pid) or not any(k["kind"] in kinds for k in dep["dep_kinds"]):
                continue
            seen.add(pid)
            todo.append(pid)
    return seen


def packages(meta):
    """[(pakket, soort)]: alle gewone en build-afhankelijkheden, zonder de root zelf.

    'in exe': via gewone afhankelijkheden, zonder proc-macro's.
    'bij bouwen': de rest (build-scripts, proc-macro's en wat die gebruiken).
    """
    pkgs = {p["id"]: p for p in meta["packages"]}

    def proc_macro(pid):
        return any("proc-macro" in t["kind"] for t in pkgs[pid]["targets"])

    runtime = _walk(meta, {None}, skip=proc_macro)
    everything = _walk(meta, {None, "build"})
    out = [(pkgs[i], IN_EXE if i in runtime else BUILD) for i in everything]
    return sorted(out, key=lambda x: (x[0]["name"].lower(), x[0]["version"]))


# ---------------------------------------------------------------- Rust-standaardbibliotheek

RUST_MIT = """\
Permission is hereby granted, free of charge, to any
person obtaining a copy of this software and associated
documentation files (the "Software"), to deal in the
Software without restriction, including without
limitation the rights to use, copy, modify, merge,
publish, distribute, sublicense, and/or sell copies of
the Software, and to permit persons to whom the Software
is furnished to do so, subject to the following
conditions:

The above copyright notice and this permission notice
shall be included in all copies or substantial portions
of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF
ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED
TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A
PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT
SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY
CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION
OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR
IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER
DEALINGS IN THE SOFTWARE.
"""


def rust_std_section():
    return "\n".join([
        "## Rust-standaardbibliotheek\n",
        "Elke Rust-exe bevat delen van de Rust-standaardbibliotheek (`std`, `core`, `alloc`).",
        "",
        "- Licentie: MIT OR Apache-2.0. Copyright: The Rust Project Developers "
        "(zie https://thanks.rust-lang.org).",
        "- `library/core/src/unicode`: Unicode-3.0, Copyright 1991-2024 Unicode, Inc. "
        "De tekst van die licentie staat hieronder bij de Unicode-crates.",
        "- De Apache-2.0-tekst staat hieronder bij de crates die hem ook gebruiken.",
        "- Het volledige overzicht, met de crates die de standaardbibliotheek zelf gebruikt, "
        "staat in `COPYRIGHT-library.html` bij de Rust-toolchain "
        "(`rustup component add rust-docs`, map `share/doc/rust`).",
        "",
        "MIT-licentie van de Rust-standaardbibliotheek:\n",
        fence(RUST_MIT),
    ])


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


def main(argv):
    check = "--check" in argv
    meta = metadata()
    listed = packages(meta)
    pkgs = [p for p, _ in listed]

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
          rust_std_section(),
          "## Crates\n",
          f"*{IN_EXE}*: de code zit in md-view.exe. *{BUILD}*: draait alleen tijdens het bouwen "
          "(build-script of proc-macro), maar kan code of gegevens in de exe zetten.\n",
          "| Crate | Versie | Licentie | Soort | Bron |", "|---|---|---|---|---|"]
    for p, kind in listed:
        repo = p.get("repository") or f"https://crates.io/crates/{p['name']}"
        md.append(f"| {p['name']} | {p['version']} | {p.get('license') or '?'} | {kind} | {repo} |")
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

    mermaid = ROOT / "src" / "vendor" / "mermaid" / "LICENSES.md"
    if mermaid.exists():
        md.append(mermaid.read_text(encoding="utf-8").replace("\r\n", "\n"))

    new = "\n".join(md)
    n_exe = sum(1 for _, k in listed if k == IN_EXE)
    summary = (f"{OUT.name}: {len(pkgs)} crates ({n_exe} {IN_EXE}), {len(texts)} unieke "
               f"licentieteksten, {len(missing)} zonder licentiebestand"
               + (f", {len(syn)} syntaxdefinities" if tf else ""))
    for p in missing:
        print(f"  zonder licentiebestand: {p['name']} {p['version']} ({p.get('license')})")

    if check:
        old = OUT.read_text(encoding="utf-8") if OUT.exists() else ""
        if old.replace("\r\n", "\n") != new:
            print(f"{OUT.name} is verouderd: maak het opnieuw met `python tools/third_party.py`.")
            return 1
        print(f"{OUT.name} is actueel.")
        return 0

    OUT.write_text(new, encoding="utf-8", newline="\n")
    print(summary)
    return 0


def syntaxes_sorted(items):
    return sorted(items, key=lambda x: x[2].lower())


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))

"""Haalt Mermaid op voor md-view en maakt het licentie-overzicht van wat erin gebundeld zit.

Gebruik (vanuit de repo-map):

    python tools/mermaid.py 12.4.1

- Downloadt mermaid@<versie> van de npm-registry en controleert de sha512 (integrity).
- Zet in src/vendor/mermaid/: mermaid.min.js (wordt in de exe ingebakken), VERSION en LICENSES.md.
- mermaid.min.js bundelt andere npm-pakketten (d3, DOMPurify, cytoscape, KaTeX, ...).
  Welke, en in welke versie, staat in de source map (pnpm-paden als .pnpm/naam@versie/...).
  Van elk pakket haalt het script het licentiebestand uit het npm-pakket. Er wordt niets
  geïnstalleerd of uitgevoerd: de tarballs worden alleen in het geheugen gelezen.

tools/third_party.py neemt LICENSES.md op in THIRD-PARTY-LICENSES.md.
"""
import base64
import hashlib
import io
import json
import re
import sys
import tarfile
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
DEST = ROOT / "src" / "vendor" / "mermaid"
REGISTRY = "https://registry.npmjs.org"
LICENSE_RE = re.compile(r"^(licen[cs]e|copying|notice|third_party_notices)", re.I)
PNPM_RE = re.compile(r"\.pnpm/([^/]+)/node_modules/((?:@[^/]+/)?[^/]+)/")


def get(url):
    with urllib.request.urlopen(url, timeout=60) as r:
        return r.read()


def tarball(name, version):
    """Haalt een npm-pakket op en controleert de integrity uit de registry."""
    meta = json.loads(get(f"{REGISTRY}/{name}/{version}"))
    data = get(meta["dist"]["tarball"])
    integrity = meta["dist"].get("integrity", "")
    if integrity.startswith("sha512-"):
        digest = base64.b64encode(hashlib.sha512(data).digest()).decode()
        if digest != integrity[7:]:
            raise SystemExit(f"integrity klopt niet voor {name}@{version}")
    else:
        if hashlib.sha1(data).hexdigest() != meta["dist"]["shasum"]:
            raise SystemExit(f"shasum klopt niet voor {name}@{version}")
    return meta, tarfile.open(fileobj=io.BytesIO(data), mode="r:gz")


def member(tar, path):
    f = tar.extractfile(tar.getmember(path))
    return f.read()


def license_texts(tar):
    """Licentiebestanden in de hoofdmap van het pakket."""
    out = []
    for m in tar.getmembers():
        parts = m.name.split("/")
        if m.isfile() and len(parts) == 2 and LICENSE_RE.match(parts[1]):
            out.append((parts[1], member(tar, m.name).decode("utf-8", "replace")))
    return sorted(out)


def bundled(sourcemap):
    """(naam, versie) van alle npm-pakketten in de bundel, uit de pnpm-paden."""
    found = set()
    for src in json.loads(sourcemap)["sources"]:
        m = PNPM_RE.search(src)
        if not m:
            continue
        name, folder = m.group(2), m.group(1)
        # map: naam@versie, met '+' voor '/' in scoped namen, soms gevolgd door _peer of _patch_hash
        version = folder.split("_")[0].rsplit("@", 1)[1]
        found.add((name, version))
    return sorted(found)


def norm(text):
    return re.sub(r"\s+", " ", text).strip()


def fence(text):
    return "````text\n" + text.replace("\r\n", "\n").rstrip() + "\n````\n"


def main(argv):
    if len(argv) != 1:
        print(__doc__)
        return 2
    version = argv[0]
    meta, tar = tarball("mermaid", version)
    js = member(tar, "package/dist/mermaid.min.js")
    if b"</script" in js.lower():
        raise SystemExit("mermaid.min.js bevat </script en kan niet inline in de pagina")
    own = license_texts(tar)
    sourcemap = member(tar, "package/dist/mermaid.min.js.map")
    pkgs = bundled(sourcemap)

    texts = {}  # hash -> [tekst, [pakketten]]
    rows = []
    for name, ver in pkgs:
        pmeta, ptar = tarball(name, ver)
        lic = pmeta.get("license")
        if isinstance(lic, dict):
            lic = lic.get("type")
        repo = pmeta.get("repository")
        if isinstance(repo, dict):
            repo = repo.get("url")
        repo = (repo or f"https://www.npmjs.com/package/{name}").removeprefix("git+")
        files = license_texts(ptar)
        rows.append((name, ver, lic or "?", repo, bool(files)))
        for fname, text in files:
            key = hashlib.sha256(norm(text).encode()).hexdigest()
            texts.setdefault(key, [text, []])[1].append(f"{name} {ver}")
        print(f"  {name} {ver}: {lic} ({len(files)} licentiebestand(en))")

    md = [f"## Mermaid {version}\n",
          "Diagrammen in ```` ```mermaid ````-blokken tekent md-view met "
          f"[Mermaid](https://github.com/mermaid-js/mermaid) {version} (mermaid.min.js, ingebakken in de exe). "
          "Die bundel bevat ook de npm-pakketten hieronder; welke en in welke versie komt uit de "
          "source map van de bundel. Gemaakt met `python tools/mermaid.py`.\n"]
    for fname, text in own:
        md.append(f"### mermaid {version} ({fname})\n")
        md.append(fence(text))
    md += ["### Gebundelde npm-pakketten\n",
           "| Pakket | Versie | Licentie | Bron |", "|---|---|---|---|"]
    for name, ver, lic, repo, _ in rows:
        md.append(f"| {name} | {ver} | {lic} | {repo} |")
    md.append("")
    missing = [r for r in rows if not r[4]]
    if missing:
        md.append("Zonder licentiebestand in het npm-pakket (licentie volgens package.json): "
                  + ", ".join(f"{n} {v} ({l})" for n, v, l, _, _ in missing) + ".\n")
    md.append("### Licentieteksten van de gebundelde pakketten\n")
    for text, users in sorted(texts.values(), key=lambda t: t[1][0].lower()):
        md.append(f"<details>\n<summary>{', '.join(users)}</summary>\n")
        md.append(fence(text))
        md.append("</details>\n")

    DEST.mkdir(parents=True, exist_ok=True)
    (DEST / "mermaid.min.js").write_bytes(js)
    (DEST / "VERSION").write_text(f"{version}\n{meta['dist']['integrity']}\n", encoding="utf-8", newline="\n")
    (DEST / "LICENSES.md").write_text("\n".join(md), encoding="utf-8", newline="\n")
    print(f"mermaid {version}: {len(js) // 1024} KB, {len(rows)} gebundelde pakketten, "
          f"{len(texts)} unieke licentieteksten, {len(missing)} zonder licentiebestand")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))

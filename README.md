# md-view

Toont Markdown-bestanden (`.md`) in GitHub-stijl in een licht Edge-venster met tabbladen. Volledig offline: de opmaak, syntaxkleuring en stijl zitten in de exe.

```
1e dubbelklik ──▶ md-view.exe (blijft draaien, server op 127.0.0.1) ──▶ Edge --app-venster met tabbladen
2e dubbelklik ──▶ md-view.exe ──▶ geeft het bestand door aan de eerste ──▶ nieuw tabblad, venster naar voren
```

Zonder open venster stopt md-view na 30 seconden.

## Wat het toont

- Koppen met ankers, tabellen, takenlijsten, doorhalen, automatische links en voetnoten
- GitHub-alerts: `> [!NOTE]`, `[!TIP]`, `[!IMPORTANT]`, `[!WARNING]`, `[!CAUTION]`
- Codeblokken met syntaxkleuring, ook PowerShell, TOML en TypeScript
- Mermaid-diagrammen in ```` ```mermaid ````-blokken; klik op een breed diagram voor ware grootte
- HTML in Markdown, zoals `<details>` en `<kbd>`
- YAML-front matter als tabel
- Elk bestand in een eigen tabblad; nog eens openen ververst het tabblad
- Relatieve afbeeldingen en links; een link naar een ander `.md`-bestand opent als tabblad
- Licht en donker thema, volgt het Windows-thema

Niet (nog): emoji-codes zoals `:tada:`.

### Beveiliging van de lokale server

- Luistert alleen op `127.0.0.1`, dus niet bereikbaar vanaf het netwerk en zonder firewallvraag.
- Elke URL bevat een willekeurige sleutel. Die staat alleen in `%TEMP%\md-view\server.txt` van de gebruiker.
- Een andere `Host`-header wordt geweigerd (tegen DNS-rebinding).
- Levert alleen bestanden uit de map of git-repository van een geopend Markdown-bestand.
- Scripts in Markdown draaien niet (Content-Security-Policy met nonce), net als op GitHub.

## Onderdelen

| Bestand | Wat |
|---|---|
| `src/main.rs` | Leest het bestand, zet het om met [comrak](https://crates.io/crates/comrak) (GFM) en opent het in Edge |
| `src/server.rs`, `src/shell.html` | Eén venster met tabbladen: lokale server en tabbladpagina |
| `src/win.rs` | De Windows-functies (één exemplaar, venster naar voren, willekeurige sleutel) |
| `src/github.css` | GitHub-achtige opmaak, licht en donker, plus kleuren voor de syntect-klassen |
| `koppel-md.ps1` | Registreert md-view als *Markdown-viewer* voor `.md` en `.markdown` (alleen HKCU) |
| `src/vendor/mermaid/` | Mermaid (JavaScript), ingebakken in de exe; alleen in de pagina als er een diagram is |
| `tools/mermaid.py` | Haalt Mermaid op van npm (met hashcontrole) en maakt het licentie-overzicht van de bundel |
| `tools/third_party.py` | Maakt `THIRD-PARTY-LICENSES.md` met de licenties van alles wat in de exe komt |

Syntaxkleuring komt van [syntect](https://crates.io/crates/syntect) met de extra syntaxen van [two-face](https://crates.io/crates/two-face). De `onig`-variant is nodig: met `fancy-regex` slaat two-face onder meer PowerShell over.

## Installeren

Download `md-view-<versie>.msi` van de [releases](../../releases). Die zet `md-view.exe` in `C:\Program Files\SEVENP\md-view` en registreert hem voor alle gebruikers als *Markdown-viewer* voor `.md` en `.markdown`, zodat `koppel-md.ps1` niet meer nodig is. Heb je dat script eerder gedraaid, voer dan eerst `.\koppel-md.ps1 -Verwijder` uit: de koppeling van het script gaat voor die van de installer. Kies hem daarna zelf als standaard (zie *Koppelen aan .md*). Zelf bouwen: `.\installer\build.ps1` (vereist ook de .NET SDK). Signeren en releases: zie [installer/SIGNEREN.md](installer/SIGNEREN.md).

Krijg je *Uw organisatie heeft deze app geblokkeerd*, dan blokkeert een Defender ASR-regel de exe. Zie [installer/SIGNEREN.md](installer/SIGNEREN.md#defender-asr) voor de uitzondering.

## Bouwen

```powershell
cargo build --release
```

Let op: blokkeert een Defender ASR-regel onbekende programma's, dan mislukt het bouwen al op de build-scripts van de crates (`Toegang geweigerd`). Bouw dan in een map met een uitzondering, bijvoorbeeld:

```powershell
$env:CARGO_TARGET_DIR = "<map met ASR-uitzondering>"
cargo build --release
```

## Gebruiken

```powershell
md-view.exe <bestand.md>                 # opent als tabblad in het md-view-venster
md-view.exe <bestand.md> --out x.html    # schrijft alleen de HTML (voor tests)
```

## Koppelen aan .md

```powershell
.\koppel-md.ps1 -Exe "<pad naar>\md-view.exe"
```

Daarna zelf als standaard kiezen: rechtsklik op een `.md`-bestand → *Openen met* → *Andere app kiezen* → *Markdown-viewer* → *Altijd*. Windows laat een programma de standaard-app niet zelf instellen.

Ongedaan maken: `.\koppel-md.ps1 -Verwijder`.

## Licentie

[MIT](LICENSE)

md-view.exe bevat code van andere projecten: de Rust-standaardbibliotheek, crates, Oniguruma, de syntaxdefinities van two-face en Mermaid met de npm-pakketten die het bundelt. Hun licenties staan in [THIRD-PARTY-LICENSES.md](THIRD-PARTY-LICENSES.md); geef dat bestand mee als je de exe verspreidt. Na een update van de crates maak je het opnieuw met:

```powershell
python tools/third_party.py
```

Mermaid bijwerken naar een andere versie, daarna het overzicht opnieuw maken:

```powershell
python tools/mermaid.py 12.4.1
```

De CI waarschuwt als het bestand in de repo verouderd is, en zet altijd een vers overzicht naast `md-view.exe` in de download.

//! md-view: toont een Markdown-bestand in GitHub-stijl in een licht Edge-venster.
//!
//! Gebruik:
//!   md-view.exe <bestand.md>                 opent het bestand als tabblad in het md-view-venster
//!   md-view.exe <bestand.md> --out <x.html>  schrijft alleen de HTML (voor tests)
//!
//! Alles werkt offline: de opmaak (comrak), syntaxkleuring (syntect + two-face),
//! diagrammen (Mermaid) en de stijl (github.css) zitten in de exe.

#![windows_subsystem = "windows"]

mod server;
mod win;

use std::{
    collections::hash_map::DefaultHasher,
    env, fs,
    hash::{Hash, Hasher},
    path::{Path, PathBuf},
    process::Command,
};

use comrak::{
    Options, markdown_to_html_with_plugins, options::Plugins,
    plugins::syntect::SyntectAdapterBuilder,
};

const CSS: &str = include_str!("github.css");
/// Mermaid (zie tools/mermaid.py); alleen in de pagina als er een mermaid-blok is.
const MERMAID_JS: &str = include_str!("vendor/mermaid/mermaid.min.js");
/// Zet de ```mermaid-blokken om in diagrammen, in licht of donker thema zoals de pagina.
const MERMAID_START: &str = r#"
for (const pre of document.querySelectorAll('pre[lang="mermaid"]')) {
  const div = document.createElement('div');
  div.className = 'mermaid';
  div.textContent = pre.textContent;
  pre.replaceWith(div);
}
mermaid.initialize({
  startOnLoad: false,
  securityLevel: 'strict',
  theme: matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'default',
});
// suppressErrors: een fout in één diagram (dat dan een foutmelding toont) houdt de rest niet tegen.
mermaid.run({ querySelector: '.mermaid', suppressErrors: true }).finally(() => {
  // Brede diagrammen passen in de pagina; een klik wisselt naar ware grootte (met schuifbalk).
  for (const div of document.querySelectorAll('.mermaid')) {
    const svg = div.querySelector('svg');
    if (!svg || svg.viewBox.baseVal.width <= div.clientWidth) continue;
    div.classList.add('zoombaar');
    div.title = 'Klik voor ware grootte';
    div.addEventListener('click', () => {
      const groot = div.classList.toggle('ware-grootte');
      svg.style.width = groot ? svg.viewBox.baseVal.width + 'px' : '';
      svg.style.maxWidth = groot ? 'none' : '';
      div.title = groot ? 'Klik om passend te maken' : 'Klik voor ware grootte';
    });
  }
});
"#;

fn main() {
    let args: Vec<String> = env::args().collect();
    let Some(src) = args.get(1).filter(|a| !a.starts_with("--")) else {
        melding("Gebruik: md-view.exe <bestand.md> [--out bestand.html]");
        std::process::exit(2);
    };
    let src = PathBuf::from(src);
    if let Err(e) = fs::File::open(&src) {
        melding(&format!("Kan {} niet openen:\n{e}", src.display()));
        std::process::exit(1);
    }

    if let Some(i) = args.iter().position(|a| a == "--out") {
        let out = args.get(i + 1).expect("--out zonder bestandsnaam");
        let html = pagina(&src, &bestand_base(&src), None).expect("lezen mislukt");
        fs::write(out, html).expect("schrijven mislukt");
        return;
    }

    let abs = fs::canonicalize(&src).unwrap_or(src);
    server::openen(&abs);
}

/// <base href> voor een los HTML-bestand: de map van het Markdown-bestand.
fn bestand_base(src: &Path) -> String {
    let abs = fs::canonicalize(src).unwrap_or(src.to_path_buf());
    let dir = abs.parent().map(Path::to_path_buf).unwrap_or_default();
    file_url(&dir) + "/"
}

/// Zonder md-view-server: de pagina als tijdelijk bestand in een eigen Edge-venster.
fn los_venster(src: &Path) {
    let html = match pagina(src, &bestand_base(src), None) {
        Ok(h) => h,
        Err(e) => {
            melding(&format!("Kan {} niet openen:\n{e}", src.display()));
            std::process::exit(1);
        }
    };
    let dir = env::temp_dir().join("md-view");
    let _ = fs::create_dir_all(&dir);
    let abs = fs::canonicalize(src).unwrap_or(src.to_path_buf());
    let mut h = DefaultHasher::new();
    abs.to_string_lossy().to_lowercase().hash(&mut h);
    let stem = src
        .file_stem()
        .map(|s| s.to_string_lossy())
        .unwrap_or_default();
    let out = dir.join(format!(
        "{stem}-{:012x}.html",
        h.finish() & 0xffff_ffff_ffff
    ));
    if let Err(e) = fs::write(&out, html) {
        melding(&format!("Kan tijdelijk bestand niet schrijven:\n{e}"));
        std::process::exit(1);
    }
    open_in_edge(&file_url(&out));
}

/// Bouwt de volledige HTML-pagina voor één Markdown-bestand. `base` is de map voor
/// relatieve links en afbeeldingen; `nonce` hoort bij de Content-Security-Policy.
pub(crate) fn pagina(src: &Path, base: &str, nonce: Option<&str>) -> std::io::Result<String> {
    let bytes = fs::read(src)?;
    let text = String::from_utf8_lossy(&bytes);
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    let (front, body_md) = front_matter(text);

    let body = render(body_md);
    let scripts = if heeft_mermaid(&body) {
        let n = nonce
            .map(|n| format!(r#" nonce="{n}""#))
            .unwrap_or_default();
        format!("<script{n}>{MERMAID_JS}</script><script{n}>{MERMAID_START}</script>")
    } else {
        String::new()
    };
    let abs = fs::canonicalize(src).unwrap_or(src.to_path_buf());
    let shown = toon_pad(&abs);
    let title = esc(&src
        .file_name()
        .map(|n| n.to_string_lossy())
        .unwrap_or_default());

    Ok(format!(
        r#"<!DOCTYPE html>
<html lang="nl"><head><meta charset="utf-8">
<meta name="color-scheme" content="light dark">
<base href="{base}">
<title>{title}</title>
<style>{CSS}</style></head>
<body><div class="topbar">{shown}</div>
<article class="markdown-body">
{front}{body}
</article>{scripts}</body></html>"#,
        base = esc(base),
        shown = esc(&shown),
    ))
}

/// Markdown naar HTML met de GitHub-uitbreidingen (GFM).
fn render(md: &str) -> String {
    let mut o = Options::default();
    o.extension.table = true;
    o.extension.strikethrough = true;
    o.extension.tasklist = true;
    o.extension.autolink = true;
    o.extension.footnotes = true;
    o.extension.alerts = true;
    o.extension.header_id_prefix = Some(String::new());
    o.render.r#unsafe = true; // HTML in Markdown toestaan, zoals GitHub (<details>, <kbd>, ...)
    o.render.github_pre_lang = true;
    o.render.tasklist_classes = true;

    let syntaxes = two_face::syntax::extra_newlines();
    let adapter = SyntectAdapterBuilder::new()
        .css()
        .syntax_set(syntaxes)
        .build();
    let mut p = Plugins::default();
    p.render.codefence_syntax_highlighter = Some(&adapter);

    // tasklist_classes geeft de taakvakjes al de GitHub-klasse task-list-item-checkbox.
    markdown_to_html_with_plugins(md, &o, &p)
}

/// Of de HTML een ```mermaid-blok bevat (comrak zet de taal in <pre ... lang="mermaid">).
fn heeft_mermaid(html: &str) -> bool {
    html.split("<pre").skip(1).any(|tag| {
        tag.split('>')
            .next()
            .is_some_and(|attrs| attrs.contains(r#"lang="mermaid""#))
    })
}

/// YAML-front matter (tussen --- regels) toont GitHub als tabel.
fn front_matter(text: &str) -> (String, &str) {
    let rest = match text
        .strip_prefix("---\n")
        .or_else(|| text.strip_prefix("---\r\n"))
    {
        Some(r) => r,
        None => return (String::new(), text),
    };
    let Some(end) = rest.find("\n---").filter(|&e| {
        let after = &rest[e + 4..];
        after.is_empty() || after.starts_with('\n') || after.starts_with("\r\n")
    }) else {
        return (String::new(), text);
    };
    let yaml = &rest[..end];
    let after = rest[end + 4..].trim_start_matches(['\r', '\n']);
    let (mut head, mut row) = (String::new(), String::new());
    for line in yaml.lines() {
        if line.starts_with([' ', '\t', '-', '#']) {
            continue;
        }
        if let Some((k, v)) = line.split_once(':') {
            head += &format!("<th>{}</th>", esc(k.trim()));
            row += &format!("<td>{}</td>", esc(v.trim()));
        }
    }
    if head.is_empty() {
        return (String::new(), after);
    }
    (
        format!(
            "<table class=\"front-matter\"><thead><tr>{head}</tr></thead>\
             <tbody><tr>{row}</tr></tbody></table>\n"
        ),
        after,
    )
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Verwijdert het \\?\-voorvoegsel dat canonicalize op Windows toevoegt.
pub(crate) fn toon_pad(p: &Path) -> String {
    let s = p.to_string_lossy();
    if let Some(unc) = s.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{unc}")
    } else {
        s.strip_prefix(r"\\?\").unwrap_or(&s).to_string()
    }
}

/// file:///-URL voor een pad, met procentcodering waar nodig.
fn file_url(p: &Path) -> String {
    let s = toon_pad(p).replace('\\', "/");
    let begin = if s.starts_with("//") {
        "file:"
    } else {
        "file:///"
    };
    begin.to_string() + &pct(&s)
}

/// Procentcodering voor een URL-pad; / en : blijven staan.
pub(crate) fn pct(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'/' | b':' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out += &format!("%{b:02X}"),
        }
    }
    out
}

pub(crate) fn open_in_edge(url: &str) {
    let kandidaten = [
        r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
        r"C:\Program Files\Microsoft\Edge\Application\msedge.exe",
    ];
    for edge in kandidaten {
        if Path::new(edge).exists()
            && Command::new(edge)
                .arg(format!("--app={url}"))
                .spawn()
                .is_ok()
        {
            return;
        }
    }
    // Geen Edge: open met de standaardbrowser.
    let _ = Command::new("explorer.exe").arg(url).spawn();
}

fn melding(tekst: &str) {
    win::melding(tekst);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gfm_onderdelen() {
        let h = render(
            "# Kop\n\n- [x] klaar\n- [ ] open\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n\
             > [!NOTE]\n> Let op\n\nhttps://example.com\n\n```rust\nfn main() {}\n```\n",
        );
        assert!(h.contains(r#"id="kop""#), "{h}");
        assert!(h.contains("task-list-item-checkbox"), "{h}");
        assert!(h.contains("<table>"), "{h}");
        assert!(h.contains("markdown-alert-note"), "{h}");
        assert!(h.contains(r#"href="https://example.com""#), "{h}");
        assert!(h.contains("<span class="), "geen syntaxkleuring: {h}");
    }

    #[test]
    fn powershell_kleuring() {
        let h = render("```powershell\n$a = Get-ChildItem\n```\n");
        assert!(h.contains("<span class="), "{h}");
    }

    #[test]
    fn mermaid_blok() {
        let h = render("```mermaid\nflowchart LR\n  A -- \"x\" --> B\n```\n");
        assert!(heeft_mermaid(&h), "{h}");
        assert!(!heeft_mermaid(&render("```rust\nfn main() {}\n```\n")));
        assert!(!MERMAID_JS.to_ascii_lowercase().contains("</script"));
    }

    #[test]
    fn front_matter_tabel() {
        let (fm, rest) = front_matter("---\ntitle: X\n---\n# Kop\n");
        assert!(fm.contains("<th>title</th>"));
        assert_eq!(rest, "# Kop\n");
    }

    #[test]
    fn url_met_spaties() {
        assert_eq!(file_url(Path::new(r"C:\a b\c")), "file:///C:/a%20b/c");
    }
}

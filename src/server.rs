//! Eén md-view-venster met tabbladen.
//!
//! Het eerste md-view-proces wordt een kleine webserver op 127.0.0.1 (alleen deze pc) en
//! opent Edge in app-modus op de tabbladpagina (shell.html). Elk volgend md-view-proces
//! stuurt zijn bestand naar die server en stopt; de pagina krijgt het via Server-Sent
//! Events en toont het als nieuw tabblad. Is er geen venster meer open, dan opent de
//! server een nieuw venster; na 30 seconden zonder venster stopt hij.
//!
//! Beveiliging: elke URL bevat een willekeurige sleutel (alleen bekend via een bestand
//! in de eigen %TEMP%), de Host-header moet 127.0.0.1:<poort> zijn (tegen DNS-rebinding)
//! en de server levert alleen bestanden uit de map (of git-repository) van een geopend
//! Markdown-bestand. Scripts in Markdown draaien niet (CSP met nonce, zoals op GitHub).

use std::{
    env, fs,
    io::{self, BufRead, BufReader, Read, Write},
    net::{SocketAddr, TcpListener, TcpStream},
    path::{Path, PathBuf},
    process::exit,
    sync::{Arc, Mutex, MutexGuard},
    thread,
    time::{Duration, Instant},
};

use crate::{los_venster, open_in_edge, pagina, pct, toon_pad, win};

const SHELL: &str = include_str!("shell.html");
/// Begin van de venstertitel (zie shell.html); zo vindt een volgend proces het venster.
const TITEL: &str = "md-view · ";
const LEEG_STOP: Duration = Duration::from_secs(30);

fn info_bestand() -> PathBuf {
    env::temp_dir().join("md-view").join("server.txt")
}

/// Toont `pad` (canoniek) als tabblad: in het bestaande venster of in een nieuw.
pub fn openen(pad: &Path) {
    let tot = Instant::now() + Duration::from_secs(5);
    while Instant::now() < tot {
        if let Some(slot) = win::eerste_instantie() {
            serveer(slot, pad);
        }
        win::sta_voorgrond_toe();
        if let Some(antw) = stuur(pad) {
            if antw == "tab" {
                win::naar_voren(TITEL);
            }
            return;
        }
        thread::sleep(Duration::from_millis(100));
    }
    // Het eerste proces reageert niet: dan maar een los venster, zoals vroeger.
    los_venster(pad);
}

/// Geeft het bestand aan het eerste md-view-proces; None als dat (nog) niet lukt.
fn stuur(pad: &Path) -> Option<String> {
    let info = fs::read_to_string(info_bestand()).ok()?;
    let (poort, sleutel) = info.trim().split_once(' ')?;
    let poort: u16 = poort.parse().ok()?;
    let adres = SocketAddr::from(([127, 0, 0, 1], poort));
    let mut s = TcpStream::connect_timeout(&adres, Duration::from_secs(1)).ok()?;
    s.set_read_timeout(Some(Duration::from_secs(10))).ok()?;
    let body = pad.to_string_lossy();
    write!(
        s,
        "POST /{sleutel}/open HTTP/1.1\r\nHost: 127.0.0.1:{poort}\r\n\
         Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
    .ok()?;
    let mut antw = String::new();
    s.read_to_string(&mut antw).ok()?;
    let (kop, inhoud) = antw.split_once("\r\n\r\n")?;
    kop.starts_with("HTTP/1.1 200 ").then(|| inhoud.to_string())
}

struct Doc {
    id: u32,
    pad: PathBuf,
    /// Map waaruit afbeeldingen e.d. geleverd mogen worden: de git-repository, anders de map.
    wortel: PathBuf,
    /// Telt op als het bestand opnieuw geopend wordt; de pagina laadt het tabblad dan opnieuw.
    versie: u32,
}

#[derive(Default)]
struct Toestand {
    docs: Vec<Doc>,
    volgende: u32,
    focus: Option<u32>,
    focus_seq: u32,
    /// Open SSE-verbindingen, één per venster.
    vensters: Vec<TcpStream>,
    venster_gestart: Option<Instant>,
    leeg_sinds: Option<Instant>,
}

struct Server {
    host: String,
    sleutel: String,
    t: Mutex<Toestand>,
}

impl Server {
    fn t(&self) -> MutexGuard<'_, Toestand> {
        self.t.lock().unwrap_or_else(|e| e.into_inner())
    }
}

fn serveer(_slot: win::Slot, pad: &Path) -> ! {
    // Alleen 127.0.0.1: niet bereikbaar vanaf het netwerk, en geen firewallvraag.
    let luister = match TcpListener::bind(("127.0.0.1", 0)) {
        Ok(l) => l,
        Err(_) => {
            los_venster(pad);
            exit(0);
        }
    };
    let poort = luister.local_addr().map(|a| a.port()).unwrap_or(0);
    let sleutel = win::hex(&win::willekeurig());
    let info = info_bestand();
    let _ = fs::create_dir_all(info.parent().unwrap_or(Path::new(".")));
    let tmp = info.with_extension("tmp");
    if fs::write(&tmp, format!("{poort} {sleutel}")).is_err() || fs::rename(&tmp, &info).is_err() {
        los_venster(pad);
        exit(0);
    }
    let st = Arc::new(Server {
        host: format!("127.0.0.1:{poort}"),
        sleutel,
        t: Mutex::new(Toestand {
            volgende: 1,
            ..Default::default()
        }),
    });
    open(&st, pad);
    {
        let st = st.clone();
        thread::spawn(move || hartslag(&st));
    }
    for c in luister.incoming().flatten() {
        let st = st.clone();
        thread::spawn(move || {
            let _ = verwerk(&st, c);
        });
    }
    exit(0)
}

fn wortel(pad: &Path) -> PathBuf {
    let map = pad.parent().unwrap_or(pad);
    map.ancestors()
        .find(|d| d.join(".git").exists())
        .unwrap_or(map)
        .to_path_buf()
}

/// Of de andere kant de verbinding nog open heeft (een gesloten venster stuurt FIN).
fn levend(c: &TcpStream) -> bool {
    if c.set_nonblocking(true).is_err() {
        return false;
    }
    let r = c.peek(&mut [0u8; 1]);
    let _ = c.set_nonblocking(false);
    match r {
        Ok(n) => n > 0,
        Err(e) => e.kind() == io::ErrorKind::WouldBlock,
    }
}

/// Voegt een tabblad toe (of laadt het opnieuw) en zegt of het in een "tab" of nieuw "venster" staat.
fn open(st: &Server, pad: &Path) -> &'static str {
    let mut t = st.t();
    t.vensters.retain(levend);
    let onderweg = t
        .venster_gestart
        .is_some_and(|s| s.elapsed() < Duration::from_secs(15));
    let nieuw_venster = t.vensters.is_empty() && !onderweg;
    if nieuw_venster {
        t.docs.clear(); // tabbladen van een gesloten venster komen niet terug
    }
    let sleutel = pad.to_string_lossy().to_lowercase();
    let id = match t
        .docs
        .iter_mut()
        .find(|d| d.pad.to_string_lossy().to_lowercase() == sleutel)
    {
        Some(d) => {
            d.versie += 1;
            d.id
        }
        None => {
            let id = t.volgende;
            t.volgende += 1;
            t.docs.push(Doc {
                id,
                pad: pad.to_path_buf(),
                wortel: wortel(pad),
                versie: 0,
            });
            id
        }
    };
    t.focus = Some(id);
    t.focus_seq += 1;
    if nieuw_venster {
        t.venster_gestart = Some(Instant::now());
        drop(t);
        open_in_edge(&format!("http://{}/{}/", st.host, st.sleutel));
        return "venster";
    }
    uitzenden(&mut t);
    if t.vensters.is_empty() {
        "venster"
    } else {
        "tab"
    }
}

fn toestand_json(t: &Toestand) -> String {
    let tabs: Vec<String> = t
        .docs
        .iter()
        .map(|d| {
            let naam = d
                .pad
                .file_name()
                .map(|n| n.to_string_lossy())
                .unwrap_or_default();
            format!(
                r#"{{"id":{},"naam":{},"pad":{},"gen":{}}}"#,
                d.id,
                json(&naam),
                json(&toon_pad(&d.pad)),
                d.versie
            )
        })
        .collect();
    format!(
        r#"{{"tabs":[{}],"focus":{},"focus_seq":{}}}"#,
        tabs.join(","),
        t.focus.map_or("null".into(), |f| f.to_string()),
        t.focus_seq
    )
}

fn uitzenden(t: &mut Toestand) {
    let bericht = format!("data: {}\n\n", toestand_json(t));
    t.vensters
        .retain_mut(|c| c.write_all(bericht.as_bytes()).is_ok());
}

/// Ruimt gesloten vensters op en stopt de server als er een tijd geen venster is.
fn hartslag(st: &Server) {
    loop {
        thread::sleep(Duration::from_secs(5));
        let mut t = st.t();
        t.vensters
            .retain_mut(|c| c.write_all(b": \n\n").is_ok() && levend(c));
        let wacht_op_edge = t
            .venster_gestart
            .is_some_and(|s| s.elapsed() < Duration::from_secs(60));
        if !t.vensters.is_empty() || wacht_op_edge {
            t.leeg_sinds = None;
            continue;
        }
        if t.leeg_sinds.get_or_insert_with(Instant::now).elapsed() >= LEEG_STOP {
            // Met de toestand nog vergrendeld: een verzoek dat nu binnenkomt, mislukt
            // en het proces dat het stuurde, wordt zelf de nieuwe server.
            let _ = fs::remove_file(info_bestand());
            exit(0);
        }
    }
}

struct Verzoek {
    methode: String,
    pad: String,
    host: String,
    body: Vec<u8>,
}

fn lees(c: &TcpStream) -> io::Result<Option<Verzoek>> {
    let mut r = BufReader::new(c.take(1 << 17));
    let mut regel = String::new();
    r.read_line(&mut regel)?;
    let mut delen = regel.split_whitespace();
    let (Some(methode), Some(pad)) = (delen.next(), delen.next()) else {
        return Ok(None);
    };
    let (methode, pad) = (methode.to_string(), pad.to_string());
    let (mut host, mut lengte) = (String::new(), 0usize);
    loop {
        regel.clear();
        if r.read_line(&mut regel)? == 0 {
            return Ok(None);
        }
        let regel = regel.trim_end();
        if regel.is_empty() {
            break;
        }
        if let Some((k, v)) = regel.split_once(':') {
            match k.trim().to_ascii_lowercase().as_str() {
                "host" => host = v.trim().to_string(),
                "content-length" => lengte = v.trim().parse().unwrap_or(usize::MAX),
                _ => {}
            }
        }
    }
    if lengte > 1 << 16 {
        return Ok(None);
    }
    let mut body = vec![0; lengte];
    r.read_exact(&mut body)?;
    Ok(Some(Verzoek {
        methode,
        pad,
        host,
        body,
    }))
}

fn antwoord(
    mut c: &TcpStream,
    status: &str,
    soort: &str,
    extra: &[(&str, &str)],
    body: &[u8],
) -> io::Result<()> {
    let mut kop = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {soort}\r\nContent-Length: {}\r\n\
         Cache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\n\
         Referrer-Policy: no-referrer\r\nConnection: close\r\n",
        body.len()
    );
    for (k, v) in extra {
        kop += &format!("{k}: {v}\r\n");
    }
    kop += "\r\n";
    c.write_all(kop.as_bytes())?;
    c.write_all(body)
}

fn niet_gevonden(c: &TcpStream) -> io::Result<()> {
    antwoord(
        c,
        "404 Not Found",
        "text/plain; charset=utf-8",
        &[],
        b"Niet gevonden",
    )
}

fn verwerk(st: &Server, c: TcpStream) -> io::Result<()> {
    c.set_read_timeout(Some(Duration::from_secs(10)))?;
    c.set_write_timeout(Some(Duration::from_secs(10)))?;
    let Some(v) = lees(&c)? else { return Ok(()) };
    if v.host != st.host {
        return antwoord(&c, "403 Forbidden", "text/plain", &[], b"");
    }
    let Some(rest) = v
        .pad
        .strip_prefix('/')
        .and_then(|p| p.strip_prefix(st.sleutel.as_str()))
    else {
        return niet_gevonden(&c);
    };
    let rest = rest.split(['?', '#']).next().unwrap_or("");
    match (v.methode.as_str(), rest) {
        ("GET", "/") => antwoord(
            &c,
            "200 OK",
            "text/html; charset=utf-8",
            &[(
                "Content-Security-Policy",
                "default-src 'self'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; \
                 img-src 'self' data:; base-uri 'none'; form-action 'none'",
            )],
            SHELL.as_bytes(),
        ),
        ("GET", "/events") => {
            let mut t = st.t();
            let mut c = c;
            c.set_read_timeout(None)?;
            c.set_write_timeout(Some(Duration::from_secs(2)))?;
            let eerste = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-store\r\n\r\n\
                 data: {}\n\n",
                toestand_json(&t)
            );
            c.write_all(eerste.as_bytes())?;
            t.vensters.push(c);
            t.venster_gestart = None;
            t.leeg_sinds = None;
            Ok(())
        }
        ("GET", r) if r.starts_with("/doc/") => document(st, &c, &r[5..]),
        ("GET", r) if r.starts_with("/f/") => {
            let gevonden = bestand_voor(&st.t(), &r[3..]);
            let Some(p) = gevonden else {
                return niet_gevonden(&c);
            };
            let Ok(inhoud) = fs::read(&p) else {
                return niet_gevonden(&c);
            };
            antwoord(
                &c,
                "200 OK",
                soort(&p),
                &[(
                    "Content-Security-Policy",
                    "sandbox; default-src 'none'; img-src * data:; style-src 'unsafe-inline'",
                )],
                &inhoud,
            )
        }
        ("POST", "/open") => {
            let pad = PathBuf::from(String::from_utf8_lossy(&v.body).into_owned());
            if !pad.is_file() {
                return niet_gevonden(&c);
            }
            let r = open(st, &pad);
            antwoord(&c, "200 OK", "text/plain", &[], r.as_bytes())
        }
        ("POST", "/open-f") => {
            // Een link naar een ander .md-bestand: als nieuw tabblad openen.
            let doel = String::from_utf8_lossy(&v.body);
            let voor = format!("/{}/f/", st.sleutel);
            let gevonden = doel
                .strip_prefix(&voor)
                .and_then(|r| bestand_voor(&st.t(), r));
            match gevonden.filter(|p| is_markdown(p)) {
                Some(p) => {
                    open(st, &p);
                    antwoord(&c, "200 OK", "text/plain", &[], b"tab")
                }
                None => niet_gevonden(&c),
            }
        }
        ("POST", r) if r.starts_with("/close/") => {
            let id: u32 = r[7..].parse().unwrap_or(0);
            let mut t = st.t();
            t.docs.retain(|d| d.id != id);
            if t.focus == Some(id) {
                t.focus = None;
            }
            uitzenden(&mut t);
            drop(t);
            antwoord(&c, "200 OK", "text/plain", &[], b"")
        }
        _ => niet_gevonden(&c),
    }
}

fn document(st: &Server, c: &TcpStream, id: &str) -> io::Result<()> {
    let gevonden = {
        let t = st.t();
        id.parse::<u32>().ok().and_then(|id| {
            let d = t.docs.iter().find(|d| d.id == id)?;
            let map = d.pad.parent()?.strip_prefix(&d.wortel).ok()?;
            let mut base = format!("/{}/f/{id}/", st.sleutel);
            for deel in map.iter() {
                base += &pct(&deel.to_string_lossy());
                base += "/";
            }
            Some((d.pad.clone(), base))
        })
    };
    let Some((pad, base)) = gevonden else {
        return niet_gevonden(c);
    };
    let nonce = win::hex(&win::willekeurig());
    let csp = format!(
        "default-src 'none'; script-src 'nonce-{nonce}'; style-src 'unsafe-inline'; \
         img-src * data: blob:; font-src 'self' data:; media-src *; frame-src 'self'; \
         base-uri 'self'; form-action 'none'"
    );
    match pagina(&pad, &base, Some(&nonce)) {
        Ok(html) => antwoord(
            c,
            "200 OK",
            "text/html; charset=utf-8",
            &[("Content-Security-Policy", &csp)],
            html.as_bytes(),
        ),
        Err(e) => {
            let tekst = format!("Kan {} niet openen: {e}", toon_pad(&pad));
            antwoord(
                c,
                "404 Not Found",
                "text/plain; charset=utf-8",
                &[],
                tekst.as_bytes(),
            )
        }
    }
}

/// `<id>/<relatief pad>` naar een bestand binnen de wortel van dat document.
fn bestand_voor(t: &Toestand, rest: &str) -> Option<PathBuf> {
    let (id, rel) = rest.split_once('/')?;
    let id: u32 = id.parse().ok()?;
    let d = t.docs.iter().find(|d| d.id == id)?;
    let rel = pct_decode(rel)?;
    let mut p = d.wortel.clone();
    for deel in rel.split('/') {
        if deel.contains([':', '\\']) {
            return None; // geen stationsletters of andere absolute paden
        }
        if !deel.is_empty() && deel != "." {
            p.push(deel);
        }
    }
    let p = fs::canonicalize(p).ok()?;
    (p.starts_with(&d.wortel) && p.is_file()).then_some(p)
}

fn is_markdown(p: &Path) -> bool {
    p.extension().and_then(|e| e.to_str()).is_some_and(|e| {
        ["md", "markdown", "mdown", "mkd"].contains(&e.to_ascii_lowercase().as_str())
    })
}

fn soort(p: &Path) -> &'static str {
    let ext = p
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "svg" => "image/svg+xml",
        "webp" => "image/webp",
        "avif" => "image/avif",
        "bmp" => "image/bmp",
        "ico" => "image/x-icon",
        "pdf" => "application/pdf",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        "mp3" => "audio/mpeg",
        "txt" | "log" | "csv" => "text/plain; charset=utf-8",
        _ if is_markdown(p) => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

fn pct_decode(s: &str) -> Option<String> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            let h = std::str::from_utf8(b.get(i + 1..i + 3)?).ok()?;
            out.push(u8::from_str_radix(h, 16).ok()?);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

fn json(s: &str) -> String {
    let mut out = String::from("\"");
    for ch in s.chars() {
        match ch {
            '"' => out += "\\\"",
            '\\' => out += "\\\\",
            '<' => out += "\\u003c",
            c if (c as u32) < 0x20 => out += &format!("\\u{:04x}", c as u32),
            c => out.push(c),
        }
    }
    out + "\""
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decode_en_json() {
        assert_eq!(pct_decode("a%20b/%C3%A9").as_deref(), Some("a b/é"));
        assert_eq!(pct_decode("%zz"), None);
        assert_eq!(json("C:\\a \"b\"\n<"), r#""C:\\a \"b\"\u000a\u003c""#);
    }

    #[test]
    fn alleen_bestanden_binnen_de_wortel() {
        let tmp = env::temp_dir().join(format!("md-view-test-{}", std::process::id()));
        let docs = tmp.join("repo").join("docs");
        fs::create_dir_all(&docs).unwrap();
        fs::create_dir_all(tmp.join("repo").join(".git")).unwrap();
        fs::write(docs.join("a.md"), "# a").unwrap();
        fs::write(tmp.join("repo").join("plaatje.png"), "x").unwrap();
        fs::write(tmp.join("geheim.txt"), "x").unwrap();
        let pad = fs::canonicalize(docs.join("a.md")).unwrap();
        let t = Toestand {
            docs: vec![Doc {
                id: 1,
                wortel: wortel(&pad),
                pad,
                versie: 0,
            }],
            ..Default::default()
        };
        assert!(bestand_voor(&t, "1/docs/a.md").is_some());
        assert!(bestand_voor(&t, "1/docs/../plaatje.png").is_some());
        assert!(bestand_voor(&t, "1/../geheim.txt").is_none());
        assert!(bestand_voor(&t, "1/%2E%2E/geheim.txt").is_none());
        let abs = pct(&tmp.join("geheim.txt").to_string_lossy());
        assert!(bestand_voor(&t, &format!("1/{abs}")).is_none());
        assert!(bestand_voor(&t, "2/docs/a.md").is_none());
        let _ = fs::remove_dir_all(&tmp);
    }
}

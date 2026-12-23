//! Sending G-code to a printer on the network: Klipper (Moonraker, as used by Mainsail and
//! Fluidd), OctoPrint and Duet/RepRapFirmware over HTTP/1.1 (or HTTPS for hosts behind a TLS
//! proxy), and Bambu Lab printers in LAN mode: the file goes over implicit FTPS (port 990), the
//! print is started with an MQTT message over TLS (port 8883), both signed in with the
//! printer's access code.

use serde::{Deserialize, Serialize};
use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum HostKind {
    Moonraker,
    OctoPrint,
    Duet,
    Bambu,
}

impl HostKind {
    pub const ALL: [HostKind; 4] = [HostKind::Moonraker, HostKind::OctoPrint, HostKind::Duet, HostKind::Bambu];
    pub fn name(&self) -> &'static str {
        match self {
            HostKind::Moonraker => "Klipper (Moonraker / Mainsail / Fluidd)",
            HostKind::OctoPrint => "OctoPrint",
            HostKind::Duet => "Duet / RepRapFirmware",
            HostKind::Bambu => "Bambu Lab (LAN-Modus)",
        }
    }
    /// What the key field means for this host.
    pub fn key_label(&self) -> &'static str {
        match self {
            HostKind::Moonraker => "API-Schlüssel (optional)",
            HostKind::OctoPrint => "API-Schlüssel",
            HostKind::Duet => "Passwort (optional)",
            HostKind::Bambu => "Zugangscode (Drucker ▸ Einstellungen ▸ LAN-Modus)",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Connection {
    pub kind: HostKind,
    /// "192.168.1.50", "m1pro.local:7125" or "http://octopi.local"
    pub host: String,
    /// OctoPrint/Moonraker API key, or the Duet password
    pub key: String,
    /// start printing right after the upload
    pub start: bool,
    /// Bambu Lab: the printer's serial number (Drucker ▸ Einstellungen ▸ Gerät), which names
    /// its MQTT topics
    pub serial: String,
}

impl Default for Connection {
    fn default() -> Self {
        Connection { kind: HostKind::Moonraker, host: String::new(), key: String::new(), start: true, serial: String::new() }
    }
}

struct Target {
    host: String,
    port: u16,
    /// path prefix without a trailing slash ("" or "/octoprint")
    base: String,
    /// https://
    tls: bool,
}

// ---------------------------------------------------------------- TLS

/// Client settings that check the server against the system's trusted certificates (HTTPS).
/// ring has no post-quantum key exchange (aws-lc-rs would, but needs a C/CMake toolchain); for
/// printers on the local network classic key exchange is fine.
#[allow(deprecated)]
fn tls_verified() -> Result<Arc<rustls::ClientConfig>, String> {
    static CFG: OnceLock<Result<Arc<rustls::ClientConfig>, String>> = OnceLock::new();
    CFG.get_or_init(|| {
        let mut roots = rustls::RootCertStore::empty();
        let found = rustls_native_certs::load_native_certs();
        for c in found.certs {
            let _ = roots.add(c);
        }
        if roots.is_empty() {
            return Err("Keine vertrauenswürdigen Zertifikate im System gefunden.".into());
        }
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let cfg = rustls::ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .map_err(|e| e.to_string())?
            .with_root_certificates(roots)
            .with_no_client_auth();
        Ok(Arc::new(cfg))
    })
    .clone()
}

/// Accepts the printer's own certificate. Bambu printers present a certificate of the maker's
/// private CA with the serial number as name, which no system trusts; on the local network the
/// access code is what authenticates. One shared configuration, so the FTPS data connection
/// resumes the control connection's TLS session (the printer requires that).
mod lan_tls {
    use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
    use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
    use rustls::{DigitallySignedStruct, SignatureScheme};
    use std::sync::{Arc, OnceLock};

    #[derive(Debug)]
    struct AnyCert(Arc<rustls::crypto::CryptoProvider>);

    impl ServerCertVerifier for AnyCert {
        fn verify_server_cert(&self, _: &CertificateDer<'_>, _: &[CertificateDer<'_>], _: &ServerName<'_>, _: &[u8], _: UnixTime) -> Result<ServerCertVerified, rustls::Error> {
            Ok(ServerCertVerified::assertion())
        }
        fn verify_tls12_signature(&self, m: &[u8], c: &CertificateDer<'_>, d: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, rustls::Error> {
            rustls::crypto::verify_tls12_signature(m, c, d, &self.0.signature_verification_algorithms)
        }
        fn verify_tls13_signature(&self, m: &[u8], c: &CertificateDer<'_>, d: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, rustls::Error> {
            rustls::crypto::verify_tls13_signature(m, c, d, &self.0.signature_verification_algorithms)
        }
        fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
            self.0.signature_verification_algorithms.supported_schemes()
        }
    }

    #[allow(deprecated)]
    pub fn config() -> Arc<rustls::ClientConfig> {
        static CFG: OnceLock<Arc<rustls::ClientConfig>> = OnceLock::new();
        CFG.get_or_init(|| {
            let provider = Arc::new(rustls::crypto::ring::default_provider());
            let cfg = rustls::ClientConfig::builder_with_provider(provider.clone())
                .with_safe_default_protocol_versions()
                .expect("TLS versions")
                .dangerous()
                .with_custom_certificate_verifier(Arc::new(AnyCert(provider)))
                .with_no_client_auth();
            Arc::new(cfg)
        })
        .clone()
    }
}

/// A plain or TLS connection.
enum Conn {
    Plain(TcpStream),
    Tls(Box<rustls::StreamOwned<rustls::ClientConnection, TcpStream>>),
}

impl Read for Conn {
    fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> {
        match self {
            Conn::Plain(s) => s.read(b),
            Conn::Tls(s) => match s.read(b) {
                // a peer that closes without close_notify (common on embedded servers): end
                Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => Ok(0),
                r => r,
            },
        }
    }
}

impl Write for Conn {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        match self {
            Conn::Plain(s) => s.write(b),
            Conn::Tls(s) => s.write(b),
        }
    }
    fn flush(&mut self) -> std::io::Result<()> {
        match self {
            Conn::Plain(s) => s.flush(),
            Conn::Tls(s) => s.flush(),
        }
    }
}

impl Conn {
    /// Ends a TLS stream properly (close_notify), then the socket's sending side.
    fn finish(&mut self) {
        match self {
            Conn::Plain(s) => {
                let _ = s.shutdown(std::net::Shutdown::Write);
            }
            Conn::Tls(s) => {
                s.conn.send_close_notify();
                let _ = s.flush();
                let _ = s.sock.shutdown(std::net::Shutdown::Write);
            }
        }
    }
}

fn tcp(host: &str, port: u16, timeout: Duration) -> Result<TcpStream, String> {
    let addr = (host, port).to_socket_addrs().map_err(|e| format!("Drucker „{}“ nicht gefunden: {}", host, e))?.next().ok_or_else(|| format!("Drucker „{}“ nicht gefunden.", host))?;
    let sock = TcpStream::connect_timeout(&addr, Duration::from_secs(5)).map_err(|e| format!("Keine Verbindung zu {}:{}: {}", host, port, e))?;
    sock.set_read_timeout(Some(timeout)).ok();
    sock.set_write_timeout(Some(timeout)).ok();
    Ok(sock)
}

fn tls_wrap(sock: TcpStream, host: &str, cfg: Arc<rustls::ClientConfig>) -> Result<Conn, String> {
    let name = rustls::pki_types::ServerName::try_from(host.to_string()).map_err(|_| format!("Ungültiger Rechnername „{}“.", host))?;
    let conn = rustls::ClientConnection::new(cfg, name).map_err(|e| format!("TLS: {}", e))?;
    let mut s = rustls::StreamOwned::new(conn, sock);
    // the handshake now, so certificate and protocol errors are reported as such
    while s.conn.is_handshaking() {
        s.conn.complete_io(&mut s.sock).map_err(|e| format!("TLS-Verbindung zu {} fehlgeschlagen: {}", host, e))?;
    }
    Ok(Conn::Tls(Box::new(s)))
}

fn parse_host(s: &str) -> Result<Target, String> {
    let s = s.trim();
    if s.is_empty() {
        return Err("Keine Adresse des Druckers angegeben.".into());
    }
    let tls = s.starts_with("https://");
    let default_port = if tls { 443 } else { 80 };
    let s = s.strip_prefix("https://").or_else(|| s.strip_prefix("http://")).unwrap_or(s);
    let (hp, base) = match s.find('/') {
        Some(i) => (&s[..i], s[i..].trim_end_matches('/').to_string()),
        None => (s, String::new()),
    };
    let (host, port) = if let Some(rest) = hp.strip_prefix('[') {
        // [IPv6]:port
        let end = rest.find(']').ok_or("Ungültige IPv6-Adresse.")?;
        let port = rest[end + 1..].strip_prefix(':').map(|p| p.parse::<u16>().map_err(|_| "Ungültiger Port.".to_string())).transpose()?;
        (rest[..end].to_string(), port.unwrap_or(default_port))
    } else {
        match hp.rsplit_once(':') {
            Some((h, p)) => (h.to_string(), p.parse::<u16>().map_err(|_| format!("Ungültiger Port „{}“.", p))?),
            None => (hp.to_string(), default_port),
        }
    };
    if host.is_empty() {
        return Err("Keine Adresse des Druckers angegeben.".into());
    }
    Ok(Target { host, port, base, tls })
}

struct Response {
    status: u16,
    body: Vec<u8>,
}

impl Response {
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
    fn ok(&self) -> bool {
        (200..300).contains(&self.status)
    }
}

fn dechunk(mut b: &[u8]) -> Vec<u8> {
    let mut out = vec![];
    while let Some(nl) = b.windows(2).position(|w| w == b"\r\n") {
        let line = String::from_utf8_lossy(&b[..nl]);
        let size = usize::from_str_radix(line.split(';').next().unwrap_or("").trim(), 16).unwrap_or(0);
        b = &b[nl + 2..];
        if size == 0 || size > b.len() {
            break;
        }
        out.extend_from_slice(&b[..size]);
        b = &b[(size + 2).min(b.len())..];
    }
    out
}

fn request(t: &Target, method: &str, path: &str, headers: &[(&str, String)], body: &[u8], timeout: Duration) -> Result<Response, String> {
    let tcp_sock = tcp(&t.host, t.port, timeout)?;
    let mut sock = if t.tls { tls_wrap(tcp_sock, &t.host, tls_verified()?)? } else { Conn::Plain(tcp_sock) };
    let default_port = if t.tls { 443 } else { 80 };
    let host_hdr = if t.port == default_port { t.host.clone() } else { format!("{}:{}", t.host, t.port) };
    let mut head = format!("{} {}{} HTTP/1.1\r\nHost: {}\r\nUser-Agent: SolidWork\r\nAccept: */*\r\nConnection: close\r\nContent-Length: {}\r\n", method, t.base, path, host_hdr, body.len());
    for (k, v) in headers {
        head.push_str(&format!("{}: {}\r\n", k, v));
    }
    head.push_str("\r\n");
    sock.write_all(head.as_bytes()).map_err(|e| format!("Senden fehlgeschlagen: {}", e))?;
    for chunk in body.chunks(64 * 1024) {
        sock.write_all(chunk).map_err(|e| format!("Senden fehlgeschlagen: {}", e))?;
    }
    sock.flush().ok();
    let mut raw = vec![];
    sock.read_to_end(&mut raw).map_err(|e| format!("Keine Antwort vom Drucker: {}", e))?;
    let split = raw.windows(4).position(|w| w == b"\r\n\r\n").ok_or("Ungültige Antwort vom Drucker.")?;
    let head = String::from_utf8_lossy(&raw[..split]).into_owned();
    let mut lines = head.lines();
    let status = lines.next().and_then(|l| l.split_whitespace().nth(1)).and_then(|c| c.parse::<u16>().ok()).ok_or("Ungültige Antwort vom Drucker.")?;
    let chunked = lines.any(|l| {
        let l = l.to_ascii_lowercase();
        l.starts_with("transfer-encoding:") && l.contains("chunked")
    });
    let rest = &raw[split + 4..];
    let body = if chunked { dechunk(rest) } else { rest.to_vec() };
    Ok(Response { status, body })
}

fn urlenc(s: &str) -> String {
    let mut o = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            o.push(b as char);
        } else {
            o.push_str(&format!("%{:02X}", b));
        }
    }
    o
}

/// A file name every host accepts.
pub fn safe_name(name: &str) -> String {
    let mut n: String = name.chars().map(|c| if c.is_ascii_alphanumeric() || "._-".contains(c) { c } else { '_' }).collect();
    if !n.to_ascii_lowercase().ends_with(".gcode") {
        n.push_str(".gcode");
    }
    n
}

fn multipart(fields: &[(&str, &str)], file_name: &str, data: &[u8]) -> (String, Vec<u8>) {
    let boundary = format!("----SolidWork{:016x}", data.len() as u64 ^ 0x5D3A_91C7_0B4E_22F1);
    let mut b = vec![];
    b.extend_from_slice(format!("--{}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{}\"\r\nContent-Type: application/octet-stream\r\n\r\n", boundary, file_name).as_bytes());
    b.extend_from_slice(data);
    b.extend_from_slice(b"\r\n");
    for (k, v) in fields {
        b.extend_from_slice(format!("--{}\r\nContent-Disposition: form-data; name=\"{}\"\r\n\r\n{}\r\n", boundary, k, v).as_bytes());
    }
    b.extend_from_slice(format!("--{}--\r\n", boundary).as_bytes());
    (format!("multipart/form-data; boundary={}", boundary), b)
}

fn short(s: &str) -> String {
    let s = s.trim();
    let mut o: String = s.chars().take(160).collect();
    if s.chars().count() > 160 {
        o.push('…');
    }
    o
}

fn fail(what: &str, r: &Response) -> String {
    let hint = match r.status {
        401 | 403 => " – API-Schlüssel oder Passwort prüfen.",
        404 => " – stimmt die Art des Druckers (Klipper/OctoPrint/Duet) und die Adresse?",
        409 => " – der Drucker druckt gerade oder ist nicht bereit.",
        413 => " – die Datei ist für den Drucker zu groß (Upload-Grenze erhöhen).",
        _ => "",
    };
    format!("{}: HTTP {}{} {}", what, r.status, hint, short(&r.text()))
}

/// Asks the printer who it is. Ok carries a short description.
pub fn test(c: &Connection) -> Result<String, String> {
    if c.kind == HostKind::Bambu {
        let b = bambu::Printer::of(c)?;
        b.mqtt(None)?;
        return Ok(format!("Bambu-Drucker {} erreichbar, Anmeldung mit dem Zugangscode erfolgreich", b.serial));
    }
    let t = parse_host(&c.host)?;
    let to = Duration::from_secs(8);
    match c.kind {
        HostKind::Moonraker => {
            let mut h = vec![];
            if !c.key.is_empty() {
                h.push(("X-Api-Key", c.key.clone()));
            }
            let r = request(&t, "GET", "/printer/info", &h, &[], to)?;
            if !r.ok() {
                return Err(fail("Moonraker antwortet nicht wie erwartet", &r));
            }
            let v: serde_json::Value = serde_json::from_slice(&r.body).unwrap_or_default();
            let res = &v["result"];
            let state = res["state"].as_str().unwrap_or("?");
            let host = res["hostname"].as_str().unwrap_or(&t.host);
            let ver = res["software_version"].as_str().unwrap_or("");
            Ok(format!("Klipper auf „{}“ – Zustand: {}{}", host, state, if ver.is_empty() { String::new() } else { format!(" ({})", ver) }))
        }
        HostKind::OctoPrint => {
            if c.key.is_empty() {
                return Err("OctoPrint braucht einen API-Schlüssel (OctoPrint ▸ Einstellungen ▸ Application Keys).".into());
            }
            let r = request(&t, "GET", "/api/version", &[("X-Api-Key", c.key.clone())], &[], to)?;
            if !r.ok() {
                return Err(fail("OctoPrint antwortet nicht wie erwartet", &r));
            }
            let v: serde_json::Value = serde_json::from_slice(&r.body).unwrap_or_default();
            Ok(format!("OctoPrint {} erreichbar", v["text"].as_str().or(v["server"].as_str()).unwrap_or("")).trim().to_string())
        }
        HostKind::Duet => {
            let r = request(&t, "GET", &format!("/rr_connect?password={}", urlenc(&c.key)), &[], &[], to)?;
            if r.ok() {
                let v: serde_json::Value = serde_json::from_slice(&r.body).unwrap_or_default();
                if v["err"].as_i64().unwrap_or(0) != 0 {
                    return Err("Duet: falsches Passwort.".into());
                }
                let _ = request(&t, "GET", "/rr_disconnect", &session_hdr(&v), &[], to);
                return Ok(format!("Duet (RepRapFirmware{}) erreichbar", v["boardType"].as_str().map(|b| format!(", {}", b)).unwrap_or_default()));
            }
            // Duet 3 with a single-board computer (DSF)
            let r = request(&t, "GET", &format!("/machine/connect?password={}", urlenc(&c.key)), &[], &[], to)?;
            if r.ok() {
                return Ok("Duet 3 (DSF) erreichbar".into());
            }
            Err(fail("Duet antwortet nicht wie erwartet", &r))
        }
        HostKind::Bambu => unreachable!(),
    }
}

fn session_hdr(v: &serde_json::Value) -> Vec<(&'static str, String)> {
    match v["sessionKey"].as_i64() {
        Some(k) => vec![("X-Session-Key", k.to_string())],
        None => vec![],
    }
}

/// Uploads G-code under `name` and, if `c.start`, starts the print. Ok carries a message.
pub fn send(c: &Connection, name: &str, gcode: &[u8]) -> Result<String, String> {
    let name = safe_name(name);
    if c.kind == HostKind::Bambu {
        let b = bambu::Printer::of(c)?;
        b.upload(&name, gcode)?;
        if c.start {
            b.mqtt(Some(&bambu::print_file(&name)))?;
            return Ok(format!("„{}“ an den Bambu-Drucker gesendet und Druck gestartet.", name));
        }
        return Ok(format!("„{}“ auf die Speicherkarte des Bambu-Druckers geladen.", name));
    }
    let t = parse_host(&c.host)?;
    // large files over Wi-Fi: allow a few minutes
    let to = Duration::from_secs(60 + (gcode.len() / (100 * 1024)) as u64);
    let started = if c.start { " und Druck gestartet" } else { "" };
    match c.kind {
        HostKind::Moonraker => {
            let start = if c.start { "true" } else { "false" };
            let (ct, body) = multipart(&[("root", "gcodes"), ("print", start)], &name, gcode);
            let mut h = vec![("Content-Type", ct)];
            if !c.key.is_empty() {
                h.push(("X-Api-Key", c.key.clone()));
            }
            let r = request(&t, "POST", "/server/files/upload", &h, &body, to)?;
            if !r.ok() {
                return Err(fail("Upload zu Klipper fehlgeschlagen", &r));
            }
            let v: serde_json::Value = serde_json::from_slice(&r.body).unwrap_or_default();
            if c.start && v["print_started"].as_bool() == Some(false) {
                return Ok(format!("„{}“ hochgeladen – der Druck konnte nicht starten (Drucker beschäftigt oder nicht bereit).", name));
            }
            Ok(format!("„{}“ an Klipper gesendet{}.", name, started))
        }
        HostKind::OctoPrint => {
            if c.key.is_empty() {
                return Err("OctoPrint braucht einen API-Schlüssel.".into());
            }
            let flag = if c.start { "true" } else { "false" };
            let (ct, body) = multipart(&[("select", flag), ("print", flag)], &name, gcode);
            let r = request(&t, "POST", "/api/files/local", &[("Content-Type", ct), ("X-Api-Key", c.key.clone())], &body, to)?;
            if !r.ok() {
                return Err(fail("Upload zu OctoPrint fehlgeschlagen", &r));
            }
            Ok(format!("„{}“ an OctoPrint gesendet{}.", name, started))
        }
        HostKind::Duet => {
            let path = format!("0:/gcodes/{}", name);
            let short_to = Duration::from_secs(8);
            let r = request(&t, "GET", &format!("/rr_connect?password={}", urlenc(&c.key)), &[], &[], short_to)?;
            if r.ok() {
                let v: serde_json::Value = serde_json::from_slice(&r.body).unwrap_or_default();
                if v["err"].as_i64().unwrap_or(0) != 0 {
                    return Err("Duet: falsches Passwort.".into());
                }
                let mut h = session_hdr(&v);
                h.push(("Content-Type", "application/octet-stream".into()));
                let r = request(&t, "POST", &format!("/rr_upload?name={}", urlenc(&path)), &h, gcode, to)?;
                let res: serde_json::Value = serde_json::from_slice(&r.body).unwrap_or_default();
                if !r.ok() || res["err"].as_i64().unwrap_or(0) != 0 {
                    return Err(fail("Upload zur Duet fehlgeschlagen", &r));
                }
                if c.start {
                    let g = format!("M32 \"{}\"", path);
                    let r = request(&t, "GET", &format!("/rr_gcode?gcode={}", urlenc(&g)), &session_hdr(&v), &[], short_to)?;
                    if !r.ok() {
                        return Err(fail("Hochgeladen, aber der Druck startete nicht", &r));
                    }
                }
                let _ = request(&t, "GET", "/rr_disconnect", &session_hdr(&v), &[], short_to);
                return Ok(format!("„{}“ an die Duet gesendet{}.", name, started));
            }
            // DSF (Duet 3 + single-board computer)
            let r = request(&t, "GET", &format!("/machine/connect?password={}", urlenc(&c.key)), &[], &[], short_to)?;
            if !r.ok() {
                return Err(fail("Duet antwortet nicht", &r));
            }
            let v: serde_json::Value = serde_json::from_slice(&r.body).unwrap_or_default();
            let mut h = vec![];
            if let Some(k) = v["sessionKey"].as_str() {
                h.push(("X-Session-Key", k.to_string()));
            }
            let mut hu = h.clone();
            hu.push(("Content-Type", "application/octet-stream".into()));
            let r = request(&t, "PUT", &format!("/machine/file/{}", urlenc(&path)), &hu, gcode, to)?;
            if !r.ok() {
                return Err(fail("Upload zur Duet fehlgeschlagen", &r));
            }
            if c.start {
                let mut hc = h.clone();
                hc.push(("Content-Type", "text/plain".into()));
                let r = request(&t, "POST", "/machine/code", &hc, format!("M32 \"{}\"", path).as_bytes(), short_to)?;
                if !r.ok() {
                    return Err(fail("Hochgeladen, aber der Druck startete nicht", &r));
                }
            }
            let _ = request(&t, "GET", "/machine/disconnect", &h, &[], short_to);
            Ok(format!("„{}“ an die Duet gesendet{}.", name, started))
        }
        HostKind::Bambu => unreachable!(),
    }
}

/// Runs one G-code command on the printer right away (e.g. baby-stepping the Z offset
/// during the first layer).
pub fn run_gcode(c: &Connection, cmd: &str) -> Result<String, String> {
    if c.kind == HostKind::Bambu {
        bambu::Printer::of(c)?.mqtt(Some(&bambu::gcode_line(cmd)))?;
        return Ok(format!("„{}“ gesendet.", cmd));
    }
    let t = parse_host(&c.host)?;
    let to = Duration::from_secs(10);
    let r = match c.kind {
        HostKind::Moonraker => {
            let mut h = vec![];
            if !c.key.is_empty() {
                h.push(("X-Api-Key", c.key.clone()));
            }
            request(&t, "POST", &format!("/printer/gcode/script?script={}", urlenc(cmd)), &h, &[], to)?
        }
        HostKind::OctoPrint => {
            if c.key.is_empty() {
                return Err("OctoPrint braucht einen API-Schlüssel.".into());
            }
            let body = serde_json::json!({ "commands": [cmd] }).to_string();
            request(&t, "POST", "/api/printer/command", &[("X-Api-Key", c.key.clone()), ("Content-Type", "application/json".into())], body.as_bytes(), to)?
        }
        HostKind::Duet => {
            let r = request(&t, "GET", &format!("/rr_connect?password={}", urlenc(&c.key)), &[], &[], to)?;
            let v: serde_json::Value = serde_json::from_slice(&r.body).unwrap_or_default();
            let r = request(&t, "GET", &format!("/rr_gcode?gcode={}", urlenc(cmd)), &session_hdr(&v), &[], to)?;
            let _ = request(&t, "GET", "/rr_disconnect", &session_hdr(&v), &[], to);
            r
        }
        HostKind::Bambu => unreachable!(),
    };
    if r.ok() {
        Ok(format!("„{}“ gesendet.", cmd))
    } else {
        Err(fail(&format!("„{}“ abgelehnt", cmd), &r))
    }
}

/// Bambu Lab printers in LAN mode.
pub mod bambu {
    use super::*;

    /// User name of the LAN mode (FTPS and MQTT).
    const USER: &str = "bblp";

    pub struct Printer {
        pub host: String,
        pub code: String,
        pub serial: String,
    }

    impl Printer {
        pub fn of(c: &Connection) -> Result<Printer, String> {
            let host = c.host.trim().trim_start_matches("ftps://").trim_start_matches("mqtts://").trim_end_matches('/').to_string();
            if host.is_empty() {
                return Err("Die IP-Adresse des Bambu-Druckers angeben (Drucker ▸ Einstellungen ▸ Netzwerk).".into());
            }
            if c.key.trim().is_empty() {
                return Err("Den Zugangscode des LAN-Modus angeben (Drucker ▸ Einstellungen ▸ LAN-Modus).".into());
            }
            if c.serial.trim().is_empty() {
                return Err("Die Seriennummer des Druckers angeben (Drucker ▸ Einstellungen ▸ Gerät).".into());
            }
            Ok(Printer { host, code: c.key.trim().to_string(), serial: c.serial.trim().to_uppercase() })
        }

        /// Signs in over MQTT and, with a message, publishes it on the printer's request topic.
        pub fn mqtt(&self, msg: Option<&str>) -> Result<(), String> {
            let sock = tcp(&self.host, 8883, Duration::from_secs(10))?;
            let mut s = tls_wrap(sock, &self.host, lan_tls::config())?;
            let id = format!("solidwork-{:08x}", std::process::id() ^ (std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.subsec_nanos()).unwrap_or(0)));
            s.write_all(&mqtt_connect(&id, USER, &self.code)).map_err(|e| format!("MQTT: {}", e))?;
            s.flush().ok();
            let mut ack = [0u8; 4];
            s.read_exact(&mut ack).map_err(|e| format!("MQTT: keine Antwort des Druckers ({})", e))?;
            if ack[0] != 0x20 {
                return Err("MQTT: unerwartete Antwort des Druckers.".into());
            }
            match ack[3] {
                0 => {}
                4 | 5 => return Err("Der Drucker lehnt die Anmeldung ab: Zugangscode prüfen (er ändert sich beim Aus- und Einschalten des LAN-Modus).".into()),
                rc => return Err(format!("MQTT: Anmeldung abgelehnt (Code {}).", rc)),
            }
            if let Some(m) = msg {
                s.write_all(&mqtt_publish(&format!("device/{}/request", self.serial), m.as_bytes())).map_err(|e| format!("MQTT: {}", e))?;
            }
            s.write_all(&[0xE0, 0x00]).ok();
            s.flush().ok();
            s.finish();
            Ok(())
        }

        /// Stores a file in the root of the printer's SD card over implicit FTPS.
        pub fn upload(&self, name: &str, data: &[u8]) -> Result<(), String> {
            let to = Duration::from_secs(30 + (data.len() / (200 * 1024)) as u64);
            let mut ctl = Ftp { s: tls_wrap(tcp(&self.host, 990, to)?, &self.host, lan_tls::config())? };
            ctl.expect(&[220])?;
            ctl.cmd(&format!("USER {}", USER), &[331, 230])?;
            ctl.cmd(&format!("PASS {}", self.code), &[230]).map_err(|e| if e.contains("530") { "FTPS: Zugangscode falsch.".to_string() } else { e })?;
            ctl.cmd("TYPE I", &[200])?;
            ctl.cmd("PBSZ 0", &[200])?;
            ctl.cmd("PROT P", &[200])?;
            let pasv = ctl.cmd("PASV", &[227])?;
            let port = pasv_port(&pasv).ok_or("FTPS: der Drucker nennt keinen Datenanschluss.")?;
            // the data connection goes to the printer's address (not the one in the reply,
            // which may be an internal one)
            let data_sock = tcp(&self.host, port, to)?;
            ctl.send(&format!("STOR /{}", name))?;
            ctl.expect(&[125, 150])?;
            let mut d = tls_wrap(data_sock, &self.host, lan_tls::config())?;
            for chunk in data.chunks(64 * 1024) {
                d.write_all(chunk).map_err(|e| format!("FTPS: Senden fehlgeschlagen: {}", e))?;
            }
            d.flush().map_err(|e| format!("FTPS: {}", e))?;
            d.finish();
            drop(d);
            ctl.expect(&[226, 250])?;
            let _ = ctl.cmd("QUIT", &[221]);
            Ok(())
        }
    }

    /// The MQTT command that prints a G-code file from the SD card.
    pub fn print_file(name: &str) -> String {
        serde_json::json!({ "print": { "sequence_id": "0", "command": "gcode_file", "param": format!("/sdcard/{}", name) } }).to_string()
    }

    /// The MQTT command that runs one G-code line.
    pub fn gcode_line(cmd: &str) -> String {
        serde_json::json!({ "print": { "sequence_id": "0", "command": "gcode_line", "param": format!("{}\n", cmd.trim()) } }).to_string()
    }

    struct Ftp {
        s: Conn,
    }

    impl Ftp {
        fn send(&mut self, line: &str) -> Result<(), String> {
            self.s.write_all(format!("{}\r\n", line).as_bytes()).map_err(|e| format!("FTPS: {}", e))?;
            self.s.flush().map_err(|e| format!("FTPS: {}", e))
        }
        /// Reads one (possibly multi-line) reply; Ok when its code is one of `ok`.
        fn expect(&mut self, ok: &[u16]) -> Result<String, String> {
            let mut all = String::new();
            loop {
                let mut line = vec![];
                let mut b = [0u8; 1];
                loop {
                    let n = self.s.read(&mut b).map_err(|e| format!("FTPS: keine Antwort ({})", e))?;
                    if n == 0 {
                        return Err("FTPS: der Drucker hat die Verbindung beendet.".into());
                    }
                    if b[0] == b'\n' {
                        break;
                    }
                    line.push(b[0]);
                }
                let l = String::from_utf8_lossy(&line).trim_end().to_string();
                all.push_str(&l);
                all.push('\n');
                // the last line of a reply: three digits and a space
                if l.len() >= 4 && l.as_bytes()[..3].iter().all(|c| c.is_ascii_digit()) && l.as_bytes()[3] == b' ' {
                    let code: u16 = l[..3].parse().unwrap_or(0);
                    return if ok.contains(&code) { Ok(all) } else { Err(format!("FTPS: {}", l)) };
                }
            }
        }
        fn cmd(&mut self, line: &str, ok: &[u16]) -> Result<String, String> {
            self.send(line)?;
            self.expect(ok)
        }
    }

    /// The port of a "227 Entering Passive Mode (h1,h2,h3,h4,p1,p2)" reply.
    pub fn pasv_port(reply: &str) -> Option<u16> {
        let a = reply.find('(')?;
        let b = reply[a..].find(')')? + a;
        let n: Vec<u16> = reply[a + 1..b].split(',').filter_map(|x| x.trim().parse().ok()).collect();
        (n.len() == 6).then(|| n[4] * 256 + n[5])
    }

    fn mqtt_len(mut n: usize, out: &mut Vec<u8>) {
        loop {
            let mut b = (n % 128) as u8;
            n /= 128;
            if n > 0 {
                b |= 0x80;
            }
            out.push(b);
            if n == 0 {
                break;
            }
        }
    }

    fn mqtt_str(s: &[u8], out: &mut Vec<u8>) {
        out.extend_from_slice(&(s.len() as u16).to_be_bytes());
        out.extend_from_slice(s);
    }

    /// MQTT 3.1.1 CONNECT with user name and password, clean session, 60 s keep-alive.
    pub fn mqtt_connect(id: &str, user: &str, pass: &str) -> Vec<u8> {
        let mut v = vec![];
        mqtt_str(b"MQTT", &mut v);
        v.push(4);
        v.push(0xC2);
        v.extend_from_slice(&60u16.to_be_bytes());
        mqtt_str(id.as_bytes(), &mut v);
        mqtt_str(user.as_bytes(), &mut v);
        mqtt_str(pass.as_bytes(), &mut v);
        let mut out = vec![0x10];
        mqtt_len(v.len(), &mut out);
        out.extend(v);
        out
    }

    /// MQTT PUBLISH at QoS 0.
    pub fn mqtt_publish(topic: &str, payload: &[u8]) -> Vec<u8> {
        let mut v = vec![];
        mqtt_str(topic.as_bytes(), &mut v);
        v.extend_from_slice(payload);
        let mut out = vec![0x30];
        mqtt_len(v.len(), &mut out);
        out.extend(v);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::sync::mpsc;

    /// One-shot HTTP server: answers every request with `reply` and hands the raw requests back.
    fn server(replies: Vec<(u16, &'static str, bool)>) -> (String, mpsc::Receiver<Vec<u8>>) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            for (status, body, chunked) in replies {
                let (mut s, _) = l.accept().unwrap();
                s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
                let mut req = vec![];
                let mut buf = [0u8; 65536];
                // read headers, then Content-Length bytes
                loop {
                    let n = s.read(&mut buf).unwrap();
                    req.extend_from_slice(&buf[..n]);
                    if let Some(p) = req.windows(4).position(|w| w == b"\r\n\r\n") {
                        let head = String::from_utf8_lossy(&req[..p]).to_ascii_lowercase();
                        let len = head.lines().find_map(|l| l.strip_prefix("content-length:").map(|v| v.trim().parse::<usize>().unwrap())).unwrap_or(0);
                        while req.len() < p + 4 + len {
                            let n = s.read(&mut buf).unwrap();
                            req.extend_from_slice(&buf[..n]);
                        }
                        break;
                    }
                }
                tx.send(req).unwrap();
                let resp = if chunked {
                    format!("HTTP/1.1 {} X\r\nTransfer-Encoding: chunked\r\n\r\n{:x}\r\n{}\r\n0\r\n\r\n", status, body.len(), body)
                } else {
                    format!("HTTP/1.1 {} X\r\nContent-Length: {}\r\n\r\n{}", status, body.len(), body)
                };
                s.write_all(resp.as_bytes()).unwrap();
            }
        });
        (format!("http://127.0.0.1:{}", addr.port()), rx)
    }

    #[test]
    fn live_gcode_on_moonraker() {
        let (url, rx) = server(vec![(200, r#"{"result":"ok"}"#, false)]);
        let c = Connection { kind: HostKind::Moonraker, host: url, key: "k".into(), start: false, ..Default::default() };
        run_gcode(&c, "SET_GCODE_OFFSET Z_ADJUST=-0.020 MOVE=1").unwrap();
        let req = String::from_utf8(rx.recv().unwrap()).unwrap();
        assert!(req.starts_with("POST /printer/gcode/script?script=SET_GCODE_OFFSET%20Z_ADJUST%3D-0.020%20MOVE%3D1 "), "{}", req);
        assert!(req.contains("X-Api-Key: k"));
    }

    #[test]
    fn hosts_parse() {
        let t = parse_host("192.168.1.5").unwrap();
        assert_eq!((t.host.as_str(), t.port, t.base.as_str()), ("192.168.1.5", 80, ""));
        let t = parse_host("http://m1.local:7125/").unwrap();
        assert_eq!((t.host.as_str(), t.port, t.base.as_str()), ("m1.local", 7125, ""));
        let t = parse_host("pi.local/octoprint").unwrap();
        assert_eq!((t.port, t.base.as_str()), (80, "/octoprint"));
        let t = parse_host("[fe80::1]:8080").unwrap();
        assert_eq!((t.host.as_str(), t.port), ("fe80::1", 8080));
        let t = parse_host("https://drucker.example/octoprint").unwrap();
        assert!(t.tls && t.port == 443 && t.base == "/octoprint");
        assert!(!parse_host("http://x").unwrap().tls);
        assert!(parse_host("  ").is_err());
        assert_eq!(safe_name("Teil 1 (PLA)"), "Teil_1__PLA_.gcode");
    }

    #[test]
    fn moonraker_upload_starts_print() {
        let (url, rx) = server(vec![(201, r#"{"item":{"path":"a.gcode"},"print_started":true}"#, false)]);
        let c = Connection { kind: HostKind::Moonraker, host: url, key: String::new(), start: true, ..Default::default() };
        let msg = send(&c, "Teil A", b"G28\nG1 X1\n").unwrap();
        assert!(msg.contains("Druck gestartet"), "{}", msg);
        let req = String::from_utf8(rx.recv().unwrap()).unwrap();
        assert!(req.starts_with("POST /server/files/upload HTTP/1.1"));
        assert!(req.contains("filename=\"Teil_A.gcode\""));
        assert!(req.contains("name=\"print\"\r\n\r\ntrue"));
        assert!(req.contains("G28\nG1 X1\n"));
    }

    #[test]
    fn octoprint_needs_key_and_reports_errors() {
        let c = Connection { kind: HostKind::OctoPrint, host: "127.0.0.1:1".into(), key: String::new(), start: false, ..Default::default() };
        assert!(send(&c, "a", b"G28").is_err());
        let (url, rx) = server(vec![(403, "Invalid API key", true)]);
        let c = Connection { kind: HostKind::OctoPrint, host: url, key: "ABC".into(), start: false, ..Default::default() };
        let e = send(&c, "a", b"G28").unwrap_err();
        assert!(e.contains("403") && e.contains("API-Schlüssel"), "{}", e);
        let req = String::from_utf8(rx.recv().unwrap()).unwrap();
        assert!(req.starts_with("POST /api/files/local") && req.contains("X-Api-Key: ABC"));
    }

    #[test]
    fn duet_uploads_then_starts() {
        let (url, rx) = server(vec![
            (200, r#"{"err":0,"sessionKey":42,"boardType":"duetwifi102"}"#, false),
            (200, r#"{"err":0}"#, false),
            (200, "{}", false),
            (200, "{}", false),
        ]);
        let c = Connection { kind: HostKind::Duet, host: url, key: String::new(), start: true, ..Default::default() };
        send(&c, "x.gcode", b"G28").unwrap();
        let reqs: Vec<String> = (0..4).map(|_| String::from_utf8(rx.recv().unwrap()).unwrap()).collect();
        assert!(reqs[0].starts_with("GET /rr_connect?password="));
        assert!(reqs[1].starts_with("POST /rr_upload?name=0%3A%2Fgcodes%2Fx.gcode") && reqs[1].contains("X-Session-Key: 42"));
        assert!(reqs[2].starts_with("GET /rr_gcode?gcode=M32%20%220%3A%2Fgcodes%2Fx.gcode%22"));
        assert!(reqs[3].starts_with("GET /rr_disconnect"));
    }

    #[test]
    fn bambu_protocol_pieces() {
        use super::bambu::*;
        assert_eq!(pasv_port("227 Entering Passive Mode (192,168,1,20,195,80)."), Some(195 * 256 + 80));
        assert_eq!(pasv_port("227 nonsense"), None);
        let c = mqtt_connect("id", "bblp", "12345678");
        assert_eq!(c[0], 0x10);
        assert_eq!(c[1] as usize, c.len() - 2);
        assert_eq!(&c[2..8], b"\x00\x04MQTT");
        assert_eq!(c[8], 4);
        assert_eq!(c[9], 0xC2);
        let p = mqtt_publish("device/01P00A000000000/request", &vec![b'x'; 300]);
        // remaining length 2 + 30 + 300 = 332 → two bytes
        assert_eq!(p[0], 0x30);
        assert_eq!((p[1] & 0x7F) as usize + 128 * p[2] as usize, 332);
        let cmd: serde_json::Value = serde_json::from_str(&print_file("teil.gcode")).unwrap();
        assert_eq!(cmd["print"]["command"], "gcode_file");
        assert_eq!(cmd["print"]["param"], "/sdcard/teil.gcode");
        let g: serde_json::Value = serde_json::from_str(&gcode_line("M104 S200")).unwrap();
        assert_eq!(g["print"]["param"], "M104 S200\n");
        // missing settings are reported before any connection
        let c = Connection { kind: HostKind::Bambu, host: "192.168.1.9".into(), key: "1234".into(), ..Default::default() };
        assert!(test(&c).unwrap_err().contains("Seriennummer"));
    }

    #[test]
    fn https_reaches_a_tls_server_or_reports_it() {
        // no TLS server here: the error must name the connection, not panic
        let c = Connection { kind: HostKind::OctoPrint, host: "https://127.0.0.1:1".into(), key: "k".into(), ..Default::default() };
        let e = test(&c).unwrap_err();
        assert!(e.contains("127.0.0.1"), "{e}");
    }
}

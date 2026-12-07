//! Share-link parsing: vless://, vmess://, trojan://, ss://, hysteria2:// (hy2://).
use super::model::{Profile, Proto};
use base64::Engine;
use base64::engine::general_purpose::{STANDARD, STANDARD_NO_PAD, URL_SAFE, URL_SAFE_NO_PAD};
use std::collections::BTreeMap;

pub fn pct_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut o = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 3 <= b.len() {
            if let Some(v) = std::str::from_utf8(&b[i + 1..i + 3]).ok().and_then(|h| u8::from_str_radix(h, 16).ok()) { o.push(v); i += 3; continue; }
        }
        o.push(if b[i] == b'+' { b' ' } else { b[i] });
        i += 1;
    }
    String::from_utf8_lossy(&o).into_owned()
}

pub fn b64(s: &str) -> Option<Vec<u8>> {
    let t: String = s.trim().chars().filter(|c| !c.is_whitespace()).collect();
    for e in [&STANDARD, &STANDARD_NO_PAD, &URL_SAFE, &URL_SAFE_NO_PAD] {
        if let Ok(v) = e.decode(t.trim_end_matches('=')) { return Some(v); }
        if let Ok(v) = e.decode(&t) { return Some(v); }
    }
    None
}

fn query(q: &str) -> BTreeMap<String, String> {
    q.split('&').filter(|p| !p.is_empty()).filter_map(|p| {
        let (k, v) = p.split_once('=').unwrap_or((p, ""));
        Some((pct_decode(k), pct_decode(v)))
    }).collect()
}

/// `user@host:port?query#frag` -> pieces. IPv6 hosts are written `[::1]`.
struct Url<'a> { user: &'a str, host: String, port: u16, q: BTreeMap<String, String>, frag: String }
fn split_url(rest: &str) -> Option<Url<'_>> {
    let (rest, frag) = rest.split_once('#').unwrap_or((rest, ""));
    let (rest, q) = rest.split_once('?').unwrap_or((rest, ""));
    let rest = rest.trim_end_matches('/');
    let (user, hp) = rest.rsplit_once('@').unwrap_or(("", rest));
    let (host, port) = if let Some(r) = hp.strip_prefix('[') {
        let (h, p) = r.split_once(']')?;
        (h.to_string(), p.trim_start_matches(':'))
    } else { let (h, p) = hp.rsplit_once(':')?; (h.to_string(), p) };
    Some(Url { user, host, port: port.parse().ok()?, q: query(q), frag: pct_decode(frag) })
}

fn common(p: &mut Profile, q: &BTreeMap<String, String>) {
    let g = |k: &str| q.get(k).cloned().unwrap_or_default();
    p.network = if g("type").is_empty() { "tcp".into() } else { g("type") };
    p.security = if g("security").is_empty() { "none".into() } else { g("security") };
    p.sni = g("sni"); p.fp = g("fp"); p.alpn = g("alpn");
    p.pbk = g("pbk"); p.sid = g("sid"); p.spx = g("spx"); p.flow = g("flow");
    p.path = g("path"); p.host_header = g("host"); p.header_type = g("headerType");
    p.service_name = g("serviceName"); p.mode = g("mode"); p.extra = g("extra");
    p.insecure = matches!(g("allowInsecure").as_str(), "1" | "true") || matches!(g("insecure").as_str(), "1" | "true");
    if p.network == "grpc" && p.service_name.is_empty() { p.service_name = p.path.clone(); }
}

pub fn parse(link: &str) -> Result<Profile, String> {
    let link = link.trim();
    let (scheme, rest) = link.split_once("://").ok_or("not a link")?;
    let mut p = Profile::default();
    match scheme.to_ascii_lowercase().as_str() {
        "vless" | "trojan" => {
            let u = split_url(rest).ok_or("bad url")?;
            p.proto = if scheme.eq_ignore_ascii_case("vless") { Proto::Vless } else { Proto::Trojan };
            p.secret = pct_decode(u.user);
            if p.secret.is_empty() { return Err("missing id".into()); }
            p.host = u.host; p.port = u.port; p.name = u.frag; common(&mut p, &u.q);
            if p.proto == Proto::Trojan && u.q.get("security").is_none() { p.security = "tls".into(); }
        }
        "vmess" => {
            let raw = b64(rest.split('#').next().unwrap_or("")).ok_or("bad base64")?;
            let v: serde_json::Value = serde_json::from_slice(&raw).map_err(|e| e.to_string())?;
            let s = |k: &str| v.get(k).map(|x| match x { serde_json::Value::String(s) => s.clone(), o => o.to_string().trim_matches('"').to_string() }).unwrap_or_default();
            p.proto = Proto::Vmess; p.name = s("ps"); p.host = s("add"); p.port = s("port").parse().map_err(|_| "bad port")?;
            p.secret = s("id"); p.method = if s("scy").is_empty() { "auto".into() } else { s("scy") };
            p.network = if s("net").is_empty() { "tcp".into() } else { s("net") };
            p.header_type = s("type"); p.host_header = s("host"); p.path = s("path");
            p.security = if s("tls") == "tls" { "tls".into() } else { "none".into() };
            p.sni = s("sni"); p.alpn = s("alpn"); p.fp = s("fp");
            if p.network == "grpc" { p.service_name = p.path.clone(); }
            if p.host.is_empty() || p.secret.is_empty() { return Err("incomplete vmess".into()); }
        }
        "ss" => {
            let (body, frag) = rest.split_once('#').unwrap_or((rest, ""));
            let (body, _q) = body.split_once('?').unwrap_or((body, ""));
            let (cred, hp) = if let Some((c, h)) = body.rsplit_once('@') {
                let c = if c.contains(':') { pct_decode(c) } else { String::from_utf8(b64(c).ok_or("bad ss")?).map_err(|_| "bad ss")? };
                (c, h.to_string())
            } else {
                let d = String::from_utf8(b64(body).ok_or("bad ss")?).map_err(|_| "bad ss")?;
                let (c, h) = d.rsplit_once('@').ok_or("bad ss")?; (c.to_string(), h.to_string())
            };
            let (m, pw) = cred.split_once(':').ok_or("bad ss cred")?;
            let (h, port) = hp.trim_end_matches('/').rsplit_once(':').ok_or("bad ss host")?;
            p.proto = Proto::Shadowsocks; p.method = m.into(); p.secret = pw.into();
            p.host = h.trim_matches(|c| c == '[' || c == ']').into(); p.port = port.parse().map_err(|_| "bad port")?;
            p.name = pct_decode(frag); p.network = "tcp".into(); p.security = "none".into();
        }
        "hysteria2" | "hy2" => {
            let u = split_url(rest).ok_or("bad url")?;
            p.proto = Proto::Hysteria2; p.secret = pct_decode(u.user); p.host = u.host; p.port = u.port; p.name = u.frag;
            p.network = "udp".into(); p.security = "tls".into();
            let g = |k: &str| u.q.get(k).cloned().unwrap_or_default();
            p.sni = g("sni"); p.alpn = g("alpn"); p.insecure = matches!(g("insecure").as_str(), "1" | "true");
            p.obfs = g("obfs"); p.obfs_password = g("obfs-password"); p.pin = g("pinSHA256");
        }
        s => return Err(format!("unsupported scheme {s}")),
    }
    if p.host.is_empty() { return Err("missing host".into()); }
    if p.name.is_empty() { p.name = format!("{}:{}", p.host, p.port); }
    Ok(p)
}

/// Share link for a profile (used by "Share"). Round-trips with `parse`.
pub fn to_link(p: &Profile) -> String {
    fn enc(s: &str) -> String {
        s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
    }
    let host = if p.host.contains(':') { format!("[{}]", p.host) } else { p.host.clone() };
    let mut q: Vec<(String, String)> = vec![];
    let mut add = |k: &str, v: &str| if !v.is_empty() { q.push((k.into(), enc(v))); };
    let tail = |q: &[(String, String)]| q.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join("&");
    match p.proto {
        Proto::Vless | Proto::Trojan => {
            add("type", &p.network); add("security", &p.security); add("sni", &p.sni); add("fp", &p.fp); add("alpn", &p.alpn);
            add("pbk", &p.pbk); add("sid", &p.sid); add("spx", &p.spx); add("flow", &p.flow); add("path", &p.path);
            add("host", &p.host_header); add("headerType", &p.header_type); add("serviceName", &p.service_name); add("mode", &p.mode);
            if p.insecure { add("allowInsecure", "1"); }
            let s = if p.proto == Proto::Vless { "vless" } else { "trojan" };
            format!("{s}://{}@{host}:{}?{}#{}", enc(&p.secret), p.port, tail(&q), enc(&p.name))
        }
        Proto::Vmess => {
            let j = serde_json::json!({"v":"2","ps":p.name,"add":p.host,"port":p.port.to_string(),"id":p.secret,"aid":"0","scy":p.method,
                "net":p.network,"type":p.header_type,"host":p.host_header,"path":if p.network=="grpc"{&p.service_name}else{&p.path},
                "tls":if p.security=="tls"{"tls"}else{""},"sni":p.sni,"alpn":p.alpn,"fp":p.fp});
            format!("vmess://{}", STANDARD.encode(j.to_string()))
        }
        Proto::Shadowsocks => format!("ss://{}@{host}:{}#{}", URL_SAFE_NO_PAD.encode(format!("{}:{}", p.method, p.secret)), p.port, enc(&p.name)),
        Proto::Hysteria2 => {
            add("sni", &p.sni); add("alpn", &p.alpn); add("obfs", &p.obfs); add("obfs-password", &p.obfs_password); add("pinSHA256", &p.pin);
            if p.insecure { add("insecure", "1"); }
            format!("hysteria2://{}@{host}:{}?{}#{}", enc(&p.secret), p.port, tail(&q), enc(&p.name))
        }
    }
}

/// Subscription body: base64 blob or plain text; one link per line. Returns (profiles, skipped lines).
pub fn parse_subscription(body: &str) -> (Vec<Profile>, usize) {
    let text = if body.contains("://") { body.to_string() } else {
        b64(body).and_then(|v| String::from_utf8(v).ok()).unwrap_or_else(|| body.to_string())
    };
    let (mut ok, mut bad) = (vec![], 0);
    for l in text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
        match parse(l) { Ok(p) => ok.push(p), Err(_) => bad += 1 }
    }
    (ok, bad)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn vless_reality() {
        let p = parse("vless://11111111-2222-3333-4444-555555555555@1.2.3.4:443?type=tcp&security=reality&sni=example.com&fp=chrome&pbk=KEY&sid=ab&flow=xtls-rprx-vision#My%20Node").unwrap();
        assert_eq!((p.proto, p.port, p.security.as_str(), p.name.as_str()), (Proto::Vless, 443, "reality", "My Node"));
        assert_eq!(p.pbk, "KEY"); assert_eq!(p.flow, "xtls-rprx-vision");
    }
    #[test]
    fn vmess_roundtrip() {
        let j = r#"{"v":"2","ps":"AMS","add":"h.example.com","port":"2096","id":"u","aid":"0","net":"grpc","path":"svc","tls":"tls","sni":"h.example.com"}"#;
        let p = parse(&format!("vmess://{}", STANDARD.encode(j))).unwrap();
        assert_eq!((p.network.as_str(), p.service_name.as_str(), p.security.as_str()), ("grpc", "svc", "tls"));
        let q = parse(&to_link(&p)).unwrap();
        assert_eq!((q.host, q.port, q.secret), (p.host, p.port, p.secret));
    }
    #[test]
    fn trojan_ss_hy2() {
        let t = parse("trojan://pw%21@h.io:443?sni=h.io#T").unwrap();
        assert_eq!((t.secret.as_str(), t.security.as_str()), ("pw!", "tls"));
        let s = parse(&format!("ss://{}@9.9.9.9:8388#S", URL_SAFE_NO_PAD.encode("aes-256-gcm:secret"))).unwrap();
        assert_eq!((s.method.as_str(), s.secret.as_str(), s.port), ("aes-256-gcm", "secret", 8388));
        let s2 = parse(&format!("ss://{}#Legacy", STANDARD.encode("chacha20-ietf-poly1305:pw@h.io:1"))).unwrap();
        assert_eq!((s2.host.as_str(), s2.port), ("h.io", 1));
        let h = parse("hy2://auth@h.io:8443?sni=a.com&insecure=1&obfs=salamander&obfs-password=x#H").unwrap();
        assert!(h.insecure); assert_eq!(h.obfs, "salamander");
    }
    #[test]
    fn roundtrip_all() {
        for l in ["vless://u@h.io:443?type=ws&security=tls&sni=h.io&path=%2Fa%20b#N", "trojan://p@h.io:1?sni=x#T", "hysteria2://a@h.io:2?sni=s#H"] {
            let p = parse(l).unwrap(); let q = parse(&to_link(&p)).unwrap();
            assert_eq!((p.host, p.port, p.secret, p.path, p.network), (q.host, q.port, q.secret, q.path, q.network));
        }
    }
    #[test]
    fn subscription_and_errors() {
        let body = STANDARD.encode("vless://u@a.io:1#A\nbogus\ntrojan://p@b.io:2#B\n");
        let (v, bad) = parse_subscription(&body); assert_eq!((v.len(), bad), (2, 1));
        assert!(parse("http://x").is_err()); assert!(parse("vless://@h:1").is_err());
        assert_eq!(pct_decode("a%2"), "a%2");
    }
}

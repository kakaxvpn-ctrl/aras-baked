//! Xray JSON config generation from a `Profile` and app settings.
use super::model::{Profile, Proto};
use serde_json::{Value, json};

#[derive(Clone, Debug)]
pub struct Opts {
    pub socks_port: u16,
    pub dns: Vec<String>,
    pub bypass_lan: bool,
    pub block_ads: bool,
    /// Needs geoip.dat / geosite.dat in the asset dir.
    pub bypass_ir: bool,
    pub ipv6: bool,
    /// geoip.dat and geosite.dat are present in the asset dir (set by the engine, not stored).
    pub geo: bool,
    pub sniffing: bool,
    pub mux: bool,
    pub log_level: String,
    /// "AsIs" | "IPIfNonMatch" | "IPOnDemand"
    pub domain_strategy: String,
}
impl Default for Opts {
    fn default() -> Self {
        Opts { socks_port: 10808, dns: vec!["1.1.1.1".into(), "8.8.8.8".into()], bypass_lan: true, block_ads: false, bypass_ir: false,
               ipv6: false, geo: false, sniffing: true, mux: false, log_level: "warning".into(), domain_strategy: "IPIfNonMatch".into() }
    }
}

fn nz(s: &str) -> Option<&str> { if s.is_empty() { None } else { Some(s) } }

fn stream(p: &Profile) -> Value {
    let net = match p.network.as_str() { "" | "tcp" | "raw" => "tcp", "h2" | "http" => "xhttp", "splithttp" => "xhttp", n => n };
    let mut s = json!({ "network": net, "security": if p.proto == Proto::Hysteria2 { "tls" } else { p.security.as_str() } });
    match net {
        "ws" => { s["wsSettings"] = json!({ "path": if p.path.is_empty() { "/" } else { &p.path }, "headers": nz(&p.host_header).map(|h| json!({"Host": h})).unwrap_or(json!({})) }); }
        "grpc" => { s["grpcSettings"] = json!({ "serviceName": p.service_name, "multiMode": p.mode == "multi" }); }
        "xhttp" => {
            let mut x = json!({ "path": if p.path.is_empty() { "/" } else { &p.path }, "mode": if p.mode.is_empty() { "auto" } else { &p.mode } });
            if let Some(h) = nz(&p.host_header) { x["host"] = json!(h); }
            if let Ok(e) = serde_json::from_str::<Value>(&p.extra) { x["extra"] = e; }
            s["xhttpSettings"] = x;
        }
        "kcp" | "mkcp" => { s["network"] = json!("kcp"); s["kcpSettings"] = json!({ "seed": p.path }); }
        "httpupgrade" => { s["httpupgradeSettings"] = json!({ "path": if p.path.is_empty() { "/" } else { &p.path }, "host": p.host_header }); }
        "tcp" if p.header_type == "http" => {
            s["tcpSettings"] = json!({ "header": { "type": "http", "request": {
                "path": [if p.path.is_empty() { "/" } else { &p.path }], "headers": { "Host": [p.host_header] } } } });
        }
        _ => {}
    }
    let sni = nz(&p.sni).or(nz(&p.host_header)).unwrap_or(&p.host);
    let alpn: Vec<&str> = p.alpn.split(',').filter(|a| !a.is_empty()).collect();
    match p.security.as_str() {
        "tls" => {
            let mut t = json!({ "serverName": sni, "allowInsecure": p.insecure, "fingerprint": if p.fp.is_empty() { "chrome" } else { &p.fp } });
            if !alpn.is_empty() { t["alpn"] = json!(alpn); }
            s["tlsSettings"] = t;
        }
        "reality" => {
            s["realitySettings"] = json!({ "serverName": sni, "fingerprint": if p.fp.is_empty() { "chrome" } else { &p.fp },
                "publicKey": p.pbk, "shortId": p.sid, "spiderX": p.spx });
        }
        _ => {}
    }
    if p.proto == Proto::Hysteria2 {
        let mut t = json!({ "serverName": sni, "allowInsecure": p.insecure, "alpn": if alpn.is_empty() { vec!["h3"] } else { alpn } });
        if let Some(pin) = nz(&p.pin) { t["pinnedPeerCertSha256"] = json!(pin); }
        s = json!({ "network": "hysteria", "security": "tls", "tlsSettings": t, "hysteriaSettings": { "version": 2, "auth": p.secret } });
        if p.obfs == "salamander" {
            s["finalmask"] = json!({ "udp": [{ "type": "salamander", "settings": { "password": p.obfs_password } }] });
        }
    }
    s
}

pub fn outbound(p: &Profile, tag: &str) -> Value {
    let (protocol, settings) = match p.proto {
        Proto::Vless => ("vless", json!({ "vnext": [{ "address": p.host, "port": p.port,
            "users": [{ "id": p.secret, "encryption": "none", "flow": p.flow }] }] })),
        Proto::Vmess => ("vmess", json!({ "vnext": [{ "address": p.host, "port": p.port,
            "users": [{ "id": p.secret, "alterId": 0, "security": if p.method.is_empty() { "auto" } else { &p.method } }] }] })),
        Proto::Trojan => ("trojan", json!({ "servers": [{ "address": p.host, "port": p.port, "password": p.secret }] })),
        Proto::Shadowsocks => ("shadowsocks", json!({ "servers": [{ "address": p.host, "port": p.port, "method": p.method, "password": p.secret }] })),
        Proto::Hysteria2 => ("hysteria", json!({ "version": 2, "address": p.host, "port": p.port })),
    };
    json!({ "tag": tag, "protocol": protocol, "settings": settings, "streamSettings": stream(p) })
}

/// Full client config: socks inbound for the tunnel, proxy + direct + block outbounds, DNS and routing.
pub fn build(p: &Profile, o: &Opts) -> Value {
    let mut proxy = outbound(p, "proxy");
    if o.mux && matches!(p.proto, Proto::Vless | Proto::Vmess | Proto::Trojan) && p.flow.is_empty() {
        proxy["mux"] = json!({ "enabled": true, "concurrency": 8 });
    }
    let mut rules = vec![
        json!({ "type": "field", "port": "53", "outboundTag": "dns-out" }),
    ];
    // The server itself must never loop through the tunnel.
    let is_ip = p.host.parse::<std::net::IpAddr>().is_ok();
    let mut srv = json!({ "type": "field", "outboundTag": "direct" });
    srv[if is_ip { "ip" } else { "domain" }] = json!([p.host]);
    rules.push(srv);
    if o.bypass_lan {
        // Explicit ranges: works without geoip.dat.
        rules.push(json!({ "type": "field", "outboundTag": "direct", "ip": [
            "127.0.0.0/8", "10.0.0.0/8", "172.16.0.0/12", "192.168.0.0/16", "169.254.0.0/16", "100.64.0.0/10", "224.0.0.0/4", "::1/128", "fc00::/7", "fe80::/10"] }));
    }
    if o.block_ads && o.geo { rules.push(json!({ "type": "field", "outboundTag": "block", "domain": ["geosite:category-ads-all"] })); }
    if o.bypass_ir && o.geo {
        rules.push(json!({ "type": "field", "outboundTag": "direct", "domain": ["regexp:\\.ir$", "geosite:category-ir"] }));
        rules.push(json!({ "type": "field", "outboundTag": "direct", "ip": ["geoip:ir"] }));
    }
    rules.push(json!({ "type": "field", "network": "tcp,udp", "outboundTag": "proxy" }));

    let servers: Vec<Value> = o.dns.iter().map(|d| json!(d)).collect();
    let mut sniff = json!({ "enabled": o.sniffing, "destOverride": ["http", "tls", "quic"], "routeOnly": true });
    if !o.sniffing { sniff = json!({ "enabled": false }); }
    json!({
        "log": { "loglevel": o.log_level },
        "stats": {},
        "dns": { "servers": servers, "queryStrategy": if o.ipv6 { "UseIP" } else { "UseIPv4" } },
        "inbounds": [
            { "tag": "socks", "listen": "127.0.0.1", "port": o.socks_port, "protocol": "socks",
              "settings": { "udp": true, "auth": "noauth" }, "sniffing": sniff },
        ],
        "outbounds": [
            proxy,
            { "tag": "direct", "protocol": "freedom", "settings": { "domainStrategy": "UseIP" } },
            { "tag": "block", "protocol": "blackhole", "settings": {} },
            { "tag": "dns-out", "protocol": "dns" },
        ],
        "policy": { "system": { "statsOutboundUplink": true, "statsOutboundDownlink": true } },
        "routing": { "domainStrategy": o.domain_strategy, "rules": rules },
    })
}

/// Minimal config for a latency probe: just the outbound.
pub fn probe(p: &Profile) -> Value {
    json!({ "log": { "loglevel": "none" }, "outbounds": [outbound(p, "proxy")] })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::logic::link::parse;
    fn cfg(l: &str) -> Value { build(&parse(l).unwrap(), &Opts::default()) }
    #[test]
    fn reality() {
        let c = cfg("vless://u@1.2.3.4:443?security=reality&sni=a.com&pbk=K&sid=1&fp=chrome&flow=xtls-rprx-vision#n");
        let o = &c["outbounds"][0];
        assert_eq!(o["streamSettings"]["realitySettings"]["publicKey"], "K");
        assert_eq!(o["settings"]["vnext"][0]["users"][0]["flow"], "xtls-rprx-vision");
        assert_eq!(c["inbounds"][0]["port"], 10808);
        // server IP is excluded from the tunnel
        assert_eq!(c["routing"]["rules"][1]["ip"][0], "1.2.3.4");
    }
    #[test]
    fn transports() {
        let c = cfg("vless://u@h.io:443?type=ws&security=tls&path=/x&host=h.io#n");
        assert_eq!(c["outbounds"][0]["streamSettings"]["wsSettings"]["path"], "/x");
        assert_eq!(c["routing"]["rules"][1]["domain"][0], "h.io");
        let c = cfg("vless://u@h.io:443?type=grpc&security=tls&serviceName=s#n");
        assert_eq!(c["outbounds"][0]["streamSettings"]["grpcSettings"]["serviceName"], "s");
        let c = cfg("trojan://p@h.io:443#n");
        assert_eq!(c["outbounds"][0]["settings"]["servers"][0]["password"], "p");
        let c = cfg("hy2://a@h.io:443?obfs=salamander&obfs-password=z#n");
        assert_eq!(c["outbounds"][0]["streamSettings"]["network"], "hysteria");
        assert_eq!(c["outbounds"][0]["streamSettings"]["finalmask"]["udp"][0]["settings"]["password"], "z");
    }
    #[test]
    fn options() {
        let p = parse("trojan://p@1.1.1.1:1#n").unwrap();
        let o = Opts { block_ads: true, bypass_ir: true, mux: true, geo: true, ..Opts::default() };
        let c = build(&p, &o);
        let tags: Vec<_> = c["routing"]["rules"].as_array().unwrap().iter().map(|r| r["outboundTag"].as_str().unwrap().to_string()).collect();
        assert!(tags.contains(&"block".to_string()));
        assert_eq!(c["outbounds"][0]["mux"]["enabled"], true);
        assert_eq!(probe(&p)["outbounds"].as_array().unwrap().len(), 1);
    }
}

#[cfg(test)]
mod dump {
    #[test]
    fn dump_ss() {
        let p = crate::logic::link::parse("ss://YWVzLTI1Ni1nY206cHc@149.40.57.1:19999#VC").unwrap();
        std::fs::write(std::env::var("DUMP").unwrap_or("/dev/null".into()), serde_json::to_string_pretty(&super::build(&p, &super::Opts::default())).unwrap()).unwrap();
    }
}

#[cfg(test)]
mod nogeo {
    use super::*;
    #[test]
    fn no_geo_files_needed_by_default() {
        let p = crate::logic::link::parse("trojan://p@h.io:1#n").unwrap();
        let c = build(&p, &Opts { block_ads: true, bypass_ir: true, ..Opts::default() }).to_string();
        assert!(!c.contains("geoip:") && !c.contains("geosite:"), "{c}");
    }
}

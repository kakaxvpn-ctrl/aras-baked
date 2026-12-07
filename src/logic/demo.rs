//! Sample data for desktop previews and the render/bench tools (never used on a phone).
use super::model::{Profile, Proto};
use super::store::{Group, Store};

pub fn store() -> Store {
    let mut s = Store::new(std::env::temp_dir().join("aras-demo"));
    s.groups = ["Default", "import sub", "work"].iter().map(|n| Group { name: n.to_string(), url: String::new() }).collect();
    let rows: [(&str, &str, u16, Proto, &str, &str, u32, usize); 12] = [
        ("Frankfurt · Hetzner", "78.46.12.1", 443, Proto::Vless, "tcp", "reality", 64, 0),
        ("Amsterdam 03", "145.239.8.1", 2096, Proto::Vmess, "grpc", "tls", 118, 0),
        ("Istanbul Edge", "185.171.40.1", 8443, Proto::Trojan, "tcp", "tls", 87, 0),
        ("Dubai Fast", "5.62.18.1", 443, Proto::Vless, "xhttp", "tls", 203, 0),
        ("Helsinki Backup", "95.216.77.1", 993, Proto::Hysteria2, "udp", "tls", 9999, 0),
        ("Tokyo Lab", "103.4.1.1", 443, Proto::Vless, "tcp", "tls", 342, 0),
        ("Paris 12", "51.159.33.1", 443, Proto::Vless, "ws", "tls", 109, 0),
        ("London 01", "172.104.7.1", 443, Proto::Trojan, "tcp", "tls", 81, 1),
        ("Stockholm Core", "159.223.4.1", 443, Proto::Vless, "tcp", "reality", 77, 1),
        ("New York Edge", "104.248.9.1", 8443, Proto::Vless, "xhttp", "tls", 164, 1),
        ("Montréal", "142.4.211.1", 8388, Proto::Shadowsocks, "tcp", "none", 142, 2),
        ("Singapore Lite", "128.199.6.1", 443, Proto::Hysteria2, "udp", "tls", 214, 2),
    ];
    for (name, host, port, proto, net, sec, ping, g) in rows {
        let id = s.add(Profile { name: name.into(), host: host.into(), port, proto, network: net.into(), security: sec.into(), secret: "demo".into(), ping, ..Default::default() }, g);
        let _ = id;
    }
    s.apps = vec!["org.telegram.messenger".into(), "com.google.android.youtube".into()];
    s
}

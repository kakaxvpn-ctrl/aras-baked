//! Data model shared by the UI and the engine.
use serde_json::{Value, json};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Proto { #[default] Vless, Vmess, Trojan, Shadowsocks, Hysteria2 }
impl Proto {
    pub fn label(self) -> &'static str { match self { Proto::Vless => "VLESS", Proto::Vmess => "VMESS", Proto::Trojan => "TROJAN", Proto::Shadowsocks => "SHADOWSOCKS", Proto::Hysteria2 => "HYSTERIA2" } }
    pub fn key(self) -> &'static str { match self { Proto::Vless => "vless", Proto::Vmess => "vmess", Proto::Trojan => "trojan", Proto::Shadowsocks => "ss", Proto::Hysteria2 => "hy2" } }
    pub fn from_key(s: &str) -> Proto { match s { "vmess" => Proto::Vmess, "trojan" => Proto::Trojan, "ss" => Proto::Shadowsocks, "hy2" => Proto::Hysteria2, _ => Proto::Vless } }
}

/// One server entry. `secret` is the UUID (vless/vmess) or password (trojan/ss/hy2).
#[derive(Clone, Default, Debug, PartialEq)]
pub struct Profile {
    pub id: u64, pub group: usize, pub ping: u32, pub name: String, pub proto: Proto,
    pub host: String, pub port: u16, pub secret: String, pub method: String, pub flow: String,
    pub network: String, pub security: String, pub sni: String, pub fp: String, pub alpn: String,
    pub pbk: String, pub sid: String, pub spx: String, pub path: String, pub host_header: String,
    pub header_type: String, pub service_name: String, pub mode: String, pub extra: String,
    pub insecure: bool, pub obfs: String, pub obfs_password: String, pub pin: String,
}

macro_rules! fields { ($($f:ident),*) => {
    pub fn to_json(&self) -> Value {
        let mut m = serde_json::Map::new();
        $( m.insert(stringify!($f).into(), json!(self.$f)); )*
        m.insert("proto".into(), json!(self.proto.key()));
        m.insert("id".into(), json!(self.id)); m.insert("group".into(), json!(self.group)); m.insert("ping".into(), json!(self.ping));
        m.insert("port".into(), json!(self.port)); m.insert("insecure".into(), json!(self.insecure));
        Value::Object(m)
    }
    pub fn from_json(v: &Value) -> Profile {
        let mut p = Profile::default();
        $( if let Some(x) = v.get(stringify!($f)).and_then(|x| x.as_str()) { p.$f = x.to_string(); } )*
        p.id = v["id"].as_u64().unwrap_or(0); p.group = v["group"].as_u64().unwrap_or(0) as usize;
        p.ping = v["ping"].as_u64().unwrap_or(0) as u32; p.port = v["port"].as_u64().unwrap_or(0) as u16;
        p.insecure = v["insecure"].as_bool().unwrap_or(false);
        p.proto = Proto::from_key(v["proto"].as_str().unwrap_or("vless"));
        p
    }
}}
impl Profile {
    fields!(name, host, secret, method, flow, network, security, sni, fp, alpn, pbk, sid, spx, path, host_header, header_type, service_name, mode, extra, obfs, obfs_password, pin);

    /// "host:port" with the middle of the host masked for display.
    pub fn display_host(&self) -> String {
        let h = &self.host;
        let masked = if h.chars().all(|c| c.is_ascii_digit() || c == '.') && h.matches('.').count() == 3 {
            let mut parts: Vec<&str> = h.split('.').collect(); parts.pop(); format!("{}.***", parts.join("."))
        } else { h.clone() };
        format!("{masked}:{}", self.port)
    }
    /// Transport / security labels shown on the card.
    pub fn badges(&self) -> (String, String) {
        let t = match self.security.as_str() { "reality" => "reality".to_string(), _ => self.network.clone() };
        let s = match (self.security.as_str(), self.proto) { ("reality", _) => "tcp".to_string(), ("tls", _) => "tls".into(), _ => String::new() };
        (t, s)
    }
}

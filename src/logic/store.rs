//! Persistent profiles, groups (subscriptions) and core options. Plain JSON in the app's files dir.
use super::link;
use super::model::Profile;
use super::xray::Opts;
use serde_json::{Value, json};
use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq)]
pub struct Group { pub name: String, pub url: String }

pub struct Store {
    dir: PathBuf,
    pub profiles: Vec<Profile>,
    pub groups: Vec<Group>,
    pub selected: u64,
    pub opts: Opts,
    /// Per-app proxy: package names and whether the list is a bypass list.
    pub apps: Vec<String>,
    pub bypass_apps: bool,
    next_id: u64,
}

impl Store {
    pub fn new(dir: impl Into<PathBuf>) -> Store {
        Store { dir: dir.into(), profiles: vec![], groups: vec![Group { name: "Default".into(), url: String::new() }], selected: 0, opts: Opts::default(), apps: vec![], bypass_apps: false, next_id: 1 }
    }
    fn file(&self) -> PathBuf { self.dir.join("aras-store.json") }

    pub fn load(dir: impl Into<PathBuf>) -> Store {
        let mut s = Store::new(dir);
        let Ok(t) = std::fs::read_to_string(s.file()) else { return s };
        let Ok(v) = serde_json::from_str::<Value>(&t) else { return s };
        if let Some(a) = v["profiles"].as_array() { s.profiles = a.iter().map(Profile::from_json).collect(); }
        if let Some(a) = v["groups"].as_array() {
            let g: Vec<Group> = a.iter().map(|g| Group { name: g["name"].as_str().unwrap_or("").into(), url: g["url"].as_str().unwrap_or("").into() }).collect();
            if !g.is_empty() { s.groups = g; }
        }
        s.selected = v["selected"].as_u64().unwrap_or(0);
        s.apps = v["apps"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
        s.bypass_apps = v["bypass_apps"].as_bool().unwrap_or(false);
        let o = &v["opts"];
        let d = Opts::default();
        s.opts = Opts {
            socks_port: o["socks_port"].as_u64().map(|x| x as u16).unwrap_or(d.socks_port),
            dns: o["dns"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).filter(|v: &Vec<String>| !v.is_empty()).unwrap_or(d.dns),
            bypass_lan: o["bypass_lan"].as_bool().unwrap_or(d.bypass_lan), block_ads: o["block_ads"].as_bool().unwrap_or(d.block_ads),
            bypass_ir: o["bypass_ir"].as_bool().unwrap_or(d.bypass_ir), ipv6: o["ipv6"].as_bool().unwrap_or(d.ipv6),
            sniffing: o["sniffing"].as_bool().unwrap_or(d.sniffing), mux: o["mux"].as_bool().unwrap_or(d.mux),
            log_level: o["log_level"].as_str().map(String::from).unwrap_or(d.log_level),
            geo: false,
            domain_strategy: o["domain_strategy"].as_str().map(String::from).unwrap_or(d.domain_strategy),
        };
        s.next_id = s.profiles.iter().map(|p| p.id).max().unwrap_or(0) + 1;
        s
    }

    pub fn save(&self) -> std::io::Result<()> {
        let o = &self.opts;
        let v = json!({
            "profiles": self.profiles.iter().map(Profile::to_json).collect::<Vec<_>>(),
            "groups": self.groups.iter().map(|g| json!({"name": g.name, "url": g.url})).collect::<Vec<_>>(),
            "selected": self.selected, "apps": self.apps, "bypass_apps": self.bypass_apps,
            "opts": { "socks_port": o.socks_port, "dns": o.dns, "bypass_lan": o.bypass_lan, "block_ads": o.block_ads, "bypass_ir": o.bypass_ir,
                      "ipv6": o.ipv6, "sniffing": o.sniffing, "mux": o.mux, "log_level": o.log_level, "domain_strategy": o.domain_strategy },
        });
        std::fs::create_dir_all(&self.dir)?;
        let tmp = self.dir.join("aras-store.json.tmp");
        std::fs::write(&tmp, v.to_string())?;
        std::fs::rename(tmp, self.file())
    }

    pub fn dir(&self) -> &std::path::Path { &self.dir }
    pub fn get(&self, id: u64) -> Option<&Profile> { self.profiles.iter().find(|p| p.id == id) }
    pub fn selected_profile(&self) -> Option<&Profile> { self.get(self.selected).or(self.profiles.first()) }

    pub fn add(&mut self, mut p: Profile, group: usize) -> u64 {
        p.id = self.next_id; self.next_id += 1; p.group = group.min(self.groups.len() - 1);
        let id = p.id; self.profiles.push(p);
        if self.get(self.selected).is_none() { self.selected = id; }
        id
    }
    pub fn remove(&mut self, id: u64) {
        self.profiles.retain(|p| p.id != id);
        if self.selected == id { self.selected = self.profiles.first().map(|p| p.id).unwrap_or(0); }
    }
    pub fn update(&mut self, p: Profile) { if let Some(x) = self.profiles.iter_mut().find(|x| x.id == p.id) { *x = p; } }
    pub fn set_ping(&mut self, id: u64, ms: u32) { if let Some(p) = self.profiles.iter_mut().find(|p| p.id == id) { p.ping = ms; } }

    pub fn add_group(&mut self, name: &str, url: &str) -> usize {
        self.groups.push(Group { name: name.into(), url: url.into() }); self.groups.len() - 1
    }

    /// Imports every link found in `text` (clipboard / QR / subscription body). Returns how many were added; duplicates are skipped.
    pub fn import_text(&mut self, text: &str, group: usize) -> usize {
        let (list, _bad) = link::parse_subscription(text);
        let mut n = 0;
        for p in list {
            let dup = self.profiles.iter().any(|q| q.group == group && q.proto == p.proto && q.host == p.host && q.port == p.port && q.secret == p.secret);
            if !dup { self.add(p, group); n += 1; }
        }
        n
    }

    /// Replaces a subscription group's profiles with a fresh body, keeping ping and selection for entries that still exist.
    pub fn apply_subscription(&mut self, group: usize, body: &str) -> usize {
        let (list, _) = link::parse_subscription(body);
        if list.is_empty() { return 0; }
        let old: Vec<Profile> = self.profiles.iter().filter(|p| p.group == group).cloned().collect();
        let sel = self.selected_profile().map(|p| (p.host.clone(), p.port, p.secret.clone()));
        self.profiles.retain(|p| p.group != group);
        let n = list.len();
        for mut p in list {
            if let Some(o) = old.iter().find(|o| o.host == p.host && o.port == p.port && o.secret == p.secret) { p.ping = o.ping; }
            let is_sel = sel.as_ref().is_some_and(|s| *s == (p.host.clone(), p.port, p.secret.clone()));
            let id = self.add(p, group);
            if is_sel { self.selected = id; }
        }
        if self.get(self.selected).is_none() { self.selected = self.profiles.first().map(|p| p.id).unwrap_or(0); }
        n
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn tmp(n: &str) -> PathBuf { let d = std::env::temp_dir().join(format!("aras-test-{n}-{}", std::process::id())); let _ = std::fs::remove_dir_all(&d); d }
    #[test]
    fn roundtrip_and_import() {
        let d = tmp("a");
        let mut s = Store::new(&d);
        let n = s.import_text("vless://u@a.io:1#A\ntrojan://p@b.io:2#B\nvless://u@a.io:1#A-dup", 0);
        assert_eq!(n, 2);
        s.opts.socks_port = 1234; s.opts.dns = vec!["9.9.9.9".into()];
        s.save().unwrap();
        let l = Store::load(&d);
        assert_eq!((l.profiles.len(), l.opts.socks_port, l.opts.dns.clone()), (2, 1234, vec!["9.9.9.9".to_string()]));
        assert_eq!(l.profiles[0], s.profiles[0]);
        assert_eq!(l.selected_profile().unwrap().name, "A");
        let _ = std::fs::remove_dir_all(d);
    }
    #[test]
    fn subscription_keeps_selection() {
        let mut s = Store::new(tmp("b"));
        let g = s.add_group("sub", "https://x");
        s.import_text("vless://u@a.io:1#A\nvless://u@b.io:2#B", g);
        let b = s.profiles[1].id; s.selected = b; s.set_ping(b, 77);
        assert_eq!(s.apply_subscription(g, "vless://u@c.io:3#C\nvless://u@b.io:2#B2"), 2);
        assert_eq!(s.selected_profile().unwrap().host, "b.io");
        assert_eq!(s.selected_profile().unwrap().ping, 77);
        assert_eq!(s.apply_subscription(g, "garbage"), 0);
        s.remove(s.selected); assert!(s.selected_profile().is_some());
    }
}

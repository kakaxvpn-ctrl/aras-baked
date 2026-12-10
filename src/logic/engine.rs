//! Connection engine: owns the Go core (through its C ABI), drives the platform VPN shell and runs latency probes.
use super::model::Profile;
use super::store::Store;
use super::xray;
use std::ffi::{CStr, CString, c_char, c_int, c_longlong};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Instant;

pub const PROBE_URL: &str = "https://www.gstatic.com/generate_204";

/// What the Go library exposes (see core/main.go).
pub trait Core: Send + Sync {
    fn init(&self, asset_dir: &str, key: &str);
    fn start(&self, config: &str, tun_fd: i32) -> Result<(), String>;
    fn stop(&self) -> Result<(), String>;
    /// "tag,direction,bytes;..." (counters are reset on read).
    fn stats(&self) -> String;
    /// Milliseconds, or -1.
    fn ping(&self, config: &str, url: &str) -> i64;
    fn http_get(&self, url: &str, socks_port: u16) -> Result<String, String>;
    fn version(&self) -> String;
}

/// What the Kotlin shell provides. Everything platform-specific is here; no app logic.
pub trait Platform: Send + Sync {
    /// Ask the user for VPN permission if needed, then bring the TUN up and forward it to `127.0.0.1:socks_port`.
    /// Completion is reported later through `Engine::vpn_event`.
    fn vpn_start(&self, socks_port: u16, mtu: u32, ipv6: bool, apps: &[String], bypass: bool);
    fn vpn_stop(&self);
    fn clipboard(&self) -> String;
    fn copy(&self, text: &str);
    fn share(&self, text: &str);
    fn scan_qr(&self);
    /// "package\tLabel" per line.
    fn installed_apps(&self) -> String;
}

// ---- dlopen of libaras_core.so ------------------------------------------------------------------------------------

pub struct GoCore { lib: libloading::Library }
impl GoCore {
    pub fn open(name: &str) -> Result<GoCore, String> {
        unsafe { libloading::Library::new(name).map(|lib| GoCore { lib }).map_err(|e| e.to_string()) }
    }
    unsafe fn f<T>(&self, n: &[u8]) -> libloading::Symbol<'_, T> { unsafe { self.lib.get(n).expect("symbol") } }
    unsafe fn take(&self, p: *mut c_char) -> Option<String> {
        if p.is_null() { return None; }
        let s = unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned();
        unsafe { self.f::<unsafe extern "C" fn(*mut c_char)>(b"aras_free\0")(p) };
        Some(s)
    }
}
fn c(s: &str) -> CString { CString::new(s.replace('\0', "")).unwrap() }
impl Core for GoCore {
    fn init(&self, a: &str, k: &str) { unsafe { self.f::<unsafe extern "C" fn(*const c_char, *const c_char)>(b"aras_init\0")(c(a).as_ptr(), c(k).as_ptr()) } }
    fn start(&self, cfg: &str, fd: i32) -> Result<(), String> {
        unsafe { match self.take(self.f::<unsafe extern "C" fn(*const c_char, c_int) -> *mut c_char>(b"aras_start\0")(c(cfg).as_ptr(), fd)) { Some(e) => Err(e), None => Ok(()) } }
    }
    fn stop(&self) -> Result<(), String> {
        unsafe { match self.take(self.f::<unsafe extern "C" fn() -> *mut c_char>(b"aras_stop\0")()) { Some(e) => Err(e), None => Ok(()) } }
    }
    fn stats(&self) -> String { unsafe { self.take(self.f::<unsafe extern "C" fn() -> *mut c_char>(b"aras_stats\0")()).unwrap_or_default() } }
    fn ping(&self, cfg: &str, url: &str) -> i64 {
        unsafe { self.f::<unsafe extern "C" fn(*const c_char, *const c_char) -> c_longlong>(b"aras_ping\0")(c(cfg).as_ptr(), c(url).as_ptr()) }
    }
    fn http_get(&self, url: &str, port: u16) -> Result<String, String> {
        let r = unsafe { self.take(self.f::<unsafe extern "C" fn(*const c_char, c_int) -> *mut c_char>(b"aras_http_get\0")(c(url).as_ptr(), port as c_int)) }.unwrap_or_default();
        if let Some(b) = r.strip_prefix("ok:") { Ok(b.to_string()) } else { Err(r.strip_prefix("err:").unwrap_or(&r).to_string()) }
    }
    fn version(&self) -> String { unsafe { self.take(self.f::<unsafe extern "C" fn() -> *mut c_char>(b"aras_version\0")()).unwrap_or_default() } }
}

// ---- engine -------------------------------------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum State { Off, Connecting, On, Failed }

#[derive(Debug, PartialEq)]
pub enum Event { State(State), Ping(u64, u32), Imported(usize), SubBody(usize, Result<String, String>), SubscriptionUpdated(usize, usize), Toast(String) }

#[derive(Default, Clone, Copy, Debug)]
pub struct Traffic { pub up: u64, pub down: u64, pub up_rate: u64, pub down_rate: u64 }

pub struct Engine {
    pub core: Arc<dyn Core>,
    pub platform: Arc<dyn Platform>,
    pub state: State,
    pub traffic: Traffic,
    pub since: Option<Instant>,
    pub log: Vec<String>,
    tx: Sender<Event>,
    rx: Receiver<Event>,
    last_poll: Option<Instant>,
    pings_inflight: Arc<Mutex<usize>>,
    started_core: bool,
}

impl Engine {
    pub fn new(core: Arc<dyn Core>, platform: Arc<dyn Platform>) -> Engine {
        let (tx, rx) = channel();
        Engine { core, platform, state: State::Off, traffic: Traffic::default(), since: None, log: vec![], tx, rx, last_poll: None,
                 pings_inflight: Arc::new(Mutex::new(0)), started_core: false }
    }
    pub fn log(&mut self, s: impl Into<String>) {
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) % 86400;
        self.log.push(format!("{:02}:{:02}:{:02} {}", t / 3600, t / 60 % 60, t % 60, s.into())); if self.log.len() > 500 { self.log.drain(..100); } }

    pub fn connect(&mut self, store: &Store) {
        if self.state == State::Connecting || self.state == State::On { return; }
        let Some(p) = store.selected_profile() else { self.fail("No config selected"); return };
        let mut opts = store.opts.clone();
        opts.geo = store.dir().join("geoip.dat").exists() && store.dir().join("geosite.dat").exists();
        if !opts.geo && (opts.block_ads || opts.bypass_ir) { self.log("Geo data missing: ad-block / Iran rules skipped"); }
        let cfg = xray::build(p, &opts).to_string();
        self.log(format!("Starting core for {} ({}:{})", p.name, p.host, p.port));
        if let Err(e) = self.core.start(&cfg, 0) {
            self.log(format!("Core error (full): {e}"));
            // The toast is one line: show the innermost cause, the full chain is in Logs.
            let tail = e.rsplit(" > ").next().unwrap_or(&e).trim();
            self.fail(&format!("Core failed: {tail}")); return;
        }
        self.started_core = true;
        self.state = State::Connecting; self.traffic = Traffic::default();
        let _ = self.tx.send(Event::State(State::Connecting));
        self.platform.vpn_start(store.opts.socks_port, 1500, store.opts.ipv6, &store.apps, store.bypass_apps);
    }

    pub fn disconnect(&mut self) {
        self.platform.vpn_stop();
        self.stop_core();
        self.state = State::Off; self.since = None;
        let _ = self.tx.send(Event::State(State::Off));
        self.log("Disconnected");
    }

    fn stop_core(&mut self) { if self.started_core { if let Err(e) = self.core.stop() { self.log(format!("stop: {e}")); } self.started_core = false; } }

    fn fail(&mut self, m: &str) {
        self.log(m); self.stop_core(); self.state = State::Failed; self.since = None;
        let _ = self.tx.send(Event::State(State::Failed)); let _ = self.tx.send(Event::Toast(m.into()));
    }

    /// Called by the platform shell (any thread via the app) with the result of `vpn_start`, or when the system revokes the VPN.
    pub fn vpn_event(&mut self, up: bool) {
        match (up, self.state) {
            (true, State::Connecting) => { self.state = State::On; self.since = Some(Instant::now()); self.log("Tunnel up"); let _ = self.tx.send(Event::State(State::On)); }
            (false, State::Connecting) => self.fail("VPN permission denied or tunnel failed"),
            (false, State::On) => { self.stop_core(); self.state = State::Off; self.since = None; self.log("VPN stopped by system"); let _ = self.tx.send(Event::State(State::Off)); }
            _ => {}
        }
    }

    /// Latency test for the given profiles, 4 at a time. Results arrive as `Event::Ping`. 0 = timeout.
    pub fn test_pings(&mut self, ps: Vec<Profile>) {
        let queue = Arc::new(Mutex::new(ps));
        let workers = 4.min(queue.lock().unwrap().len());
        for _ in 0..workers {
            let (q, core, tx, n) = (queue.clone(), self.core.clone(), self.tx.clone(), self.pings_inflight.clone());
            *n.lock().unwrap() += 1;
            std::thread::spawn(move || {
                loop {
                    let Some(p) = q.lock().unwrap().pop() else { break };
                    let ms = core.ping(&xray::probe(&p).to_string(), PROBE_URL);
                    let _ = tx.send(Event::Ping(p.id, if ms > 0 { (ms as u32).min(9998) } else { 9999 }));
                }
                *n.lock().unwrap() -= 1;
            });
        }
    }
    pub fn pinging(&self) -> bool { *self.pings_inflight.lock().unwrap() > 0 }

    /// Fetch every subscription URL on a worker thread (through the tunnel when it is up). Bodies arrive as `Event::SubBody`.
    pub fn update_subscriptions(&mut self, store: &Store) {
        let port = if self.state == State::On { store.opts.socks_port } else { 0 };
        for g in 1..store.groups.len() {
            let url = store.groups[g].url.clone();
            if url.is_empty() { continue; }
            let (core, tx) = (self.core.clone(), self.tx.clone());
            std::thread::spawn(move || { let _ = tx.send(Event::SubBody(g, core.http_get(&url, port))); });
        }
    }

    /// Call every frame (cheap). Updates traffic about once a second and returns pending events.
    pub fn poll(&mut self, store: &mut Store) -> Vec<Event> {
        if self.state == State::On && self.last_poll.is_none_or(|t| t.elapsed().as_secs_f32() >= 1.0) {
            let dt = self.last_poll.map(|t| t.elapsed().as_secs_f64()).unwrap_or(1.0).max(0.1);
            self.last_poll = Some(Instant::now());
            let (mut up, mut down) = (0u64, 0u64);
            for e in self.core.stats().split(';').filter(|e| !e.is_empty()) {
                let mut it = e.split(',');
                let (tag, dir, v) = (it.next().unwrap_or(""), it.next().unwrap_or(""), it.next().and_then(|v| v.parse::<u64>().ok()).unwrap_or(0));
                if tag != "proxy" { continue; }
                if dir == "uplink" { up += v } else { down += v }
            }
            self.traffic = Traffic { up: self.traffic.up + up, down: self.traffic.down + down, up_rate: (up as f64 / dt) as u64, down_rate: (down as f64 / dt) as u64 };
        } else if self.state != State::On { self.last_poll = None; }
        let mut v = vec![];
        while let Ok(e) = self.rx.try_recv() {
            match e {
                Event::Ping(id, ms) => { store.set_ping(id, ms); v.push(e); }
                Event::SubBody(g, r) if g < store.groups.len() => match r {
                    Ok(body) => {
                        let n = store.apply_subscription(g, &body);
                        self.log(format!("Subscription {}: {n} configs", store.groups[g].name));
                        let _ = store.save(); v.push(Event::SubscriptionUpdated(g, n));
                    }
                    Err(m) => { self.log(format!("Subscription {}: {m}", store.groups[g].name)); v.push(Event::Toast(format!("{}: {m}", store.groups[g].name))); }
                },
                e => v.push(e),
            }
        }
        v
    }
}

// ---- test doubles -------------------------------------------------------------------------------------------------

#[derive(Default)]
pub struct MockCore { pub started: Mutex<Vec<String>>, pub fail: Mutex<bool>, pub stat: Mutex<String> }
impl Core for MockCore {
    fn init(&self, _: &str, _: &str) {}
    fn start(&self, cfg: &str, _: i32) -> Result<(), String> { if *self.fail.lock().unwrap() { return Err("boom".into()); } self.started.lock().unwrap().push(cfg.into()); Ok(()) }
    fn stop(&self) -> Result<(), String> { Ok(()) }
    fn stats(&self) -> String { std::mem::take(&mut *self.stat.lock().unwrap()) }
    fn ping(&self, cfg: &str, _: &str) -> i64 { if cfg.contains("down.io") { -1 } else { 42 } }
    fn http_get(&self, _: &str, _: u16) -> Result<String, String> { Ok("vless://u@n.io:1#N".into()) }
    fn version(&self) -> String { "mock".into() }
}
/// Host/no-op platform: pretends the tunnel comes up when asked.
#[derive(Default)]
pub struct NullPlatform { pub calls: Mutex<Vec<String>> }
impl Platform for NullPlatform {
    fn vpn_start(&self, p: u16, _: u32, _: bool, _: &[String], _: bool) { self.calls.lock().unwrap().push(format!("start:{p}")); }
    fn vpn_stop(&self) { self.calls.lock().unwrap().push("stop".into()); }
    fn clipboard(&self) -> String { String::new() }
    fn copy(&self, _: &str) {}
    fn share(&self, _: &str) {}
    fn scan_qr(&self) {}
    fn installed_apps(&self) -> String { String::new() }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn setup() -> (Engine, Store, Arc<MockCore>, Arc<NullPlatform>) {
        let d = std::env::temp_dir().join(format!("aras-eng-{}", std::process::id()));
        let mut s = Store::new(d);
        s.import_text("vless://u@a.io:1#A\ntrojan://p@down.io:2#B", 0);
        let (c, p) = (Arc::new(MockCore::default()), Arc::new(NullPlatform::default()));
        (Engine::new(c.clone(), p.clone()), s, c, p)
    }
    #[test]
    fn connect_flow_and_traffic() {
        let (mut e, mut s, c, p) = setup();
        e.connect(&s);
        assert_eq!(e.state, State::Connecting);
        assert_eq!(c.started.lock().unwrap().len(), 1);
        assert_eq!(p.calls.lock().unwrap()[0], "start:10808");
        e.vpn_event(true); assert_eq!(e.state, State::On);
        *c.stat.lock().unwrap() = "proxy,uplink,100;proxy,downlink,900;direct,uplink,5;".into();
        e.poll(&mut s);
        assert_eq!((e.traffic.up, e.traffic.down), (100, 900));
        e.disconnect(); assert_eq!(e.state, State::Off);
        assert_eq!(p.calls.lock().unwrap().last().unwrap(), "stop");
    }
    #[test]
    fn failures() {
        let (mut e, s, c, _) = setup();
        *c.fail.lock().unwrap() = true; e.connect(&s); assert_eq!(e.state, State::Failed);
        *c.fail.lock().unwrap() = false; e.connect(&s); e.vpn_event(false); assert_eq!(e.state, State::Failed);
        let (mut e2, s2, _, _) = setup(); e2.connect(&s2); e2.vpn_event(true); e2.vpn_event(false); assert_eq!(e2.state, State::Off);
    }
    #[test]
    fn pings_and_subscriptions() {
        let (mut e, mut s, _, _) = setup();
        e.test_pings(s.profiles.clone());
        let t = Instant::now(); let mut got = 0;
        while got < 2 && t.elapsed().as_secs() < 5 { got += e.poll(&mut s).iter().filter(|x| matches!(x, Event::Ping(..))).count(); std::thread::sleep(std::time::Duration::from_millis(10)); }
        assert_eq!(got, 2);
        assert_eq!((s.profiles[0].ping, s.profiles[1].ping), (42, 9999));
        let g = s.add_group("sub", "http://x"); e.update_subscriptions(&s);
        let t = Instant::now();
        while s.profiles.iter().filter(|p| p.group == g).count() == 0 && t.elapsed().as_secs() < 5 { e.poll(&mut s); std::thread::sleep(std::time::Duration::from_millis(10)); }
        assert_eq!(s.profiles.iter().filter(|p| p.group == g).count(), 1);
    }
}

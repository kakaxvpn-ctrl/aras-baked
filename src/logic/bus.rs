//! Events pushed by the platform shell from any thread (JNI callbacks); the UI drains them every frame.
use std::sync::Mutex;

#[derive(Debug, PartialEq)]
pub enum Ext { Vpn(bool), Qr(String) }

static Q: Mutex<Vec<Ext>> = Mutex::new(Vec::new());
pub fn push(e: Ext) { if let Ok(mut q) = Q.lock() { q.push(e); } }
pub fn drain() -> Vec<Ext> { Q.lock().map(|mut q| std::mem::take(&mut *q)).unwrap_or_default() }
pub fn pending() -> bool { Q.lock().map(|q| !q.is_empty()).unwrap_or(false) }

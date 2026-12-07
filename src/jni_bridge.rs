//! JNI glue to the Kotlin shell (MainActivity / ArasVpnService). Only platform calls live here.
use crate::logic::bus::{self, Ext};
use crate::logic::engine::Platform;
use jni::objects::{GlobalRef, JClass, JObject, JString, JValue};
use jni::sys::jboolean;
use jni::{JNIEnv, JavaVM};

pub struct AndroidPlatform { vm: JavaVM, activity: GlobalRef }

impl AndroidPlatform {
    /// `vm` and `activity` come from `AndroidApp::vm_as_ptr()` / `activity_as_ptr()`.
    pub fn new(vm: *mut std::ffi::c_void, activity: *mut std::ffi::c_void) -> Option<AndroidPlatform> {
        let vm = unsafe { JavaVM::from_raw(vm.cast()) }.ok()?;
        let activity = {
            let env = vm.attach_current_thread().ok()?;
            let obj = unsafe { JObject::from_raw(activity.cast()) };
            env.new_global_ref(obj).ok()?
        };
        Some(AndroidPlatform { vm, activity })
    }

    fn call(&self, name: &str, sig: &str, args: &[JValue]) -> bool {
        let Ok(mut env) = self.vm.attach_current_thread_permanently() else { return false };
        let ok = env.call_method(&self.activity, name, sig, args).is_ok();
        if env.exception_check().unwrap_or(false) { let _ = env.exception_describe(); let _ = env.exception_clear(); return false; }
        ok
    }

    fn string_call(&self, name: &str) -> String {
        let mut env = match self.vm.attach_current_thread_permanently() { Ok(e) => e, Err(_) => return String::new() };
        let r = env.call_method(&self.activity, name, "()Ljava/lang/String;", &[]);
        if env.exception_check().unwrap_or(false) { let _ = env.exception_clear(); return String::new(); }
        let Ok(v) = r else { return String::new() };
        let Ok(o) = v.l() else { return String::new() };
        env.get_string(&JString::from(o)).map(|s| s.into()).unwrap_or_default()
    }

    fn with_str(&self, name: &str, text: &str) {
        let Ok(mut env) = self.vm.attach_current_thread_permanently() else { return };
        let Ok(js) = env.new_string(text) else { return };
        let _ = env.call_method(&self.activity, name, "(Ljava/lang/String;)V", &[JValue::Object(&js)]);
        if env.exception_check().unwrap_or(false) { let _ = env.exception_clear(); }
    }
}

impl Platform for AndroidPlatform {
    fn vpn_start(&self, socks_port: u16, mtu: u32, ipv6: bool, apps: &[String], bypass: bool) {
        let Ok(mut env) = self.vm.attach_current_thread_permanently() else { return };
        let Ok(js) = env.new_string(apps.join(",")) else { return };
        let r = env.call_method(&self.activity, "vpnStart", "(IIZLjava/lang/String;Z)V",
            &[JValue::Int(socks_port as i32), JValue::Int(mtu as i32), JValue::Bool(ipv6 as u8), JValue::Object(&js), JValue::Bool(bypass as u8)]);
        if r.is_err() || env.exception_check().unwrap_or(false) { let _ = env.exception_clear(); bus::push(Ext::Vpn(false)); }
    }
    fn vpn_stop(&self) { let _ = self.call("vpnStop", "()V", &[]); }
    fn clipboard(&self) -> String { self.string_call("clipboard") }
    fn copy(&self, text: &str) { self.with_str("copy", text) }
    fn share(&self, text: &str) { self.with_str("share", text) }
    fn scan_qr(&self) { let _ = self.call("scanQr", "()V", &[]); }
    fn installed_apps(&self) -> String { self.string_call("installedApps") }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_aras_live_Bridge_onVpn(_env: JNIEnv, _class: JClass, up: jboolean) { bus::push(Ext::Vpn(up != 0)); }

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_aras_live_Bridge_onQr(mut env: JNIEnv, _class: JClass, text: JString) {
    if let Ok(s) = env.get_string(&text) { bus::push(Ext::Qr(s.into())); }
}

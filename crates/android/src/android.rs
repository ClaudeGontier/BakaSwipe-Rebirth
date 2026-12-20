//! Android entry point: NativeActivity -> `android_main`.
//!
//! - Data in `filesDir` (same folder as v1: `skipped.json` is picked up as is).
//! - Tokens / filters migrated from `shared_prefs/bakaswipe.xml` (v1).
//! - OAuth redirect: `OAuthRedirectActivity` (Java) writes the URL to `filesDir/oauth_redirect`,
//!   and the app polls it (NativeActivity doesn't forward `onNewIntent`).

use std::path::PathBuf;

use jni::objects::{JObject, JValue};
use jni::{JavaVM, jni_sig, jni_str};
use slint::android::AndroidApp;

struct Android {
    app: AndroidApp,
    files: PathBuf,
}

impl bakaswipe_app::Platform for Android {
    fn config_path(&self) -> PathBuf {
        self.files.join("config.json")
    }
    fn skipped_path(&self) -> PathBuf {
        self.files.join("skipped.json")
    }
    fn open_url(&self, url: &str) -> Result<(), String> {
        open_url(&self.app, url).map_err(|e| e.to_string())
    }
    fn take_redirect(&self) -> Option<String> {
        let path = self.files.join("oauth_redirect");
        let url = std::fs::read_to_string(&path).ok()?;
        let _ = std::fs::remove_file(&path);
        Some(url.trim().to_owned()).filter(|u| !u.is_empty())
    }
    fn legacy_prefs(&self) -> Option<String> {
        std::fs::read_to_string(self.files.parent()?.join("shared_prefs/bakaswipe.xml")).ok()
    }
    fn desktop(&self) -> bool {
        false
    }
    fn minimize(&self) {
        let _ = with_activity(&self.app, |env, activity| {
            env.call_method(activity, jni_str!("moveTaskToBack"), jni_sig!("(Z)Z"), &[JValue::Bool(true)])?;
            Ok(())
        });
    }
}

/// Calls `f` with the activity, on a thread attached to the JVM (Java exception cleared on error).
fn with_activity<T>(
    app: &AndroidApp,
    f: impl for<'l> FnOnce(&mut jni::Env<'l>, &JObject<'l>) -> jni::errors::Result<T>,
) -> jni::errors::Result<T> {
    // Safety: pointers provided by android-activity, valid for the whole app lifetime
    let vm = JavaVM::singleton().unwrap_or_else(|_| unsafe { JavaVM::from_raw(app.vm_as_ptr().cast()) });
    vm.attach_current_thread(|env| {
        let activity = unsafe { JObject::from_raw(env, app.activity_as_ptr().cast()) };
        let r = f(env, &activity);
        if r.is_err() {
            env.exception_clear();
        }
        r
    })
}

/// `startActivity(new Intent(ACTION_VIEW, Uri.parse(url)))`
fn open_url(app: &AndroidApp, url: &str) -> jni::errors::Result<()> {
    with_activity(app, |env, activity| {
        let jurl = env.new_string(url)?;
        let uri = env
            .call_static_method(
                jni_str!("android/net/Uri"),
                jni_str!("parse"),
                jni_sig!("(Ljava/lang/String;)Landroid/net/Uri;"),
                &[JValue::Object(&jurl)],
            )?
            .l()?;
        let action = env.new_string("android.intent.action.VIEW")?;
        let intent = env.new_object(
            jni_str!("android/content/Intent"),
            jni_sig!("(Ljava/lang/String;Landroid/net/Uri;)V"),
            &[JValue::Object(&action), JValue::Object(&uri)],
        )?;
        env.call_method(
            activity,
            jni_str!("startActivity"),
            jni_sig!("(Landroid/content/Intent;)V"),
            &[JValue::Object(&intent)],
        )?;
        Ok(())
    })
}

#[unsafe(no_mangle)]
fn android_main(app: AndroidApp) {
    let files = app.internal_data_path().unwrap_or_else(|| PathBuf::from("/data/data/com.bakaswipe.app/files"));
    if let Err(e) = slint::android::init(app.clone()) {
        eprintln!("BakaSwipe: Slint init: {e}");
        std::process::exit(1);
    }
    if let Err(e) = bakaswipe_app::run(Box::new(Android { app, files })) {
        eprintln!("BakaSwipe: {e}");
    }
    // Activity destroyed: Slint can't be re-initialized in the same process, so start from scratch
    // on next launch (config and Not watched list are already on disk).
    std::process::exit(0);
}

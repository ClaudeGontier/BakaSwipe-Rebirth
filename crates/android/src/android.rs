//! Point d'entrée Android : NativeActivity -> `android_main`.
//!
//! - Données dans `filesDir` (même dossier que la v1 : `skipped.json` est repris tel quel).
//! - Migration des tokens / filtres depuis `shared_prefs/bakaswipe.xml` (v1).
//! - Retour OAuth : `OAuthRedirectActivity` (Java) écrit l'URL dans `filesDir/oauth_redirect`,
//!   l'app la lit régulièrement (NativeActivity ne transmet pas `onNewIntent`).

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

/// Appelle `f` avec l'activité, sur un thread attaché à la JVM (exception Java effacée en cas d'erreur).
fn with_activity<T>(
    app: &AndroidApp,
    f: impl for<'l> FnOnce(&mut jni::Env<'l>, &JObject<'l>) -> jni::errors::Result<T>,
) -> jni::errors::Result<T> {
    // Safety : pointeurs fournis par android-activity, valides pendant toute la vie de l'app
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
        eprintln!("BakaSwipe : init Slint : {e}");
        std::process::exit(1);
    }
    if let Err(e) = bakaswipe_app::run(Box::new(Android { app, files })) {
        eprintln!("BakaSwipe : {e}");
    }
    // Activité détruite : Slint ne peut pas être réinitialisé dans le même processus, on repart de zéro
    // au prochain lancement (config et « Pas vu » sont déjà sur disque).
    std::process::exit(0);
}

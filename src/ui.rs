//! Android front end: window, touches, the back button and the permission.

use crate::app::{Action, App, Key, Touch};
use crate::ime::{self, Ime};
use crate::lang::{fill, message, tr};
use crate::library::Root;
use crate::loader::{Loader, Places};
use crate::store::Store;
use crate::web::Internet;
use android_activity::input::{InputEvent, KeyAction, Keycode, MotionAction};
use android_activity::{AndroidApp, InputStatus, MainEvent, PollEvent, WindowManagerFlags};
use jni::objects::{JObject, JValue};
use jni::{JNIEnv, JavaVM};
use ndk::configuration::UiModeNight;
use ndk::hardware_buffer_format::HardwareBufferFormat;
use std::path::PathBuf;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::Duration;

const PACKAGE: &str = "com.example.rustmanga";

/// Runs Java calls; a thrown exception is cleared and becomes `None`.
fn java<T>(app: &AndroidApp, f: impl FnOnce(&mut JNIEnv, &JObject) -> jni::errors::Result<T>) -> Option<T> {
    // SAFETY: both pointers come from the running activity, which outlives
    // this call, and the activity reference is only borrowed here.
    let vm = unsafe { JavaVM::from_raw(app.vm_as_ptr().cast()) }.ok()?;
    let activity = unsafe { JObject::from_raw(app.activity_as_ptr().cast()) };
    java_with(&vm, |env| f(env, &activity))
}

pub(crate) fn java_with<T>(vm: &JavaVM, f: impl FnOnce(&mut JNIEnv) -> jni::errors::Result<T>) -> Option<T> {
    let mut env = vm.attach_current_thread_permanently().ok()?;
    let result = env.with_local_frame(16, f);
    if env.exception_check().unwrap_or(false) {
        let _ = env.exception_clear();
    }
    result.ok()
}

/// The highest refresh rate the display offers, such as 120 Hz.
fn fastest_rate(app: &AndroidApp) -> Option<f32> {
    java(app, |env, activity| {
        let manager = env.call_method(activity, "getWindowManager", "()Landroid/view/WindowManager;", &[])?.l()?;
        let display = env.call_method(&manager, "getDefaultDisplay", "()Landroid/view/Display;", &[])?.l()?;
        let modes = env.call_method(&display, "getSupportedModes", "()[Landroid/view/Display$Mode;", &[])?.l()?;
        let modes = jni::objects::JObjectArray::from(modes);
        let mut best = 0.0f32;
        for i in 0..env.get_array_length(&modes)? {
            let mode = env.get_object_array_element(&modes, i)?;
            best = best.max(env.call_method(&mode, "getRefreshRate", "()F", &[])?.f()?);
        }
        Ok(best)
    })
    .filter(|r| *r > 0.0)
}

/// Asks Android for the display's highest refresh rate while the app draws:
/// without this, many phones keep apps at 60 Hz on a 90 or 120 Hz screen.
fn ask_fast_frames(android: &AndroidApp) {
    use std::ffi::{c_char, c_int, c_void};
    extern "C" {
        fn dlopen(name: *const c_char, flags: c_int) -> *mut c_void;
        fn dlsym(lib: *mut c_void, name: *const c_char) -> *mut c_void;
    }
    type SetRate = unsafe extern "C" fn(*mut c_void, f32, i8) -> i32;
    type SetRateAlways = unsafe extern "C" fn(*mut c_void, f32, i8, i8) -> i32;
    let Some(win) = android.native_window() else { return };
    let rate = fastest_rate(android).unwrap_or(120.0);
    let window = win.ptr().as_ptr().cast::<c_void>();
    // Looked up at run time: these exist from Android 11 and 12 on.
    // SAFETY: libandroid is always loaded in an app; the symbols, when found,
    // have the signatures of the NDK headers, and the window is alive.
    unsafe {
        let lib = dlopen(c"libandroid.so".as_ptr(), 2);
        if lib.is_null() {
            return;
        }
        let always = dlsym(lib, c"ANativeWindow_setFrameRateWithChangeStrategy".as_ptr());
        if !always.is_null() {
            let f: SetRateAlways = std::mem::transmute(always);
            // Default compatibility; change the display's rate even if it shows.
            f(window, rate, 0, 1);
            return;
        }
        let plain = dlsym(lib, c"ANativeWindow_setFrameRate".as_ptr());
        if !plain.is_null() {
            let f: SetRate = std::mem::transmute(plain);
            f(window, rate, 0);
        }
    }
}

/// The system's monotonic clock, in which the display tells its times as well.
fn clock() -> f64 {
    let mut t = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    // SAFETY: only writes to `t`.
    unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut t) };
    t.tv_sec as f64 + t.tv_nsec as f64 * 1e-9
}

/// When the display began the frame that is to be drawn, in nanoseconds, or 0.
static BEAT: AtomicI64 = AtomicI64::new(0);

/// Asks to be woken, once, as the display begins its next frame. Frames drawn
/// in step with it move evenly; drawn whenever the last one was ready, some
/// would come too late and others twice in one go.
fn ask_beat() {
    use std::ffi::c_void;
    #[link(name = "android")]
    extern "C" {
        fn AChoreographer_getInstance() -> *mut c_void;
        fn AChoreographer_postFrameCallback64(from: *mut c_void, call: extern "C" fn(i64, *mut c_void), data: *mut c_void);
    }
    extern "C" fn beat(nanos: i64, _: *mut c_void) {
        BEAT.store(nanos, Ordering::Relaxed);
    }
    // SAFETY: runs on the app's own thread, which has a looper; the callback
    // is called by that looper and uses nothing but the static above.
    unsafe {
        let from = AChoreographer_getInstance();
        if !from.is_null() {
            AChoreographer_postFrameCallback64(from, beat, std::ptr::null_mut());
        }
    }
}

fn has_permission(app: &AndroidApp) -> bool {
    java(app, |env, _| {
        env.call_static_method("android/os/Environment", "isExternalStorageManager", "()Z", &[])?.z()
    })
    .unwrap_or(false)
}

fn open_settings(app: &AndroidApp, action: &str, with_package: bool) -> bool {
    java(app, |env, activity| {
        let action = env.new_string(action)?;
        let intent =
            env.new_object("android/content/Intent", "(Ljava/lang/String;)V", &[JValue::Object(&action)])?;
        if with_package {
            let uri = env.new_string(format!("package:{PACKAGE}"))?;
            let uri = env
                .call_static_method(
                    "android/net/Uri",
                    "parse",
                    "(Ljava/lang/String;)Landroid/net/Uri;",
                    &[JValue::Object(&uri)],
                )?
                .l()?;
            env.call_method(
                &intent,
                "setData",
                "(Landroid/net/Uri;)Landroid/content/Intent;",
                &[JValue::Object(&uri)],
            )?;
        }
        env.call_method(activity, "startActivity", "(Landroid/content/Intent;)V", &[JValue::Object(&intent)])?;
        Ok(())
    })
    .is_some()
}

/// The text the clipboard holds, if any.
fn clipboard(app: &AndroidApp) -> Option<String> {
    java(app, |env, activity| {
        let name = env.new_string("clipboard")?;
        let manager =
            env.call_method(activity, "getSystemService", "(Ljava/lang/String;)Ljava/lang/Object;", &[JValue::Object(&name)])?.l()?;
        let clip = env.call_method(&manager, "getPrimaryClip", "()Landroid/content/ClipData;", &[])?.l()?;
        if clip.is_null() || env.call_method(&clip, "getItemCount", "()I", &[])?.i()? == 0 {
            return Ok(None);
        }
        let item = env.call_method(&clip, "getItemAt", "(I)Landroid/content/ClipData$Item;", &[JValue::Int(0)])?.l()?;
        let text = env
            .call_method(&item, "coerceToText", "(Landroid/content/Context;)Ljava/lang/CharSequence;", &[JValue::Object(activity)])?
            .l()?;
        if text.is_null() {
            return Ok(None);
        }
        let text = env.call_method(&text, "toString", "()Ljava/lang/String;", &[])?.l()?;
        let text: String = env.get_string(&text.into())?.into();
        Ok(Some(text))
    })
    .flatten()
}

const APK: &str = "application/vnd.android.package-archive";

/// An intent that opens an address, or content, with whatever app handles it.
fn view_intent<'a>(env: &mut JNIEnv<'a>, uri: &JObject, mime: Option<&str>) -> jni::errors::Result<JObject<'a>> {
    let action = env.new_string("android.intent.action.VIEW")?;
    let intent = env.new_object("android/content/Intent", "(Ljava/lang/String;)V", &[JValue::Object(&action)])?;
    if let Some(mime) = mime {
        let mime = env.new_string(mime)?;
        env.call_method(
            &intent,
            "setDataAndType",
            "(Landroid/net/Uri;Ljava/lang/String;)Landroid/content/Intent;",
            &[JValue::Object(uri), JValue::Object(&mime)],
        )?;
    } else {
        env.call_method(&intent, "setData", "(Landroid/net/Uri;)Landroid/content/Intent;", &[JValue::Object(uri)])?;
    }
    // FLAG_GRANT_READ_URI_PERMISSION
    env.call_method(&intent, "addFlags", "(I)Landroid/content/Intent;", &[JValue::Int(1)])?;
    Ok(intent)
}

fn view(env: &mut JNIEnv, activity: &JObject, uri: &JObject, mime: Option<&str>) -> jni::errors::Result<()> {
    let intent = view_intent(env, uri, mime)?;
    // FLAG_ACTIVITY_NEW_TASK
    env.call_method(&intent, "addFlags", "(I)Landroid/content/Intent;", &[JValue::Int(0x1000_0000)])?;
    env.call_method(activity, "startActivity", "(Landroid/content/Intent;)V", &[JValue::Object(&intent)])?;
    Ok(())
}

fn parse_uri<'a>(env: &mut JNIEnv<'a>, text: &str) -> jni::errors::Result<JObject<'a>> {
    let text = env.new_string(text)?;
    env.call_static_method("android/net/Uri", "parse", "(Ljava/lang/String;)Landroid/net/Uri;", &[JValue::Object(&text)])?.l()
}

fn open_page(app: &AndroidApp, url: &str) -> bool {
    java(app, |env, activity| {
        let uri = parse_uri(env, url)?;
        view(env, activity, &uri, None)
    })
    .is_some()
}

/// The downloaded package and its copy in Downloads, which the installer
/// may read.
static PUBLISHED: std::sync::Mutex<Option<(PathBuf, String)>> = std::sync::Mutex::new(None);

/// Copies a downloaded package to Downloads, in place of earlier copies,
/// and gives the content address of the copy.
fn publish(app: &AndroidApp, file: &std::path::Path) -> Option<String> {
    if let Some((f, uri)) = PUBLISHED.lock().unwrap().as_ref() {
        if f == file {
            return Some(uri.clone());
        }
    }
    let uri = insert(app, "Downloads", "RustManga-update", "apk", APK, file)?;
    *PUBLISHED.lock().unwrap() = Some((file.to_path_buf(), uri.clone()));
    Some(uri)
}

/// Copies a file to where other apps may read it, as `name` in one of
/// Android's collections, in place of what had this name before. Gives the
/// content address of the copy.
fn insert(app: &AndroidApp, collection: &str, name: &str, ending: &str, mime: &str, file: &std::path::Path) -> Option<String> {
    let data = std::fs::read(file).ok()?;
    java(app, |env, activity| {
        let resolver = env.call_method(activity, "getContentResolver", "()Landroid/content/ContentResolver;", &[])?.l()?;
        let class = format!("android/provider/MediaStore${collection}");
        let downloads = env.get_static_field(class, "EXTERNAL_CONTENT_URI", "Landroid/net/Uri;")?.l()?;
        let old = env.new_string(format!("_display_name LIKE '{name}%'"))?;
        let none = JObject::null();
        let _ = env.call_method(
            &resolver,
            "delete",
            "(Landroid/net/Uri;Ljava/lang/String;[Ljava/lang/String;)I",
            &[JValue::Object(&downloads), JValue::Object(&old), JValue::Object(&none)],
        );
        if env.exception_check()? {
            env.exception_clear()?;
        }
        let values = env.new_object("android/content/ContentValues", "()V", &[])?;
        for (k, v) in [("_display_name", format!("{name}.{ending}").as_str()), ("mime_type", mime)] {
            let (k, v) = (env.new_string(k)?, env.new_string(v)?);
            env.call_method(&values, "put", "(Ljava/lang/String;Ljava/lang/String;)V", &[JValue::Object(&k), JValue::Object(&v)])?;
        }
        let uri = env
            .call_method(
                &resolver,
                "insert",
                "(Landroid/net/Uri;Landroid/content/ContentValues;)Landroid/net/Uri;",
                &[JValue::Object(&downloads), JValue::Object(&values)],
            )?
            .l()?;
        if uri.is_null() {
            return Err(jni::errors::Error::NullPtr("insert"));
        }
        let out = env
            .call_method(&resolver, "openOutputStream", "(Landroid/net/Uri;)Ljava/io/OutputStream;", &[JValue::Object(&uri)])?
            .l()?;
        for part in data.chunks(1 << 20) {
            let bytes = env.byte_array_from_slice(part)?;
            env.call_method(&out, "write", "([B)V", &[JValue::Object(&bytes)])?;
            env.delete_local_ref(bytes)?;
        }
        env.call_method(&out, "close", "()V", &[])?;
        let text = env.call_method(&uri, "toString", "()Ljava/lang/String;", &[])?.l()?;
        let text: String = env.get_string(&text.into())?.into();
        Ok(text)
    })
}

/// Lets the user pick an app to give a picture to.
fn share(app: &AndroidApp, file: &std::path::Path) -> bool {
    let ending = file.extension().and_then(|e| e.to_str()).unwrap_or("jpg");
    let mime = format!("image/{}", if ending == "jpg" { "jpeg" } else { ending });
    let uri = insert(app, "Images$Media", "RustManga-page", ending, &mime, file);
    let _ = std::fs::remove_file(file);
    let Some(uri) = uri else { return false };
    java(app, |env, activity| {
        let uri = parse_uri(env, &uri)?;
        let (action, mime) = (env.new_string("android.intent.action.SEND")?, env.new_string(&mime)?);
        let intent = env.new_object("android/content/Intent", "(Ljava/lang/String;)V", &[JValue::Object(&action)])?;
        env.call_method(&intent, "setType", "(Ljava/lang/String;)Landroid/content/Intent;", &[JValue::Object(&mime)])?;
        let stream = env.new_string("android.intent.extra.STREAM")?;
        env.call_method(
            &intent,
            "putExtra",
            "(Ljava/lang/String;Landroid/os/Parcelable;)Landroid/content/Intent;",
            &[JValue::Object(&stream), JValue::Object(&uri)],
        )?;
        // FLAG_GRANT_READ_URI_PERMISSION
        env.call_method(&intent, "addFlags", "(I)Landroid/content/Intent;", &[JValue::Int(1)])?;
        let none = JObject::null();
        let chooser = env
            .call_static_method(
                "android/content/Intent",
                "createChooser",
                "(Landroid/content/Intent;Ljava/lang/CharSequence;)Landroid/content/Intent;",
                &[JValue::Object(&intent), JValue::Object(&none)],
            )?
            .l()?;
        env.call_method(activity, "startActivity", "(Landroid/content/Intent;)V", &[JValue::Object(&chooser)])?;
        Ok(())
    })
    .is_some()
}

/// Opens Android's dialog that installs a downloaded package.
fn install(app: &AndroidApp, file: &std::path::Path) -> bool {
    let Some(uri) = publish(app, file) else { return false };
    java(app, |env, activity| {
        let uri = parse_uri(env, &uri)?;
        view(env, activity, &uri, Some(APK))
    })
    .is_some()
}

/// Shows or replaces the notification about an update. With a package, a
/// tap installs it; without, it shows a download going on, or a failure.
fn notify(app: &AndroidApp, title: &str, text: &str, package: Option<&str>, busy: bool) -> bool {
    java(app, |env, activity| {
        let service = env.new_string("notification")?;
        let manager =
            env.call_method(activity, "getSystemService", "(Ljava/lang/String;)Ljava/lang/Object;", &[JValue::Object(&service)])?.l()?;
        let id = env.new_string("updates")?;
        let label = env.new_string(tr("App updates"))?;
        // IMPORTANCE_DEFAULT: in the list and the status bar, with a sound.
        let channel = env.new_object(
            "android/app/NotificationChannel",
            "(Ljava/lang/String;Ljava/lang/CharSequence;I)V",
            &[JValue::Object(&id), JValue::Object(&label), JValue::Int(3)],
        )?;
        env.call_method(&manager, "createNotificationChannel", "(Landroid/app/NotificationChannel;)V", &[JValue::Object(&channel)])?;
        let builder = env.new_object(
            "android/app/Notification$Builder",
            "(Landroid/content/Context;Ljava/lang/String;)V",
            &[JValue::Object(activity), JValue::Object(&id)],
        )?;
        let b = "Landroid/app/Notification$Builder;";
        let icon = if busy { "stat_sys_download" } else { "stat_sys_download_done" };
        let icon = env.get_static_field("android/R$drawable", icon, "I")?.i()?;
        env.call_method(&builder, "setSmallIcon", format!("(I){b}"), &[JValue::Int(icon)])?;
        for (method, value) in [("setContentTitle", title), ("setContentText", text)] {
            let value = env.new_string(value)?;
            env.call_method(&builder, method, format!("(Ljava/lang/CharSequence;){b}"), &[JValue::Object(&value)])?;
        }
        if busy {
            env.call_method(&builder, "setProgress", format!("(IIZ){b}"), &[JValue::Int(0), JValue::Int(0), JValue::Bool(1)])?;
            env.call_method(&builder, "setOngoing", format!("(Z){b}"), &[JValue::Bool(1)])?;
        } else {
            env.call_method(&builder, "setAutoCancel", format!("(Z){b}"), &[JValue::Bool(1)])?;
        }
        if let Some(package) = package {
            let uri = parse_uri(env, package)?;
            let intent = view_intent(env, &uri, Some(APK))?;
            // FLAG_IMMUTABLE | FLAG_UPDATE_CURRENT
            let tap = env
                .call_static_method(
                    "android/app/PendingIntent",
                    "getActivity",
                    "(Landroid/content/Context;ILandroid/content/Intent;I)Landroid/app/PendingIntent;",
                    &[JValue::Object(activity), JValue::Int(0), JValue::Object(&intent), JValue::Int(0x0C00_0000)],
                )?
                .l()?;
            env.call_method(&builder, "setContentIntent", format!("(Landroid/app/PendingIntent;){b}"), &[JValue::Object(&tap)])?;
        }
        let note = env.call_method(&builder, "build", "()Landroid/app/Notification;", &[])?.l()?;
        env.call_method(&manager, "notify", "(ILandroid/app/Notification;)V", &[JValue::Int(7), JValue::Object(&note)])?;
        Ok(())
    })
    .is_some()
}

/// Android 13 and later show notifications only with the user's leave.
fn ask_notifications(app: &AndroidApp) {
    java(app, |env, activity| {
        let sdk = env.get_static_field("android/os/Build$VERSION", "SDK_INT", "I")?.i()?;
        if sdk < 33 {
            return Ok(());
        }
        let permission = env.new_string("android.permission.POST_NOTIFICATIONS")?;
        let granted = env.call_method(activity, "checkSelfPermission", "(Ljava/lang/String;)I", &[JValue::Object(&permission)])?.i()?;
        if granted != 0 {
            let list = env.new_object_array(1, "java/lang/String", &permission)?;
            env.call_method(activity, "requestPermissions", "([Ljava/lang/String;I)V", &[JValue::Object(&list), JValue::Int(7)])?;
        }
        Ok(())
    });
}

fn perform(android: &AndroidApp, app: &mut App) {
    for action in std::mem::take(&mut app.actions) {
        match action {
            Action::AskPermission => {
                // Some devices lack the per-app page; the list always exists.
                let _ = open_settings(android, "android.settings.MANAGE_APP_ALL_FILES_ACCESS_PERMISSION", true)
                    || open_settings(android, "android.settings.MANAGE_ALL_FILES_ACCESS_PERMISSION", false);
            }
            Action::Paste => match clipboard(android) {
                // One line: a field here holds a name or an address.
                Some(text) if !text.trim().is_empty() => app.text(text.split_whitespace().collect::<Vec<_>>().join(" ").as_str()),
                _ => app.say(tr("Nothing to paste")),
            },
            Action::Install(file) => {
                if !install(android, &file) {
                    app.say(tr("Cannot open the installer"));
                }
            }
            Action::AskNotifications => ask_notifications(android),
            Action::Downloading(version) => {
                notify(android, &fill("Downloading RustManga {}", &[&version]), tr("The update is on its way"), None, true);
            }
            Action::Downloaded(file, version) => match publish(android, &file) {
                Some(uri) => {
                    notify(android, &fill("RustManga {} is downloaded", &[&version]), tr("Tap to install the update"), Some(&uri), false);
                }
                None => {
                    notify(android, tr("The update failed"), tr("Cannot save the downloaded package"), None, false);
                }
            },
            Action::UpdateFailed(why) => {
                notify(android, tr("The update could not be downloaded"), &message(&why), None, false);
            }
            Action::Open(url) => {
                if !open_page(android, &url) {
                    app.say(tr("No browser found"));
                }
            }
            Action::Share(file) => {
                if !share(android, &file) {
                    app.say(tr("Cannot share the page"));
                }
            }
            // Android finds the library and the backups by itself; an
            // update installs as a new start.
            Action::ChooseFolder | Action::ChooseBackup | Action::SaveBackup(_) | Action::Restart => {}
            Action::KeepScreenOn(on) => {
                let flag = WindowManagerFlags::KEEP_SCREEN_ON;
                let none = WindowManagerFlags::empty();
                if on {
                    android.set_window_flags(flag, none);
                } else {
                    android.set_window_flags(none, flag);
                }
            }
        }
    }
}

/// Passes on the system's theme and language.
fn dress(android: &AndroidApp, app: &mut App) {
    let config = android.config();
    let light = config.ui_mode_night() == UiModeNight::No;
    app.set_system(light, config.language().as_deref().unwrap_or(""));
}

/// `keys` is how much the system's keyboard covers.
fn draw(android: &AndroidApp, app: &mut App, keys: f32) {
    let Some(win) = android.native_window() else { return };
    if win.set_buffers_geometry(0, 0, Some(HardwareBufferFormat::R8G8B8X8_UNORM)).is_err() {
        return;
    }
    let Ok(mut buf) = win.lock(None) else { return };
    let (w, h, stride) = (buf.width(), buf.height(), buf.stride());
    if w == 0 || h == 0 {
        return;
    }
    let dp = android.config().density().map_or(w.min(h) as f32 / 400.0, |d| d as f32 / 160.0);
    let c = android.content_rect();
    let known = c.right > c.left && c.bottom > c.top;
    let (top, bottom) = if known { (c.top as f32, h as f32 - c.bottom as f32) } else { (0.0, 0.0) };
    // Some versions of Android count the keyboard in; the app does so itself.
    let bottom = if keys > 0.0 && bottom >= keys { bottom - keys } else { bottom };
    app.set_view(w as f32, h as f32, dp, top.max(36.0 * dp), bottom.max(20.0 * dp));
    let frame = app.render();
    // SAFETY: the locked buffer holds stride * height pixels of 4 bytes each,
    // and the guard keeps it locked for as long as this slice is used.
    let px = unsafe { std::slice::from_raw_parts_mut(buf.bits() as *mut u32, stride * h) };
    for (to, from) in px.chunks_exact_mut(stride).zip(frame.chunks_exact(w)) {
        to[..w].copy_from_slice(from);
    }
}

#[no_mangle]
fn android_main(android: AndroidApp) {
    let private = android.internal_data_path();
    let store = Store::load(private.as_ref().map(|p| p.join("state.tsv")));
    let waker = android.create_waker();
    // Downloads survive an update or removal of the app there.
    let storage = PathBuf::from("/storage/emulated/0");
    let pictures = Some(storage.join("Pictures/RustManga"));
    let places = Places { pictures, ..Places::new(private.as_deref(), Some(storage.join("RustManga"))) };
    let loader = Loader::new(places, Internet::new(), move || waker.wake());
    let mut app = App::new(Some(Root::Storage(storage)), store, loader, has_permission(&android));
    dress(&android, &mut app);
    let mut ime = Ime::new(&android);
    // SAFETY: only changes how this thread is scheduled: as one that draws.
    unsafe {
        libc::setpriority(libc::PRIO_PROCESS, 0, -8);
    }
    // Something changed since the last frame.
    let mut redraw = true;
    // When a beat of the display was asked for that has not come yet.
    let mut asked: Option<f64> = None;

    loop {
        let mut quit = false;
        let mut resumed = false;
        let mut new_window = false;
        let mut came_back = false;
        let mut dressed = true;
        // Without a beat for long, as with the screen off, time goes on anyway.
        let wait = if asked.is_some() { Some(Duration::from_millis(100)) } else { app.next_frame() };
        // The keyboard is listened to in between, which draws nothing.
        let listen = ime.as_ref().is_some_and(Ime::open) && wait.is_none_or(|w| w > ime::PAUSE);
        let wait = if listen { Some(ime::PAUSE) } else { wait };
        android.poll_events(wait, |event| {
            redraw |= matches!(event, PollEvent::Timeout) && !listen;
            if let PollEvent::Main(e) = event {
                match e {
                    MainEvent::Pause | MainEvent::Stop => {
                        app.pause();
                        app.keyboard_gone();
                    }
                    MainEvent::InitWindow { .. } => {
                        new_window = true;
                        dressed = false;
                        redraw = true;
                    }
                    MainEvent::WindowResized { .. }
                    | MainEvent::RedrawNeeded { .. }
                    | MainEvent::ContentRectChanged { .. }
                    | MainEvent::ConfigChanged { .. } => {
                        dressed = false;
                        redraw = true;
                    }
                    MainEvent::Resume { .. } => {
                        resumed = true;
                        came_back = true;
                    }
                    MainEvent::GainedFocus => resumed = true,
                    MainEvent::Destroy => quit = true,
                    _ => {}
                }
            }
        });
        if new_window {
            ask_fast_frames(&android);
        }
        if quit {
            app.save();
            return;
        }
        if !dressed {
            dress(&android, &mut app);
        }
        if came_back {
            app.came_back();
        }
        if resumed {
            redraw = true;
            if !app.permitted() {
                // The user may be coming back from the settings page.
                app.set_permitted(has_permission(&android));
            }
        }

        let now = clock();
        if asked.is_none() {
            app.tick(now);
        }
        redraw |= app.receive();

        let mut close = false;
        if let Ok(mut events) = android.input_events_iter() {
            while events.next(|event| match event {
                InputEvent::MotionEvent(m) => {
                    let p = m.pointer_at_index(m.pointer_index());
                    let kind = match m.action() {
                        MotionAction::Down | MotionAction::PointerDown => Touch::Down,
                        MotionAction::Up | MotionAction::PointerUp => Touch::Up,
                        MotionAction::Cancel => Touch::Cancel,
                        MotionAction::Move => {
                            for p in m.pointers() {
                                app.touch(Touch::Move, p.pointer_id(), p.x(), p.y(), now);
                            }
                            redraw = true;
                            return InputStatus::Handled;
                        }
                        _ => return InputStatus::Unhandled,
                    };
                    app.touch(kind, p.pointer_id(), p.x(), p.y(), now);
                    redraw = true;
                    InputStatus::Handled
                }
                InputEvent::KeyEvent(k)
                    if matches!(k.key_code(), Keycode::VolumeUp | Keycode::VolumeDown) && app.volume_turns() =>
                {
                    if k.action() == KeyAction::Down {
                        app.key(if k.key_code() == Keycode::VolumeDown { Key::PageDown } else { Key::PageUp });
                        redraw = true;
                    }
                    InputStatus::Handled
                }
                InputEvent::KeyEvent(k) if k.key_code() == Keycode::Enter && (app.typing() || k.action() == KeyAction::Up) => {
                    if k.action() == KeyAction::Down {
                        app.key(Key::Enter);
                        redraw = true;
                    }
                    InputStatus::Handled
                }
                InputEvent::KeyEvent(k) if k.key_code() == Keycode::Back => {
                    if k.action() == KeyAction::Up {
                        close |= !app.back();
                        redraw = true;
                    }
                    InputStatus::Handled
                }
                _ => InputStatus::Unhandled,
            }) {}
        }
        if let Some(ime) = &mut ime {
            redraw |= ime.step(&android, &mut app, now);
        }
        let beat = match (BEAT.swap(0, Ordering::Relaxed), asked) {
            (0, Some(since)) if now - since > 0.09 => Some(now),
            (0, _) => None,
            (nanos, _) => Some(nanos as f64 * 1e-9),
        };
        if let Some(time) = beat {
            asked = None;
            redraw |= app.next_frame().is_some();
            app.tick(time);
        }
        perform(&android, &mut app);
        if close {
            app.save();
            let _ = java(&android, |env, activity| env.call_method(activity, "finish", "()V", &[]).map(|_| ()));
        }
        // A new window or shape is drawn at once, all else on the beat.
        if redraw && (beat.is_some() || !dressed) {
            draw(&android, &mut app, ime.as_ref().map_or(0.0, Ime::height));
            redraw = false;
        }
        let moving = app.next_frame().is_some_and(|d| d < Duration::from_millis(10));
        if asked.is_none() && (redraw || moving) {
            ask_beat();
            asked = Some(now);
        }
    }
}

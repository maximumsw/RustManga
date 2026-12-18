//! Android front end: window, touches, the back button and the permission.

use crate::app::{Action, App, Key, Touch};
use crate::library::Root;
use crate::loader::{Loader, Places};
use crate::store::Store;
use crate::web::Internet;
use android_activity::input::{InputEvent, KeyAction, Keycode, MotionAction};
use android_activity::{AndroidApp, InputStatus, MainEvent, PollEvent, WindowManagerFlags};
use jni::objects::{JObject, JValue};
use jni::{JNIEnv, JavaVM};
use ndk::hardware_buffer_format::HardwareBufferFormat;
use std::path::PathBuf;
use std::time::Instant;

const PACKAGE: &str = "com.example.rustmanga";

/// Runs Java calls; a thrown exception is cleared and becomes `None`.
fn java<T>(app: &AndroidApp, f: impl FnOnce(&mut JNIEnv, &JObject) -> jni::errors::Result<T>) -> Option<T> {
    // SAFETY: both pointers come from the running activity, which outlives
    // this call, and the activity reference is only borrowed here.
    let vm = unsafe { JavaVM::from_raw(app.vm_as_ptr().cast()) }.ok()?;
    let activity = unsafe { JObject::from_raw(app.activity_as_ptr().cast()) };
    let mut env = vm.attach_current_thread_permanently().ok()?;
    let result = env.with_local_frame(16, |env| f(env, &activity));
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

/// Opens an address, or content, with whatever app handles it.
fn view(env: &mut JNIEnv, activity: &JObject, uri: &JObject, mime: Option<&str>) -> jni::errors::Result<()> {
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
    // FLAG_GRANT_READ_URI_PERMISSION | FLAG_ACTIVITY_NEW_TASK
    env.call_method(&intent, "addFlags", "(I)Landroid/content/Intent;", &[JValue::Int(0x1000_0001)])?;
    env.call_method(activity, "startActivity", "(Landroid/content/Intent;)V", &[JValue::Object(&intent)])?;
    Ok(())
}

fn open_page(app: &AndroidApp, url: &str) -> bool {
    java(app, |env, activity| {
        let url = env.new_string(url)?;
        let uri = env
            .call_static_method("android/net/Uri", "parse", "(Ljava/lang/String;)Landroid/net/Uri;", &[JValue::Object(&url)])?
            .l()?;
        view(env, activity, &uri, None)
    })
    .is_some()
}

/// Copies a downloaded package to Downloads, where the installer may read
/// it, and opens Android's dialog that installs it. Earlier copies go.
fn install(app: &AndroidApp, file: &std::path::Path) -> bool {
    let Ok(data) = std::fs::read(file) else { return false };
    java(app, |env, activity| {
        let resolver = env.call_method(activity, "getContentResolver", "()Landroid/content/ContentResolver;", &[])?.l()?;
        let downloads = env
            .get_static_field("android/provider/MediaStore$Downloads", "EXTERNAL_CONTENT_URI", "Landroid/net/Uri;")?
            .l()?;
        let old = env.new_string("_display_name LIKE 'RustManga-update%'")?;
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
        for (k, v) in [("_display_name", "RustManga-update.apk"), ("mime_type", APK)] {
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
        view(env, activity, &uri, Some(APK))
    })
    .is_some()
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
                _ => app.say("Nothing to paste"),
            },
            Action::Install(file) => {
                if !install(android, &file) {
                    app.say("Cannot open the installer");
                }
            }
            Action::Open(url) => {
                if !open_page(android, url) {
                    app.say("No browser found");
                }
            }
            // Android finds the library and the backups by itself; an
            // update installs as a new start.
            Action::ChooseFolder | Action::ChooseBackup | Action::Restart => {}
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

fn draw(android: &AndroidApp, app: &mut App) {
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
    let places = Places::new(private.as_deref(), Some(storage.join("RustManga")));
    let loader = Loader::new(places, Internet::new(), move || waker.wake());
    let mut app = App::new(Some(Root::Storage(storage)), store, loader, has_permission(&android));
    let clock = Instant::now();

    loop {
        let mut redraw = false;
        let mut quit = false;
        let mut resumed = false;
        let mut new_window = false;
        android.poll_events(app.next_frame(), |event| {
            if let PollEvent::Main(e) = event {
                match e {
                    MainEvent::Pause | MainEvent::Stop => app.save(),
                    MainEvent::InitWindow { .. } => {
                        new_window = true;
                        redraw = true;
                    }
                    MainEvent::WindowResized { .. }
                    | MainEvent::RedrawNeeded { .. }
                    | MainEvent::ContentRectChanged { .. }
                    | MainEvent::ConfigChanged { .. } => redraw = true,
                    MainEvent::Resume { .. } | MainEvent::GainedFocus => resumed = true,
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
        if resumed {
            redraw = true;
            if !app.permitted() {
                // The user may be coming back from the settings page.
                app.set_permitted(has_permission(&android));
            }
        }

        let now = clock.elapsed().as_secs_f64();
        redraw |= app.next_frame().is_some();
        app.tick(now);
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
        perform(&android, &mut app);
        if close {
            app.save();
            let _ = java(&android, |env, activity| env.call_method(activity, "finish", "()V", &[]).map(|_| ()));
        }
        if redraw {
            draw(&android, &mut app);
        }
    }
}

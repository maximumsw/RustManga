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

fn perform(android: &AndroidApp, app: &mut App) {
    for action in std::mem::take(&mut app.actions) {
        match action {
            Action::AskPermission => {
                // Some devices lack the per-app page; the list always exists.
                let _ = open_settings(android, "android.settings.MANAGE_APP_ALL_FILES_ACCESS_PERMISSION", true)
                    || open_settings(android, "android.settings.MANAGE_ALL_FILES_ACCESS_PERMISSION", false);
            }
            // Android finds the library and the backups by itself.
            Action::ChooseFolder | Action::ChooseBackup => {}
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
        android.poll_events(app.next_frame(), |event| {
            if let PollEvent::Main(e) = event {
                match e {
                    MainEvent::Pause | MainEvent::Stop => app.save(),
                    MainEvent::InitWindow { .. }
                    | MainEvent::WindowResized { .. }
                    | MainEvent::RedrawNeeded { .. }
                    | MainEvent::ContentRectChanged { .. }
                    | MainEvent::ConfigChanged { .. } => redraw = true,
                    MainEvent::Resume { .. } | MainEvent::GainedFocus => resumed = true,
                    MainEvent::Destroy => quit = true,
                    _ => {}
                }
            }
        });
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

//! The system's keyboard on Android.
//!
//! Keyboards there type into Java's text fields only. So the window has one
//! that is never seen: what is typed into it is read over and over while a
//! field of the app is in use, and what the app changes is written into it.

use crate::app::{App, Field, Key};
use crate::ui::java_with;
use android_activity::AndroidApp;
use jni::objects::{GlobalRef, JObject, JValue};
use jni::{JNIEnv, JavaVM};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// How often the text is read.
pub const PAUSE: Duration = Duration::from_millis(40);
/// The app's own keyboard comes up if the system's has not by then.
const PATIENCE: f64 = 1.5;

#[derive(Default)]
struct Shared {
    view: Option<GlobalRef>,
    busy: bool,
    heard: Option<Heard>,
}

struct Heard {
    turn: u32,
    text: String,
    visible: bool,
    height: i32,
}

#[derive(Default)]
struct Task {
    turn: u32,
    /// The field changes, and with it what the keyboard offers.
    open: Option<Field>,
    write: Option<String>,
    show: bool,
    hide: bool,
}

pub struct Ime {
    vm: Arc<JavaVM>,
    activity: GlobalRef,
    shared: Arc<Mutex<Shared>>,
    open: Option<Field>,
    /// The text that both sides know of.
    known: String,
    /// Grows with each text written, as answers from before it are too old.
    turn: u32,
    since: f64,
    asked: f64,
    shown: bool,
    height: f32,
}

impl Ime {
    pub fn new(android: &AndroidApp) -> Option<Ime> {
        // SAFETY: the pointer comes from the running activity.
        let vm = Arc::new(unsafe { JavaVM::from_raw(android.vm_as_ptr().cast()) }.ok()?);
        // SAFETY: as above; the reference is only borrowed to make another.
        let activity = unsafe { JObject::from_raw(android.activity_as_ptr().cast()) };
        let activity = java_with(&vm, |env| env.new_global_ref(&activity))?;
        let shared = Arc::default();
        Some(Ime { vm, activity, shared, open: None, known: String::new(), turn: 0, since: 0.0, asked: 0.0, shown: false, height: 0.0 })
    }

    pub fn open(&self) -> bool {
        self.open.is_some()
    }

    /// How much of the window the keyboard covers.
    pub fn height(&self) -> f32 {
        self.height
    }

    /// Brings the app and the hidden field in line; says if the app changed.
    pub fn step(&mut self, android: &AndroidApp, app: &mut App, now: f64) -> bool {
        let Some((field, text)) = app.field_text() else {
            let was = self.open.take().is_some();
            if was {
                self.height = 0.0;
                self.send(android, Task { hide: true, ..Task::default() });
            }
            return was;
        };
        if self.open != Some(field) {
            self.open = Some(field);
            (self.since, self.asked, self.shown) = (now, now, false);
            app.set_keys(Some(self.height));
            self.write(android, text, Some(field));
            return true;
        }
        let (busy, heard) = {
            let mut shared = self.shared.lock().unwrap_or_else(|e| e.into_inner());
            (shared.busy, shared.heard.take())
        };
        let mut changed = false;
        if let Some(h) = heard.filter(|h| h.turn == self.turn) {
            if h.text != self.known && text == self.known {
                app.set_field(&h.text);
                if h.text.contains('\n') {
                    app.key(Key::Enter);
                }
                self.known = h.text;
                changed = true;
            }
            let height = if h.visible { h.height as f32 } else { 0.0 };
            changed |= height != self.height || h.visible != self.shown;
            self.height = height;
            if h.visible {
                self.shown = true;
                app.set_keys(Some(height));
            } else if self.shown {
                self.shown = false;
                app.keyboard_gone();
                return true;
            }
        }
        if !self.shown && now - self.since > PATIENCE {
            changed |= app.set_keys(None);
        }
        // Also when Enter, a paste or the app's own keys changed the field.
        match app.field_text() {
            Some((field, text)) if Some(field) == self.open && text != self.known => self.write(android, text, None),
            Some(_) if !busy => {
                let show = !self.shown && now - self.asked > 0.4;
                if show {
                    self.asked = now;
                }
                self.send(android, Task { turn: self.turn, show, ..Task::default() });
            }
            _ => {}
        }
        changed
    }

    fn write(&mut self, android: &AndroidApp, text: String, open: Option<Field>) {
        self.turn += 1;
        self.known = text.clone();
        self.send(android, Task { turn: self.turn, write: Some(text), open, show: open.is_some(), hide: false });
    }

    /// Views may be used on Java's main thread only.
    fn send(&self, android: &AndroidApp, task: Task) {
        let (vm, activity, shared) = (self.vm.clone(), self.activity.clone(), self.shared.clone());
        shared.lock().unwrap_or_else(|e| e.into_inner()).busy = true;
        android.run_on_java_main_thread(Box::new(move || {
            let view = shared.lock().unwrap_or_else(|e| e.into_inner()).view.clone();
            let view = view.or_else(|| java_with(&vm, |env| make(env, activity.as_obj())));
            let heard = view.as_ref().and_then(|v| java_with(&vm, |env| work(env, activity.as_obj(), v.as_obj(), &task)));
            let mut shared = shared.lock().unwrap_or_else(|e| e.into_inner());
            (shared.view, shared.heard, shared.busy) = (view, heard, false);
        }));
    }
}

/// The hidden field, a single pixel in size.
fn make(env: &mut JNIEnv, activity: &JObject) -> jni::errors::Result<GlobalRef> {
    let view = env.new_object("android/widget/EditText", "(Landroid/content/Context;)V", &[JValue::Object(activity)])?;
    // 8: neither this field nor any in it is for password managers.
    env.call_method(&view, "setImportantForAutofill", "(I)V", &[JValue::Int(8)])?;
    let size = env.new_object("android/view/ViewGroup$LayoutParams", "(II)V", &[JValue::Int(1), JValue::Int(1)])?;
    let place = "(Landroid/view/View;Landroid/view/ViewGroup$LayoutParams;)V";
    env.call_method(activity, "addContentView", place, &[JValue::Object(&view), JValue::Object(&size)])?;
    env.new_global_ref(&view)
}

fn work(env: &mut JNIEnv, activity: &JObject, view: &JObject, task: &Task) -> jni::errors::Result<Heard> {
    if let Some(field) = task.open {
        // Of `InputType`: text; with capitals at the start; or an address,
        // without suggestions.
        let kind = match field {
            Field::Search => 0x1,
            Field::Name => 0x1 | 0x4000,
            Field::Address => 0x1 | 0x10 | 0x80000,
        };
        // Of `EditorInfo`: the Enter key searches or goes on, and the
        // keyboard never takes the whole screen.
        let enter = if field == Field::Search { 3 } else { 2 };
        env.call_method(view, "setInputType", "(I)V", &[JValue::Int(kind)])?;
        env.call_method(view, "setImeOptions", "(I)V", &[JValue::Int(enter | 0x0200_0000 | 0x1000_0000)])?;
    }
    if let Some(text) = &task.write {
        let text = env.new_string(text)?;
        env.call_method(view, "setText", "(Ljava/lang/CharSequence;)V", &[JValue::Object(&text)])?;
    }
    // The app shows the cursor at the end, so that is where it has to be.
    let length = env.call_method(view, "length", "()I", &[])?.i()?;
    if env.call_method(view, "getSelectionEnd", "()I", &[])?.i()? != length {
        env.call_method(view, "setSelection", "(I)V", &[JValue::Int(length)])?;
    }
    if task.show || task.hide {
        let name = env.new_string("input_method")?;
        let service = "(Ljava/lang/String;)Ljava/lang/Object;";
        let manager = env.call_method(activity, "getSystemService", service, &[JValue::Object(&name)])?.l()?;
        if task.show {
            env.call_method(view, "setVisibility", "(I)V", &[JValue::Int(0)])?;
            env.call_method(view, "requestFocus", "()Z", &[])?;
            env.call_method(&manager, "showSoftInput", "(Landroid/view/View;I)Z", &[JValue::Object(view), JValue::Int(0)])?;
        } else {
            let window = env.call_method(view, "getWindowToken", "()Landroid/os/IBinder;", &[])?.l()?;
            let hide = "(Landroid/os/IBinder;I)Z";
            env.call_method(&manager, "hideSoftInputFromWindow", hide, &[JValue::Object(&window), JValue::Int(0)])?;
            // Invisible, it no longer has the focus.
            env.call_method(view, "setVisibility", "(I)V", &[JValue::Int(4)])?;
        }
    }
    let text = env.call_method(view, "getText", "()Landroid/text/Editable;", &[])?.l()?;
    let text = env.call_method(&text, "toString", "()Ljava/lang/String;", &[])?.l()?;
    let text: String = env.get_string(&text.into())?.into();
    let (mut visible, mut height) = (false, 0);
    let insets = env.call_method(view, "getRootWindowInsets", "()Landroid/view/WindowInsets;", &[])?.l()?;
    if !insets.is_null() {
        let kind = env.call_static_method("android/view/WindowInsets$Type", "ime", "()I", &[])?.i()?;
        visible = env.call_method(&insets, "isVisible", "(I)Z", &[JValue::Int(kind)])?.z()?;
        let covered = env.call_method(&insets, "getInsets", "(I)Landroid/graphics/Insets;", &[JValue::Int(kind)])?.l()?;
        height = env.get_field(&covered, "bottom", "I")?.i()?;
    }
    Ok(Heard { turn: task.turn, text, visible, height })
}

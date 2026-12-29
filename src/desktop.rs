//! Linux, Windows and macOS front end: a native window, mouse and keyboard.

use crate::app::{Action, App, Key, Phase, Touch};
use crate::lang::tr;
use crate::backup::{self, Kind};
use crate::library::Root;
use crate::loader::{Loader, Places};
use crate::store::Store;
use crate::web::Internet;
use std::num::NonZeroU32;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant, SystemTime};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, MouseButton, MouseScrollDelta, StartCause, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::keyboard::{Key as WinitKey, KeyCode, ModifiersState, NamedKey, PhysicalKey};
use winit::window::{Fullscreen, Icon, Theme, Window, WindowId};

/// Sent to the window's thread from background threads.
enum Wake {
    Loaded,
    /// A step of a pinch on a touchpad, times larger.
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    Pinch(f32),
    Cancelled,
    Folder(PathBuf),
    Backup(PathBuf),
    Save(Kind, PathBuf),
}

struct Screen {
    window: Rc<Window>,
    surface: softbuffer::Surface<Rc<Window>, Rc<Window>>,
}

#[cfg(all(unix, not(target_os = "macos")))]
type WaylandClipboard = smithay_clipboard::Clipboard;
#[cfg(not(all(unix, not(target_os = "macos"))))]
type WaylandClipboard = std::convert::Infallible;

/// The clipboard of Wayland, when the window is there.
#[cfg(all(unix, not(target_os = "macos")))]
fn wayland_clipboard(window: &Window) -> Option<WaylandClipboard> {
    use winit::raw_window_handle::{HasDisplayHandle, RawDisplayHandle};
    let RawDisplayHandle::Wayland(d) = window.display_handle().ok()?.as_raw() else { return None };
    // SAFETY: the display belongs to the event loop, which outlives this:
    // `exiting` drops the clipboard before the loop ends.
    Some(unsafe { smithay_clipboard::Clipboard::new(d.display.as_ptr()) })
}

#[cfg(not(all(unix, not(target_os = "macos"))))]
fn wayland_clipboard(_: &Window) -> Option<WaylandClipboard> {
    None
}

/// Pinches on a touchpad, when the window is on Wayland.
#[cfg(all(unix, not(target_os = "macos")))]
type Pinches = crate::pinch::wayland::Pinches;
#[cfg(not(all(unix, not(target_os = "macos"))))]
type Pinches = std::convert::Infallible;

#[cfg(all(unix, not(target_os = "macos")))]
fn pinches(window: &Window, proxy: EventLoopProxy<Wake>) -> Option<Pinches> {
    use winit::raw_window_handle::{HasDisplayHandle, RawDisplayHandle};
    let RawDisplayHandle::Wayland(d) = window.display_handle().ok()?.as_raw() else { return None };
    let found = move |scale| drop(proxy.send_event(Wake::Pinch(scale)));
    // SAFETY: as for the clipboard.
    unsafe { Pinches::listen(d.display.as_ptr(), found) }
}

#[cfg(not(all(unix, not(target_os = "macos"))))]
fn pinches(_: &Window, _: EventLoopProxy<Wake>) -> Option<Pinches> {
    None
}

/// The window's events, with what winit misses on Windows.
fn event_loop() -> Result<EventLoop<Wake>, winit::error::EventLoopError> {
    let mut builder = EventLoop::with_user_event();
    #[cfg(windows)]
    {
        use winit::platform::windows::EventLoopBuilderExtWindows;
        let waker = std::rc::Rc::new(std::cell::OnceCell::<EventLoopProxy<Wake>>::new());
        let hook = waker.clone();
        builder.with_msg_hook(move |message| {
            // SAFETY: winit passes the message it is about to hand on.
            let scale = unsafe { crate::pinch::windows::read(message) };
            let (Some(scale), Some(waker)) = (scale, hook.get()) else { return false };
            let _ = waker.send_event(Wake::Pinch(scale));
            true
        });
        let events = builder.build()?;
        let _ = waker.set(events.create_proxy());
        return Ok(events);
    }
    #[cfg(not(windows))]
    builder.build()
}

struct Desktop {
    /// Before the window, so that it goes first.
    wayland: Option<WaylandClipboard>,
    pinches: Option<Pinches>,
    app: App,
    proxy: EventLoopProxy<Wake>,
    screen: Option<Screen>,
    cursor: (f32, f32),
    modifiers: ModifiersState,
    clock: Instant,
    choosing: bool,
    /// Whether input methods (for Japanese, accents and so on) are on.
    composing: bool,
}

pub fn run() {
    // Before an update can move it.
    let _ = crate::update::program();
    let events = match event_loop() {
        Ok(events) => events,
        Err(e) => {
            eprintln!("RustManga cannot open a window: {e}");
            if cfg!(target_os = "linux") {
                eprintln!("It needs the libraries libwayland-client and libxkbcommon, or libX11, of the system.");
                eprintln!("On NixOS, add them to programs.nix-ld.libraries.");
            }
            std::process::exit(1);
        }
    };
    let data = dirs::data_local_dir().map(|d| d.join("rustmanga"));
    if let Some(d) = &data {
        let _ = std::fs::create_dir_all(d);
    }
    let store = Store::load(data.as_ref().map(|d| d.join("state.tsv")));
    // A folder given on the command line is used once, without saving it.
    let folder = std::env::args_os().nth(1).map(PathBuf::from).or_else(|| store.folder.clone());
    // What an update replaced; Windows lets it go once it has stopped.
    if let Ok(exe) = crate::update::program() {
        let setup = data.as_ref().map(|d| d.join("update/setup.exe"));
        let tidy = move || {
            crate::update::tidy(&exe);
            setup.iter().for_each(|f| drop(std::fs::remove_file(f)));
        };
        std::thread::spawn(move || {
            tidy();
            std::thread::sleep(Duration::from_secs(10));
            tidy();
        });
    }
    let pictures = dirs::picture_dir().or_else(dirs::home_dir).map(|d| d.join("RustManga"));
    let places = Places { pictures, ..Places::new(data.as_deref(), data.clone()) };
    let waker = events.create_proxy();
    let wake = move || drop(waker.send_event(Wake::Loaded));
    let loader = Loader::new(places, Internet::new(), wake);
    let mut desktop = Desktop {
        wayland: None,
        pinches: None,
        app: App::new(folder.map(Root::Folder), store, loader, true),
        proxy: events.create_proxy(),
        screen: None,
        cursor: (0.0, 0.0),
        modifiers: ModifiersState::empty(),
        clock: Instant::now(),
        choosing: false,
        composing: false,
    };
    if let Err(e) = events.run_app(&mut desktop) {
        eprintln!("{e}");
    }
    desktop.app.save();
}

/// Starts the program anew, as an update replaced it, and ends this one.
fn restart() {
    let Ok(exe) = crate::update::program() else { return };
    if std::process::Command::new(exe).args(std::env::args_os().skip(1)).spawn().is_ok() {
        std::process::exit(0);
    }
}

/// Runs the installer of a new version, which starts that one, and ends this one.
fn install(setup: &std::path::Path) -> std::io::Result<()> {
    std::process::Command::new(setup).args(["/SILENT", "/SUPPRESSMSGBOXES", "/NORESTART", "/relaunch=1"]).spawn()?;
    std::process::exit(0);
}

/// Opens a web page in the usual browser.
fn open(url: &str) {
    let mut command = if cfg!(windows) {
        let mut c = std::process::Command::new("rundll32");
        c.arg("url.dll,FileProtocolHandler");
        c
    } else if cfg!(target_os = "macos") {
        std::process::Command::new("open")
    } else {
        std::process::Command::new("xdg-open")
    };
    let _ = command.arg(url).spawn();
}

fn icon() -> Option<Icon> {
    let png = include_bytes!("../android/res/mipmap-xxxhdpi/ic_launcher.png");
    let img = image::load_from_memory(png).ok()?.to_rgba8();
    let (w, h) = img.dimensions();
    Icon::from_rgba(img.into_raw(), w, h).ok()
}

/// The letter a shortcut goes by. On layouts such as Ukrainian, which have no
/// Latin letters, that is the one at the same place on a US keyboard.
fn shortcut(typed: &str, physical: PhysicalKey) -> String {
    let latin = match physical {
        _ if typed.is_ascii() => typed,
        PhysicalKey::Code(KeyCode::KeyF) => "f",
        PhysicalKey::Code(KeyCode::KeyM) => "m",
        PhysicalKey::Code(KeyCode::KeyV) => "v",
        PhysicalKey::Code(KeyCode::KeyD) => "d",
        _ => typed,
    };
    latin.to_lowercase()
}

impl Desktop {
    /// Passes on the system's theme and language.
    fn dress(&mut self, theme: Option<Theme>) {
        let language = sys_locale::get_locale().unwrap_or_default();
        self.app.set_system(theme == Some(Theme::Light), &language);
    }

    fn now(&self) -> f64 {
        self.clock.elapsed().as_secs_f64()
    }

    fn redraw(&self) {
        if let Some(s) = &self.screen {
            s.window.request_redraw();
        }
    }

    fn toggle_fullscreen(&self) {
        if let Some(s) = &self.screen {
            let on = s.window.fullscreen().is_some();
            s.window.set_fullscreen((!on).then_some(Fullscreen::Borderless(None)));
        }
    }

    fn choose(&mut self, backup: bool) {
        let proxy = self.proxy.clone();
        let (title, kinds) = if backup { (tr("Choose a backup"), tr("Backups")) } else { (tr("Choose your manga folder"), "") };
        let pick = move || {
            let dialog = rfd::FileDialog::new();
            let choice = if backup {
                let dialog = dialog.set_title(title).add_filter(kinds, &["rsmanga", "tachibk", "gz"]);
                dialog.pick_file().map(Wake::Backup)
            } else {
                dialog.set_title(title).pick_folder().map(Wake::Folder)
            };
            let _ = proxy.send_event(choice.unwrap_or(Wake::Cancelled));
        };
        self.ask(pick);
    }

    /// Asks where to save a backup.
    fn save(&mut self, kind: Kind) {
        let proxy = self.proxy.clone();
        let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let name = backup::file_name(kind, now);
        let (title, kinds) = (tr("Save the backup"), tr("Backups"));
        self.ask(move || {
            let dialog = rfd::FileDialog::new().set_title(title).set_file_name(name);
            let choice = dialog.add_filter(kinds, &[kind.extension()]).save_file().map(|f| {
                if f.extension().is_some_and(|e| e.eq_ignore_ascii_case(kind.extension())) {
                    return Wake::Save(kind, f);
                }
                // The dialog has not asked about a file with this name.
                let name = format!("{}.{}", f.file_name().unwrap_or_default().to_string_lossy(), kind.extension());
                Wake::Save(kind, backup::free_path(f.parent().unwrap_or(&f), &name))
            });
            let _ = proxy.send_event(choice.unwrap_or(Wake::Cancelled));
        });
    }

    /// Shows a dialog, one at a time.
    fn ask(&mut self, pick: impl FnOnce() + Send + 'static) {
        if std::mem::replace(&mut self.choosing, true) {
            return;
        }
        // macOS only allows dialogs on the main thread; elsewhere a thread
        // keeps the window responsive.
        if cfg!(target_os = "macos") {
            pick();
        } else {
            std::thread::spawn(pick);
        }
    }

    fn draw(&mut self) {
        let now = self.now();
        self.app.tick(now);
        self.app.receive();
        for action in std::mem::take(&mut self.app.actions) {
            match action {
                Action::ChooseFolder => self.choose(false),
                Action::ChooseBackup => self.choose(true),
                Action::SaveBackup(kind) => self.save(kind),
                Action::Restart => restart(),
                Action::Install(setup) => {
                    self.app.save();
                    if install(&setup).is_err() {
                        self.app.say(tr("Cannot open the installer"));
                    }
                }
                Action::Open(url) => open(&url),
                Action::Paste => self.paste(),
                Action::Share(_)
                | Action::AskPermission
                | Action::KeepScreenOn(_)
                | Action::Downloaded(..)
                | Action::Downloading(_)
                | Action::UpdateFailed(_)
                | Action::AskNotifications => {}
            }
        }
        let typing = self.app.typing();
        let Some(s) = &mut self.screen else { return };
        if typing != self.composing {
            self.composing = typing;
            s.window.set_ime_allowed(typing);
        }
        let size = s.window.inner_size();
        let (Some(w), Some(h)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height)) else { return };
        let dp = s.window.scale_factor() as f32 * 1.1;
        self.app.set_view(size.width as f32, size.height as f32, dp, 4.0 * dp, 4.0 * dp);
        let frame = self.app.render();
        if s.surface.resize(w, h).is_err() {
            return;
        }
        let Ok(mut buffer) = s.surface.buffer_mut() else { return };
        // The window wants 0RGB, frames are XBGR.
        for (to, from) in buffer.iter_mut().zip(frame) {
            *to = from.swap_bytes() >> 8;
        }
        s.window.pre_present_notify();
        let _ = buffer.present();
    }

    /// Types the clipboard's text into the field, as one line: a field here
    /// holds a name or an address.
    fn paste(&mut self) {
        #[cfg(all(unix, not(target_os = "macos")))]
        let text = self.wayland.as_ref().and_then(|c| c.load().ok());
        #[cfg(not(all(unix, not(target_os = "macos"))))]
        let text: Option<String> = None;
        let text = text.filter(|t| !t.trim().is_empty());
        let text = text.or_else(|| arboard::Clipboard::new().and_then(|mut c| c.get_text()).ok()).unwrap_or_default();
        let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
        if line.is_empty() {
            self.app.say(tr("Nothing to paste"));
        } else {
            self.app.text(&line);
        }
    }

    fn key(&mut self, key: &WinitKey, physical: PhysicalKey) {
        let control = self.modifiers.control_key() || self.modifiers.super_key();
        if self.app.typing() {
            match key {
                WinitKey::Named(NamedKey::Space) => return self.app.text(" "),
                WinitKey::Named(NamedKey::Backspace) => return self.app.key(Key::Erase),
                // Right Alt types characters on many layouts; Windows reports
                // it together with Control.
                WinitKey::Character(c) if !control || self.modifiers.alt_key() => return self.app.text(c),
                _ => {}
            }
        }
        let command = match key {
            WinitKey::Named(n) => match n {
                NamedKey::ArrowLeft => Key::Left,
                NamedKey::ArrowRight => Key::Right,
                NamedKey::ArrowUp => Key::Up,
                NamedKey::ArrowDown => Key::Down,
                NamedKey::PageUp => Key::PageUp,
                NamedKey::Space if self.modifiers.shift_key() => Key::PageUp,
                NamedKey::PageDown | NamedKey::Space => Key::PageDown,
                NamedKey::Enter => Key::Enter,
                NamedKey::Home => Key::Home,
                NamedKey::End => Key::End,
                NamedKey::F11 => return self.toggle_fullscreen(),
                NamedKey::Escape | NamedKey::Backspace => {
                    // Never closes the window: that is what its button is for.
                    self.app.back();
                    return;
                }
                _ => return,
            },
            WinitKey::Character(c) => match shortcut(c, physical).as_str() {
                "f" if control => Key::Search,
                "/" => Key::Search,
                "v" if control && self.app.typing() => return self.paste(),
                _ if control => return,
                "m" => Key::Menu,
                "v" => Key::Mode,
                "d" => Key::Spread,
                "f" => return self.toggle_fullscreen(),
                _ => return,
            },
            _ => return,
        };
        self.app.key(command);
    }
}

impl ApplicationHandler<Wake> for Desktop {
    fn resumed(&mut self, events: &ActiveEventLoop) {
        if self.screen.is_some() {
            return;
        }
        let attributes = Window::default_attributes()
            .with_title("Rust Manga")
            .with_window_icon(icon())
            .with_inner_size(LogicalSize::new(1000.0, 760.0))
            .with_min_inner_size(LogicalSize::new(360.0, 420.0));
        // The name that ties the window to the program's entry and icon in the
        // system's menu; it is the same setting for X11.
        #[cfg(all(unix, not(target_os = "macos")))]
        let attributes = winit::platform::wayland::WindowAttributesExtWayland::with_name(attributes, "rustmanga", "rustmanga");
        let window = Rc::new(events.create_window(attributes).expect("cannot open a window"));
        let context = softbuffer::Context::new(window.clone()).expect("cannot draw to the window");
        let surface = softbuffer::Surface::new(&context, window.clone()).expect("cannot draw to the window");
        self.dress(window.theme());
        // Made at once, as it must see the keyboard come to the window.
        self.wayland = wayland_clipboard(&window);
        self.pinches = pinches(&window, self.proxy.clone());
        self.screen = Some(Screen { window, surface });
        self.redraw();
    }

    fn exiting(&mut self, _: &ActiveEventLoop) {
        self.wayland = None;
        self.pinches = None;
    }

    fn new_events(&mut self, _: &ActiveEventLoop, cause: StartCause) {
        if matches!(cause, StartCause::ResumeTimeReached { .. }) {
            self.redraw();
        }
    }

    fn user_event(&mut self, _: &ActiveEventLoop, wake: Wake) {
        match wake {
            Wake::Loaded => {}
            Wake::Pinch(scale) => self.app.magnify(scale - 1.0, self.cursor.0, self.cursor.1),
            Wake::Cancelled => self.choosing = false,
            Wake::Folder(f) => {
                self.choosing = false;
                self.app.set_folder(f);
            }
            Wake::Save(kind, f) => {
                self.choosing = false;
                self.app.export_backup(&f, kind);
            }
            Wake::Backup(f) => {
                self.choosing = false;
                self.app.import_backup(&f);
            }
        }
        self.redraw();
    }

    fn window_event(&mut self, events: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        let now = self.now();
        let (x, y) = self.cursor;
        match event {
            WindowEvent::CloseRequested => {
                self.app.save();
                events.exit();
                return;
            }
            WindowEvent::RedrawRequested => return self.draw(),
            WindowEvent::ThemeChanged(theme) => self.dress(Some(theme)),
            WindowEvent::ModifiersChanged(m) => self.modifiers = m.state(),
            WindowEvent::CursorMoved { position, .. } => {
                self.cursor = (position.x as f32, position.y as f32);
                self.app.touch(Touch::Move, 0, self.cursor.0, self.cursor.1, now);
                if !self.app.touching() {
                    return;
                }
            }
            WindowEvent::MouseInput { state, button, .. } => match (button, state) {
                (MouseButton::Left, ElementState::Pressed) => self.app.touch(Touch::Down, 0, x, y, now),
                (MouseButton::Left, ElementState::Released) => self.app.touch(Touch::Up, 0, x, y, now),
                (MouseButton::Right, ElementState::Pressed) => self.app.secondary(x, y),
                (MouseButton::Back, ElementState::Pressed) => {
                    self.app.back();
                }
                _ => return,
            },
            WindowEvent::MouseWheel { delta, phase, .. } => {
                use winit::event::TouchPhase::*;
                let scale = self.screen.as_ref().map_or(1.0, |s| s.window.scale_factor() as f32);
                let zoom = self.modifiers.control_key() || self.modifiers.super_key();
                match delta {
                    MouseScrollDelta::LineDelta(_, dy) => self.app.wheel(dy * 100.0 * scale, x, y, zoom, now),
                    MouseScrollDelta::PixelDelta(p) if zoom => self.app.wheel(p.y as f32, x, y, true, now),
                    MouseScrollDelta::PixelDelta(p) => {
                        let phase = match phase {
                            Started => Phase::Start,
                            Moved => Phase::Move,
                            Ended | Cancelled => Phase::End,
                        };
                        self.app.swipe(p.x as f32, p.y as f32, phase, x, y, now);
                    }
                }
            }
            WindowEvent::PinchGesture { delta, .. } => self.app.magnify(delta as f32, x, y),
            WindowEvent::Touch(t) => {
                use winit::event::TouchPhase::*;
                let kind = match t.phase {
                    Started => Touch::Down,
                    Moved => Touch::Move,
                    Ended => Touch::Up,
                    Cancelled => Touch::Cancel,
                };
                self.app.touch(kind, t.id as i32 + 1, t.location.x as f32, t.location.y as f32, now);
            }
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => {
                self.key(&event.logical_key, event.physical_key);
            }
            WindowEvent::Ime(winit::event::Ime::Commit(text)) => self.app.text(&text),
            WindowEvent::DroppedFile(path) if crate::backup::is_backup(&path) => self.app.import_backup(&path),
            WindowEvent::DroppedFile(path) => {
                let folder = if path.is_dir() { Some(path) } else { path.parent().map(Into::into) };
                if let Some(f) = folder {
                    self.app.set_folder(f);
                }
            }
            WindowEvent::Focused(false) => self.app.touch(Touch::Cancel, 0, 0.0, 0.0, now),
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } | WindowEvent::Focused(_) => {}
            _ => return,
        }
        self.redraw();
    }

    fn about_to_wait(&mut self, events: &ActiveEventLoop) {
        if self.app.next_frame().is_none() {
            // Only writes when something changed.
            self.app.save();
        }
        events.set_control_flow(match self.app.next_frame() {
            Some(d) => ControlFlow::WaitUntil(Instant::now() + d.max(Duration::from_millis(6))),
            None => ControlFlow::Wait,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcuts_work_on_any_layout() {
        let key = PhysicalKey::Code;
        assert_eq!(shortcut("а", key(KeyCode::KeyF)), "f");
        assert_eq!(shortcut("Ь", key(KeyCode::KeyM)), "m");
        assert_eq!(shortcut("F", key(KeyCode::KeyU)), "f", "Latin layouts keep their own places");
        assert_eq!(shortcut("ф", key(KeyCode::KeyA)), "ф");
    }
}

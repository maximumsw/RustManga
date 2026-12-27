//! Two fingers on a touchpad moving apart or together, where winit does not
//! tell: it only does on macOS.

/// Pinches from the Wayland compositor, on a connection's own event queue.
#[cfg(all(unix, not(target_os = "macos")))]
pub mod wayland {
    use std::ffi::c_void;
    use std::os::fd::{AsRawFd, RawFd};
    use std::os::unix::net::UnixStream;
    use std::thread::JoinHandle;
    use wayland_client::backend::{Backend, WaylandError};
    use wayland_client::protocol::{wl_pointer, wl_registry, wl_seat};
    use wayland_client::{Connection, Dispatch, EventQueue, Proxy, QueueHandle, WEnum};
    use wayland_protocols::wp::pointer_gestures::zv1::client::{
        zwp_pointer_gesture_pinch_v1 as pinch, zwp_pointer_gestures_v1 as gestures,
    };

    /// Listens until dropped.
    pub struct Pinches {
        stop: UnixStream,
        thread: Option<JoinHandle<()>>,
    }

    impl Drop for Pinches {
        fn drop(&mut self) {
            let _ = self.stop.shutdown(std::net::Shutdown::Both);
            if let Some(t) = self.thread.take() {
                let _ = t.join();
            }
        }
    }

    impl Pinches {
        /// Tells `found` how many times larger each step of a pinch is.
        ///
        /// # Safety
        /// `display` is a `wl_display` that outlives the returned value.
        pub unsafe fn listen(display: *mut c_void, found: impl Fn(f32) + Send + 'static) -> Option<Pinches> {
            let connection = Connection::from_backend(Backend::from_foreign_display(display.cast()));
            let queue = connection.new_event_queue();
            connection.display().get_registry(&queue.handle(), ());
            let (stop, stopped) = UnixStream::pair().ok()?;
            let watch = Watch { found: Box::new(found), gestures: None, seats: Vec::new() };
            let run = move || {
                // Without a compositor there is nothing left to tell.
                let _ = run(&connection, queue, watch, stopped.as_raw_fd());
                drop(stopped);
            };
            let thread = std::thread::Builder::new().name("pinches".into()).spawn(run).ok()?;
            Some(Pinches { stop, thread: Some(thread) })
        }
    }

    struct Watch {
        found: Box<dyn Fn(f32) + Send>,
        gestures: Option<gestures::ZwpPointerGesturesV1>,
        seats: Vec<Seat>,
    }

    struct Seat {
        /// Its number in the registry.
        name: u32,
        seat: wl_seat::WlSeat,
        pointer: Option<wl_pointer::WlPointer>,
        pinch: Option<pinch::ZwpPointerGesturePinchV1>,
        /// The scale last told, which counts from the start of the pinch.
        scale: f64,
    }

    impl Seat {
        fn listen(&mut self, gestures: Option<&gestures::ZwpPointerGesturesV1>, q: &QueueHandle<Watch>) {
            if let (Some(g), Some(p), None) = (gestures, &self.pointer, &self.pinch) {
                self.pinch = Some(g.get_pinch_gesture(p, q, ()));
            }
        }

        fn let_go(&mut self) {
            if let Some(p) = self.pinch.take() {
                p.destroy();
            }
            if let Some(p) = self.pointer.take().filter(|p| p.version() >= 3) {
                p.release();
            }
        }
    }

    fn run(connection: &Connection, mut queue: EventQueue<Watch>, mut watch: Watch, stop: RawFd) -> Result<(), WaylandError> {
        let broken = |_| WaylandError::Io(std::io::ErrorKind::InvalidData.into());
        loop {
            queue.dispatch_pending(&mut watch).map_err(broken)?;
            connection.flush()?;
            let Some(guard) = queue.prepare_read() else { continue };
            let wait = |fd| libc::pollfd { fd, events: libc::POLLIN, revents: 0 };
            let mut fds = [wait(guard.connection_fd().as_raw_fd()), wait(stop)];
            // SAFETY: both descriptors stay open for the length of the call.
            let n = unsafe { libc::poll(fds.as_mut_ptr(), 2, -1) };
            if fds[1].revents != 0 {
                break;
            }
            if n > 0 && fds[0].revents != 0 {
                match guard.read() {
                    // The window's own thread was faster.
                    Err(WaylandError::Io(e)) if e.kind() == std::io::ErrorKind::WouldBlock => {}
                    other => drop(other?),
                }
            }
        }
        watch.seats.iter_mut().for_each(Seat::let_go);
        connection.flush()
    }

    impl Dispatch<wl_registry::WlRegistry, ()> for Watch {
        fn event(w: &mut Watch, registry: &wl_registry::WlRegistry, event: wl_registry::Event, _: &(), _: &Connection, q: &QueueHandle<Watch>) {
            match event {
                wl_registry::Event::Global { name, interface, version } => {
                    if interface == wl_seat::WlSeat::interface().name {
                        let seat = registry.bind(name, version.min(5), q, ());
                        w.seats.push(Seat { name, seat, pointer: None, pinch: None, scale: 1.0 });
                    } else if interface == gestures::ZwpPointerGesturesV1::interface().name {
                        w.gestures = Some(registry.bind(name, 1, q, ()));
                        for s in &mut w.seats {
                            s.listen(w.gestures.as_ref(), q);
                        }
                    }
                }
                wl_registry::Event::GlobalRemove { name } => w.seats.retain_mut(|s| {
                    if s.name == name {
                        s.let_go();
                    }
                    s.name != name
                }),
                _ => {}
            }
        }
    }

    impl Dispatch<wl_seat::WlSeat, ()> for Watch {
        fn event(w: &mut Watch, seat: &wl_seat::WlSeat, event: wl_seat::Event, _: &(), _: &Connection, q: &QueueHandle<Watch>) {
            let wl_seat::Event::Capabilities { capabilities: WEnum::Value(has) } = event else { return };
            let Some(s) = w.seats.iter_mut().find(|s| s.seat == *seat) else { return };
            if !has.contains(wl_seat::Capability::Pointer) {
                s.let_go();
            } else if s.pointer.is_none() {
                s.pointer = Some(seat.get_pointer(q, ()));
                s.listen(w.gestures.as_ref(), q);
            }
        }
    }

    impl Dispatch<pinch::ZwpPointerGesturePinchV1, ()> for Watch {
        fn event(w: &mut Watch, from: &pinch::ZwpPointerGesturePinchV1, event: pinch::Event, _: &(), _: &Connection, _: &QueueHandle<Watch>) {
            let Some(s) = w.seats.iter_mut().find(|s| s.pinch.as_ref() == Some(from)) else { return };
            match event {
                pinch::Event::Begin { .. } => s.scale = 1.0,
                pinch::Event::Update { scale, .. } if scale > 0.0 => {
                    (w.found)((scale / s.scale) as f32);
                    s.scale = scale;
                }
                _ => {}
            }
        }
    }

    impl Dispatch<wl_pointer::WlPointer, ()> for Watch {
        fn event(_: &mut Watch, _: &wl_pointer::WlPointer, _: wl_pointer::Event, _: &(), _: &Connection, _: &QueueHandle<Watch>) {}
    }

    impl Dispatch<gestures::ZwpPointerGesturesV1, ()> for Watch {
        fn event(_: &mut Watch, _: &gestures::ZwpPointerGesturesV1, _: gestures::Event, _: &(), _: &Connection, _: &QueueHandle<Watch>) {}
    }
}

/// Windows sends pinches as a wheel turned with Control, without the key being
/// down. winit asks for the key, and so takes them for scrolling.
#[cfg(any(windows, test))]
pub mod windows {
    use std::ffi::c_void;

    /// The start of a `MSG`.
    #[repr(C)]
    struct Message {
        window: *mut c_void,
        message: u32,
        wparam: usize,
        lparam: isize,
    }

    const WM_MOUSEWHEEL: u32 = 0x020A;
    const MK_CONTROL: usize = 0x0008;

    /// How many times larger a message makes the page, if it is a pinch.
    pub fn scale(message: u32, wparam: usize, control: impl Fn() -> bool) -> Option<f32> {
        if message != WM_MOUSEWHEEL || wparam & MK_CONTROL == 0 || control() {
            return None;
        }
        let delta = (wparam >> 16) as u16 as i16;
        Some((delta as f32 / 120.0).clamp(-1.0, 1.0).exp())
    }

    #[cfg(windows)]
    pub unsafe fn read(message: *const c_void) -> Option<f32> {
        #[link(name = "user32")]
        extern "system" {
            fn GetKeyState(key: i32) -> i16;
        }
        const VK_CONTROL: i32 = 0x11;
        let m = &*message.cast::<Message>();
        scale(m.message, m.wparam, || GetKeyState(VK_CONTROL) < 0)
    }

    #[test]
    fn pinches_are_told_from_scrolling() {
        let wheel = |delta: i16, keys: usize| ((delta as u16 as usize) << 16) | keys;
        assert_eq!(scale(WM_MOUSEWHEEL, wheel(30, 0), || false), None, "scrolling");
        assert_eq!(scale(WM_MOUSEWHEEL, wheel(120, MK_CONTROL), || true), None, "a wheel with the key");
        assert_eq!(scale(0x0200, wheel(30, MK_CONTROL), || false), None, "not a wheel");
        assert!(scale(WM_MOUSEWHEEL, wheel(30, MK_CONTROL), || false).unwrap() > 1.2);
        assert!(scale(WM_MOUSEWHEEL, wheel(-30, MK_CONTROL), || false).unwrap() < 0.8);
        let _ = std::mem::size_of::<Message>();
    }
}

//! Pinches as a Wayland compositor sends them, from one made for the test.
#![cfg(all(unix, not(target_os = "macos"), not(target_os = "android")))]

use rustmanga::pinch::wayland::Pinches;
use std::os::unix::net::UnixStream;
use std::sync::mpsc::channel;
use std::sync::Arc;
use std::time::{Duration, Instant};
use wayland_protocols::wp::pointer_gestures::zv1::server::{
    zwp_pointer_gesture_hold_v1 as hold, zwp_pointer_gesture_pinch_v1 as pinch, zwp_pointer_gesture_swipe_v1 as swipe,
    zwp_pointer_gestures_v1 as gestures,
};
use wayland_server::backend::ClientData;
use wayland_server::protocol::{wl_compositor, wl_keyboard, wl_pointer, wl_seat, wl_surface, wl_touch};
use wayland_server::{Client, DataInit, Dispatch, Display, DisplayHandle, GlobalDispatch, New, Resource};

#[derive(Default)]
struct Compositor {
    pinch: Option<pinch::ZwpPointerGesturePinchV1>,
    surface: Option<wl_surface::WlSurface>,
    gone: usize,
}

struct Nobody;
impl ClientData for Nobody {}

impl GlobalDispatch<wl_seat::WlSeat, ()> for Compositor {
    fn bind(_: &mut Self, _: &DisplayHandle, _: &Client, new: New<wl_seat::WlSeat>, _: &(), init: &mut DataInit<'_, Self>) {
        init.init(new, ()).capabilities(wl_seat::Capability::Pointer);
    }
}

impl GlobalDispatch<gestures::ZwpPointerGesturesV1, ()> for Compositor {
    fn bind(_: &mut Self, _: &DisplayHandle, _: &Client, new: New<gestures::ZwpPointerGesturesV1>, _: &(), init: &mut DataInit<'_, Self>) {
        init.init(new, ());
    }
}

impl GlobalDispatch<wl_compositor::WlCompositor, ()> for Compositor {
    fn bind(_: &mut Self, _: &DisplayHandle, _: &Client, new: New<wl_compositor::WlCompositor>, _: &(), init: &mut DataInit<'_, Self>) {
        init.init(new, ());
    }
}

impl Dispatch<wl_compositor::WlCompositor, ()> for Compositor {
    fn request(c: &mut Self, _: &Client, _: &wl_compositor::WlCompositor, r: wl_compositor::Request, _: &(), _: &DisplayHandle, init: &mut DataInit<'_, Self>) {
        if let wl_compositor::Request::CreateSurface { id } = r {
            c.surface = Some(init.init(id, ()));
        }
    }
}

impl Dispatch<wl_seat::WlSeat, ()> for Compositor {
    fn request(_: &mut Self, _: &Client, _: &wl_seat::WlSeat, r: wl_seat::Request, _: &(), _: &DisplayHandle, init: &mut DataInit<'_, Self>) {
        if let wl_seat::Request::GetPointer { id } = r {
            init.init(id, ());
        }
    }
}

impl Dispatch<gestures::ZwpPointerGesturesV1, ()> for Compositor {
    fn request(c: &mut Self, _: &Client, _: &gestures::ZwpPointerGesturesV1, r: gestures::Request, _: &(), _: &DisplayHandle, init: &mut DataInit<'_, Self>) {
        if let gestures::Request::GetPinchGesture { id, .. } = r {
            c.pinch = Some(init.init(id, ()));
        }
    }
}

impl Dispatch<pinch::ZwpPointerGesturePinchV1, ()> for Compositor {
    fn request(c: &mut Self, _: &Client, _: &pinch::ZwpPointerGesturePinchV1, _: pinch::Request, _: &(), _: &DisplayHandle, _: &mut DataInit<'_, Self>) {
        c.gone += 1;
    }
}

macro_rules! silent {
    ($($module:ident :: $name:ident),*) => {$(
        impl Dispatch<$module::$name, ()> for Compositor {
            fn request(_: &mut Self, _: &Client, _: &$module::$name, _: $module::Request, _: &(), _: &DisplayHandle, _: &mut DataInit<'_, Self>) {}
        }
    )*};
}
silent!(wl_pointer::WlPointer, wl_keyboard::WlKeyboard, wl_touch::WlTouch, wl_surface::WlSurface);
silent!(swipe::ZwpPointerGestureSwipeV1, hold::ZwpPointerGestureHoldV1);

/// The app's window, made on a queue of its own, as winit does.
struct Window;

mod window {
    use super::Window;
    use wayland_client::protocol::{wl_compositor, wl_registry, wl_surface};
    use wayland_client::{Connection, Dispatch, QueueHandle};

    impl Dispatch<wl_registry::WlRegistry, ()> for Window {
        fn event(_: &mut Self, registry: &wl_registry::WlRegistry, event: wl_registry::Event, _: &(), _: &Connection, q: &QueueHandle<Self>) {
            if let wl_registry::Event::Global { name, interface, .. } = event {
                if interface == "wl_compositor" {
                    registry.bind::<wl_compositor::WlCompositor, _, _>(name, 1, q, ()).create_surface(q, ());
                }
            }
        }
    }
    impl Dispatch<wl_compositor::WlCompositor, ()> for Window {
        fn event(_: &mut Self, _: &wl_compositor::WlCompositor, _: wl_compositor::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
    }
    impl Dispatch<wl_surface::WlSurface, ()> for Window {
        fn event(_: &mut Self, _: &wl_surface::WlSurface, _: wl_surface::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
    }
}

#[test]
fn wayland_tells_of_pinches() {
    let mut display: Display<Compositor> = Display::new().unwrap();
    let mut handle = display.handle();
    handle.create_global::<Compositor, wl_seat::WlSeat, ()>(5, ());
    handle.create_global::<Compositor, gestures::ZwpPointerGesturesV1, ()>(3, ());
    let (ours, theirs) = UnixStream::pair().unwrap();
    handle.create_global::<Compositor, wl_compositor::WlCompositor, ()>(1, ());
    handle.insert_client(ours, Arc::new(Nobody)).unwrap();
    let Ok(connection) = wayland_client::Connection::from_socket(theirs) else {
        // libwayland-client is loaded when run, and may be missing.
        return eprintln!("no libwayland-client here");
    };
    let mut window = connection.new_event_queue::<Window>();
    connection.display().get_registry(&window.handle(), ());
    connection.flush().unwrap();
    let (tell, told) = channel();
    // SAFETY: `connection` lives to the end of the test.
    let listener = unsafe { Pinches::listen(connection.backend().display_ptr().cast(), move |s| tell.send(s).unwrap()) };

    let mut c = Compositor::default();
    let mut until = |c: &mut Compositor, done: fn(&Compositor) -> bool| {
        let end = Instant::now() + Duration::from_secs(10);
        while !done(c) {
            assert!(Instant::now() < end, "the app did not ask");
            display.dispatch_clients(c).unwrap();
            display.flush_clients().unwrap();
            std::thread::sleep(Duration::from_millis(2));
        }
    };
    until(&mut c, |c| c.pinch.is_some());
    // The listener reads the socket, for the window's queue as well.
    let end = Instant::now() + Duration::from_secs(10);
    while window.dispatch_pending(&mut Window).unwrap() == 0 {
        assert!(Instant::now() < end, "the window was told nothing");
        std::thread::sleep(Duration::from_millis(2));
    }
    connection.flush().unwrap();
    until(&mut c, |c| c.surface.is_some());
    let p = c.pinch.clone().unwrap();
    let surface = c.surface.clone().unwrap();
    // The scale counts from the start of each pinch.
    for scales in [[1.5, 3.0], [0.5, 1.0]] {
        p.begin(1, 0, &surface, 2);
        for s in scales {
            p.update(0, 0.0, 0.0, s, 0.0);
        }
        p.end(2, 0, 0);
    }
    handle.flush_clients().unwrap();
    let steps: Vec<f32> = (0..4).map(|_| told.recv_timeout(Duration::from_secs(10)).unwrap()).collect();
    assert_eq!(steps, [1.5, 2.0, 0.5, 2.0]);

    // It ends at once when the window goes, and tidies up.
    drop(listener);
    until(&mut c, |c| c.gone == 1);
    assert!(p.version() == 1 && !p.is_alive());
}

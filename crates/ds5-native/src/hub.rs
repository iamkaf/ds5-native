//! Discovery, hotplug and reconnection.

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::controller::{Controller, Error, Options, probe_mac};
use crate::hid::{self, DeviceInfo};
use crate::protocol::MacAddress;
use crate::util::Notify;

/// Something that happened to a controller.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub enum HubEvent {
    /// A controller the hub had not seen before connected.
    Connected(Controller),
    /// A known controller connected again, over the same or another transport. Its handle is
    /// the one handed out before, with its output state and haptics carried over.
    Reconnected(Controller),
    /// A controller disconnected. The handle stays valid and will reconnect.
    Disconnected(Controller),
    /// A controller was found but could not be opened.
    OpenFailed {
        /// The device that failed.
        device: DeviceInfo,
        /// The process lacks permission to open it (on Linux, the udev rule is missing).
        permission_denied: bool,
        /// Why, as text.
        error: String,
    },
}

struct Entry {
    controller: Controller,
    mac: Option<MacAddress>,
    path: Option<String>,
}

struct Inner {
    options: Options,
    entries: Mutex<Vec<Entry>>,
    events: Mutex<VecDeque<HubEvent>>,
    notify: Notify,
    stop: AtomicBool,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Watches for controllers and keeps them connected.
///
/// A background thread scans for devices (every 500 ms by default). Each physical controller,
/// recognised by its Bluetooth address, gets one [`Controller`] handle for the life of the
/// hub, which survives unplugging, sleep, and switching between USB and Bluetooth.
///
/// ```no_run
/// use ds5_native::{Hub, HubEvent};
///
/// let hub = Hub::new();
/// loop {
///     for event in hub.poll_events() {
///         match event {
///             HubEvent::Connected(pad) => println!("hello {:?}", pad.mac()),
///             HubEvent::Disconnected(pad) => println!("bye {:?}", pad.mac()),
///             _ => {}
///         }
///     }
///     // ... run a frame ...
/// #   break;
/// }
/// ```
pub struct Hub {
    inner: Arc<Inner>,
    thread: Option<JoinHandle<()>>,
}

impl std::fmt::Debug for Hub {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Hub").field("controllers", &lock(&self.inner.entries).len()).finish()
    }
}

impl Default for Hub {
    fn default() -> Self {
        Hub::new()
    }
}

impl Hub {
    /// Starts watching with default options.
    pub fn new() -> Hub {
        Hub::with_options(Options::default(), Duration::from_millis(500))
    }

    /// Starts watching with custom connection options and scan interval.
    pub fn with_options(options: Options, interval: Duration) -> Hub {
        let inner = Arc::new(Inner {
            options,
            entries: Mutex::new(Vec::new()),
            events: Mutex::new(VecDeque::new()),
            notify: Notify::default(),
            stop: AtomicBool::new(false),
        });
        let thread = {
            let inner = inner.clone();
            std::thread::Builder::new()
                .name("ds5-hub".into())
                .spawn(move || watch(&inner, interval))
                .ok()
        };
        Hub { inner, thread }
    }

    /// Takes the events that happened since the last call.
    pub fn poll_events(&self) -> Vec<HubEvent> {
        lock(&self.inner.events).drain(..).collect()
    }

    /// Waits up to `timeout` for an event, then takes all pending events.
    pub fn wait_events(&self, timeout: Duration) -> Vec<HubEvent> {
        let g = self.inner.notify.generation();
        if lock(&self.inner.events).is_empty() {
            self.inner.notify.wait(g, timeout);
        }
        self.poll_events()
    }

    /// Every controller seen so far, connected or not, in order of first connection.
    pub fn controllers(&self) -> Vec<Controller> {
        lock(&self.inner.entries).iter().map(|e| e.controller.clone()).collect()
    }

    /// Controllers currently connected.
    pub fn connected(&self) -> Vec<Controller> {
        self.controllers().into_iter().filter(Controller::is_connected).collect()
    }

    /// Waits until at least one controller is connected and returns the first.
    pub fn wait_for_controller(&self, timeout: Duration) -> Option<Controller> {
        let deadline = Instant::now() + timeout;
        loop {
            if let Some(c) = self.connected().into_iter().next() {
                return Some(c);
            }
            let now = Instant::now();
            if now >= deadline {
                return None;
            }
            let g = self.inner.notify.generation();
            self.inner.notify.wait(g, (deadline - now).min(Duration::from_millis(100)));
        }
    }
}

impl Drop for Hub {
    fn drop(&mut self) {
        self.inner.stop.store(true, Ordering::Release);
        self.inner.notify.notify();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        for e in lock(&self.inner.entries).drain(..) {
            e.controller.close();
        }
    }
}

fn push(inner: &Inner, event: HubEvent) {
    lock(&inner.events).push_back(event);
    inner.notify.notify();
}

fn watch(inner: &Inner, interval: Duration) {
    // Paths that failed to open, with when to retry them.
    let mut backoff: HashMap<String, Instant> = HashMap::new();
    loop {
        // Sampled before checking `stop`, so a wake-up sent during the scan is not missed.
        let g = inner.notify.generation();
        if inner.stop.load(Ordering::Acquire) {
            return;
        }
        scan(inner, &mut backoff);
        if inner.stop.load(Ordering::Acquire) {
            return;
        }
        inner.notify.wait(g, interval);
    }
}

fn open_failed(inner: &Inner, device: DeviceInfo, e: &Error) {
    push(
        inner,
        HubEvent::OpenFailed {
            permission_denied: matches!(e, Error::PermissionDenied(_)),
            error: e.to_string(),
            device,
        },
    );
}

fn scan(inner: &Inner, backoff: &mut HashMap<String, Instant>) {
    // Notice disconnections.
    for e in lock(&inner.entries).iter_mut() {
        if e.path.is_some() && !e.controller.is_connected() {
            e.controller.detach();
            e.path = None;
            push(inner, HubEvent::Disconnected(e.controller.clone()));
        }
    }
    let Ok(devices) = hid::enumerate() else { return };
    let now = Instant::now();
    backoff.retain(|path, until| *until > now && devices.iter().any(|d| &d.path == path));
    for device in devices {
        if backoff.contains_key(&device.path) {
            continue;
        }
        let known = lock(&inner.entries).iter().any(|e| e.path.as_deref() == Some(&device.path));
        if known {
            continue;
        }
        // Identify the controller first, without starting any output.
        let mac = match probe_mac(&device) {
            Ok(mac) => mac,
            Err(e) => {
                let delay = if matches!(e, Error::PermissionDenied(_)) { 5 } else { 2 };
                backoff.insert(device.path.clone(), now + Duration::from_secs(delay));
                open_failed(inner, device, &e);
                continue;
            }
        };
        let mut entries = lock(&inner.entries);
        match mac.and_then(|m| entries.iter_mut().find(|e| e.mac == Some(m))) {
            Some(e) if e.controller.is_connected() && device.transport != crate::Transport::Usb => {
                // Already connected (by cable): ignore its Bluetooth interface while the cable
                // connection lasts, so the two never take turns.
                backoff.insert(device.path.clone(), now + Duration::from_secs(2));
            }
            Some(e) => {
                // The same controller again: give the connection to the existing handle so the
                // game keeps its handle, output state and haptics.
                match e.controller.attach(&device) {
                    Ok(()) => {
                        e.path = Some(device.path.clone());
                        push(inner, HubEvent::Reconnected(e.controller.clone()));
                    }
                    Err(err) => {
                        e.path = None;
                        backoff.insert(device.path.clone(), now + Duration::from_secs(1));
                        open_failed(inner, device, &err);
                    }
                }
            }
            None => {
                let controller = Controller::detached(inner.options);
                match controller.attach(&device) {
                    Ok(()) => {
                        let mac = controller.mac().or(mac);
                        entries.push(Entry {
                            controller: controller.clone(),
                            mac,
                            path: Some(device.path),
                        });
                        push(inner, HubEvent::Connected(controller));
                    }
                    Err(err) => {
                        backoff.insert(device.path.clone(), now + Duration::from_secs(2));
                        open_failed(inner, device, &err);
                    }
                }
            }
        }
    }
}

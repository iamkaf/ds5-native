use ds5_native::{Controller, Hub, HubEvent};
use godot::classes::{INode, Node};
use godot::prelude::*;

use crate::dualsense::DualSense;

/// Finds DualSense controllers as they connect and keeps one `DualSense` per physical
/// controller across disconnections and USB/Bluetooth switches.
///
/// Starts watching when it enters the tree (unless `auto_start` is off) and polls every
/// frame; stops and closes every controller when it leaves.
#[derive(GodotClass)]
#[class(base=Node)]
pub struct DualSenseHub {
    /// Start watching for controllers when the node is ready.
    #[export]
    auto_start: bool,
    hub: Option<Hub>,
    pads: Vec<(Controller, Gd<DualSense>)>,
    base: Base<Node>,
}

impl DualSenseHub {
    fn pad_for(&mut self, controller: Controller) -> Gd<DualSense> {
        if let Some((_, pad)) = self.pads.iter().find(|(c, _)| c.same_as(&controller)) {
            return pad.clone();
        }
        let pad = DualSense::wrap(controller.clone());
        self.pads.push((controller, pad.clone()));
        pad
    }
}

#[godot_api]
impl INode for DualSenseHub {
    fn init(base: Base<Node>) -> Self {
        DualSenseHub { auto_start: true, hub: None, pads: Vec::new(), base }
    }

    fn ready(&mut self) {
        if self.auto_start {
            self.start();
        }
    }

    fn process(&mut self, _delta: f64) {
        let Some(hub) = &self.hub else { return };
        for event in hub.poll_events() {
            match event {
                HubEvent::Connected(c) => {
                    let pad = self.pad_for(c);
                    self.signals().controller_connected().emit(&pad);
                }
                HubEvent::Reconnected(c) => {
                    let pad = self.pad_for(c);
                    self.signals().controller_reconnected().emit(&pad);
                }
                HubEvent::Disconnected(c) => {
                    let pad = self.pad_for(c);
                    self.signals().controller_disconnected().emit(&pad);
                }
                HubEvent::OpenFailed { permission_denied, error, .. } => {
                    let message = if permission_denied {
                        format!(
                            "{error} (permission denied: on Linux, install the ds5-native udev rule)"
                        )
                    } else {
                        error
                    };
                    self.signals().open_failed().emit(&GString::from(&message));
                }
                _ => {}
            }
        }
    }

    fn exit_tree(&mut self) {
        self.stop();
    }
}

#[godot_api]
impl DualSenseHub {
    /// A controller the hub had not seen before connected.
    #[signal]
    fn controller_connected(pad: Gd<DualSense>);

    /// A known controller connected again, possibly over another transport. `pad` is the
    /// same object as before.
    #[signal]
    fn controller_reconnected(pad: Gd<DualSense>);

    /// A controller disconnected. `pad` stays valid and will reconnect.
    #[signal]
    fn controller_disconnected(pad: Gd<DualSense>);

    /// A controller was found but could not be opened.
    #[signal]
    fn open_failed(message: GString);

    /// Starts watching for controllers. Called automatically unless `auto_start` is off.
    #[func]
    fn start(&mut self) {
        if self.hub.is_none() {
            self.hub = Some(Hub::new());
        }
    }

    /// Stops watching and closes every controller. Their `DualSense` objects report
    /// disconnected afterwards.
    #[func]
    fn stop(&mut self) {
        // Dropping the hub joins its thread and closes the controllers.
        self.hub = None;
        self.pads.clear();
    }

    #[func]
    fn is_running(&self) -> bool {
        self.hub.is_some()
    }

    /// Every controller seen so far, connected or not, in order of first connection.
    #[func]
    fn get_controllers(&self) -> Array<Gd<DualSense>> {
        self.pads.iter().map(|(_, p)| p.clone()).collect()
    }

    /// The controllers connected right now.
    #[func]
    fn get_connected_controllers(&self) -> Array<Gd<DualSense>> {
        self.pads.iter().filter(|(c, _)| c.is_connected()).map(|(_, p)| p.clone()).collect()
    }
}

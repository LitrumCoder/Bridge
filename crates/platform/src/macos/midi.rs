//! macOS MIDI through CoreMIDI (`midir`): virtual source/destination ports appear directly
//! to DAWs and synth apps alongside hardware CoreMIDI ports (ADR-0009).

use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use midir::os::unix::{VirtualInput, VirtualOutput};
use midir::{Ignore, MidiInput, MidiInputConnection, MidiOutput, MidiOutputConnection};

use crate::{MidiIn, MidiOut, MidiPorts, MidiSink, PlatformError};

const CLIENT: &str = "Bridge";

fn os(e: impl std::fmt::Display) -> PlatformError {
    PlatformError::Os(e.to_string())
}

struct Input(#[allow(dead_code)] MidiInputConnection<()>);
impl MidiIn for Input {}

struct Output(Arc<Mutex<MidiOutputConnection>>);

impl MidiOut for Output {
    fn send(&mut self, msg: &[u8]) -> Result<(), PlatformError> {
        self.0
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .send(msg)
            .map_err(os)
    }
}

pub(crate) fn is_bridge_port(ours: &HashSet<String>, name: &str) -> bool {
    ours.contains(name) || name.starts_with("Bridge In") || name.starts_with("Bridge Out")
}

/// CoreMIDI access; tracks our own virtual port names so `inputs`/`outputs` filter them out.
#[derive(Default)]
pub struct MacMidi {
    ours: Arc<Mutex<HashSet<String>>>,
}

impl MacMidi {
    pub fn new() -> Self {
        Self::default()
    }

    fn remember(&self, name: &str) {
        self.ours
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .insert(name.to_owned());
    }
}

impl MidiPorts for MacMidi {
    fn inputs(&self) -> Vec<String> {
        let ours = self.ours.lock().unwrap_or_else(|p| p.into_inner()).clone();
        MidiInput::new(CLIENT)
            .map(|i| {
                i.ports()
                    .iter()
                    .filter_map(|p| i.port_name(p).ok())
                    .filter(|n| !is_bridge_port(&ours, n))
                    .collect()
            })
            .unwrap_or_default()
    }

    fn outputs(&self) -> Vec<String> {
        let ours = self.ours.lock().unwrap_or_else(|p| p.into_inner()).clone();
        MidiOutput::new(CLIENT)
            .map(|o| {
                o.ports()
                    .iter()
                    .filter_map(|p| o.port_name(p).ok())
                    .filter(|n| !is_bridge_port(&ours, n))
                    .collect()
            })
            .unwrap_or_default()
    }

    fn open_input(
        &self,
        name: &str,
        sink: Arc<dyn MidiSink>,
    ) -> Result<Box<dyn MidiIn>, PlatformError> {
        let mut input = MidiInput::new(CLIENT).map_err(os)?;
        input.ignore(Ignore::None);
        let port = input
            .ports()
            .into_iter()
            .find(|p| input.port_name(p).is_ok_and(|n| n == name))
            .ok_or_else(|| PlatformError::Os(format!("no MIDI input {name}")))?;
        let conn = input
            .connect(
                &port,
                CLIENT,
                move |_ts, msg, _| sink.on_midi(Instant::now(), msg),
                (),
            )
            .map_err(os)?;
        Ok(Box::new(Input(conn)))
    }

    fn open_output(&self, name: &str) -> Result<Box<dyn MidiOut>, PlatformError> {
        let out = MidiOutput::new(CLIENT).map_err(os)?;
        let port = out
            .ports()
            .into_iter()
            .find(|p| out.port_name(p).is_ok_and(|n| n == name))
            .ok_or_else(|| PlatformError::Os(format!("no MIDI output {name}")))?;
        let conn = out.connect(&port, CLIENT).map_err(os)?;
        Ok(Box::new(Output(Arc::new(Mutex::new(conn)))))
    }

    fn virtual_source(&self, name: &str) -> Result<Box<dyn MidiOut>, PlatformError> {
        self.remember(name);
        let out = MidiOutput::new(CLIENT).map_err(os)?;
        let conn = out.create_virtual(name).map_err(os)?;
        Ok(Box::new(Output(Arc::new(Mutex::new(conn)))))
    }

    fn virtual_destination(
        &self,
        name: &str,
        sink: Arc<dyn MidiSink>,
    ) -> Result<Box<dyn MidiIn>, PlatformError> {
        self.remember(name);
        let mut input = MidiInput::new(CLIENT).map_err(os)?;
        input.ignore(Ignore::None);
        let conn = input
            .create_virtual(
                name,
                move |_ts, msg, _| sink.on_midi(Instant::now(), msg),
                (),
            )
            .map_err(os)?;
        Ok(Box::new(Input(conn)))
    }
}

#[cfg(test)]
mod tests {
    use super::is_bridge_port;
    use std::collections::HashSet;

    #[test]
    fn filters_bridge_virtual_ports() {
        let mut ours = HashSet::new();
        ours.insert("Bridge Custom".into());
        assert!(is_bridge_port(&ours, "Bridge Custom"));
        assert!(is_bridge_port(&ours, "Bridge In"));
        assert!(is_bridge_port(&ours, "Bridge Out (Remote)"));
        assert!(!is_bridge_port(&ours, "IAC Driver Bus 1"));
    }
}

//! Relative touchpad and keyboard sender for Android (`FeatureId::INPUT`).

use std::collections::HashMap;

use bridge_core::{
    Feature, FeatureCx, FeatureError, FeatureInfo, LocalPost, PeerDownReason, PeerId,
};
use bridge_protocol::control::DeviceState;
use bridge_protocol::input::{
    Button, HidUsage, InputMessage, Key, MAX_WHEEL, Motion, MouseButton, ReleaseAll, Text, Wheel,
};
use bridge_protocol::{BoundedString, ChannelClass, FeatureId, PermissionId, encode_payload};
use tracing::warn;

const TEXT_CHUNK_BYTES: usize = 256;

#[derive(Clone)]
pub(crate) struct TouchpadHandle {
    post: LocalPost,
}

enum Local {
    Move {
        peer: PeerId,
        dx: i32,
        dy: i32,
    },
    Button {
        peer: PeerId,
        button: MouseButton,
        down: bool,
    },
    Click {
        peer: PeerId,
        button: MouseButton,
    },
    Wheel {
        peer: PeerId,
        dx: i32,
        dy: i32,
    },
    Key {
        peer: PeerId,
        usage: HidUsage,
        down: bool,
    },
    Text {
        peer: PeerId,
        text: String,
    },
    ReleaseAll {
        peer: PeerId,
    },
}

impl TouchpadHandle {
    pub(crate) fn move_rel(&self, peer: PeerId, dx: i32, dy: i32) {
        (self.post)(Box::new(Local::Move { peer, dx, dy }));
    }

    pub(crate) fn button(&self, peer: PeerId, button: MouseButton, down: bool) {
        (self.post)(Box::new(Local::Button { peer, button, down }));
    }

    pub(crate) fn click(&self, peer: PeerId, button: MouseButton) {
        (self.post)(Box::new(Local::Click { peer, button }));
    }

    pub(crate) fn wheel(&self, peer: PeerId, dx: i32, dy: i32) {
        (self.post)(Box::new(Local::Wheel { peer, dx, dy }));
    }

    pub(crate) fn key(&self, peer: PeerId, usage: HidUsage, down: bool) {
        (self.post)(Box::new(Local::Key { peer, usage, down }));
    }

    pub(crate) fn text(&self, peer: PeerId, text: String) {
        (self.post)(Box::new(Local::Text { peer, text }));
    }

    pub(crate) fn release_all(&self, peer: PeerId) {
        (self.post)(Box::new(Local::ReleaseAll { peer }));
    }
}

pub(crate) struct TouchpadFeature {
    local_state: DeviceState,
    seq_by_peer: HashMap<PeerId, u32>,
}

impl TouchpadFeature {
    pub(crate) fn new(post: LocalPost) -> (Self, TouchpadHandle) {
        (
            Self {
                local_state: DeviceState::Connected,
                seq_by_peer: HashMap::new(),
            },
            TouchpadHandle { post },
        )
    }

    fn can_send(&self, cx: &FeatureCx<'_>, peer: &PeerId) -> bool {
        self.local_state == DeviceState::Connected
            && cx
                .peer(peer)
                .is_some_and(|v| v.allows_us && v.state == DeviceState::Connected)
    }

    fn next_seq(&mut self, peer: PeerId) -> u32 {
        let next = self.seq_by_peer.entry(peer).or_insert(0);
        *next = next.wrapping_add(1);
        if *next == 0 {
            *next = 1;
        }
        *next
    }

    fn send_msg(cx: &mut FeatureCx<'_>, peer: PeerId, msg: InputMessage) {
        match msg.to_envelope() {
            Ok(env) => cx.send_encoded(peer, env.kind, env.payload),
            Err(e) => warn!("cannot encode touchpad input message: {e}"),
        }
    }

    fn send_text(&mut self, cx: &mut FeatureCx<'_>, peer: PeerId, raw: &str) {
        for chunk in chunk_sanitized_text(raw, TEXT_CHUNK_BYTES) {
            Self::send_msg(
                cx,
                peer,
                Text {
                    text: BoundedString::truncating(&chunk),
                }
                .into(),
            );
        }
    }
}

/// Sanitizes control characters (`\r` -> `\n`, drops disallowed control chars) and splits
/// into valid UTF-8 chunks of at most `max_bytes` bytes.
pub(crate) fn chunk_sanitized_text(raw: &str, max_bytes: usize) -> Vec<String> {
    let clean: String = raw
        .chars()
        .filter_map(|c| match c {
            '\r' => Some('\n'),
            c if c.is_control() && c != '\n' && c != '\t' => None,
            c => Some(c),
        })
        .collect();
    if clean.is_empty() || max_bytes == 0 {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut start = 0;
    while start < clean.len() {
        let remaining = clean.len() - start;
        if remaining <= max_bytes {
            out.push(clean[start..].to_owned());
            break;
        }
        let mut end = start + max_bytes;
        while end > start && !clean.is_char_boundary(end) {
            end -= 1;
        }
        if end == start {
            // Single scalar longer than `max_bytes` cannot happen for UTF-8 with 256,
            // but advance by one scalar defensively.
            let Some(ch) = clean[start..].chars().next() else {
                break;
            };
            end = start + ch.len_utf8();
        }
        out.push(clean[start..end].to_owned());
        start = end;
    }
    out
}

impl Feature for TouchpadFeature {
    fn info(&self) -> FeatureInfo {
        FeatureInfo {
            id: FeatureId::INPUT,
            name: "input",
            versions: 1..=1,
            channel: ChannelClass::InputEvents,
            permission: Some(PermissionId::INPUT),
        }
    }

    fn on_peer_up(&mut self, _cx: &mut FeatureCx<'_>, _peer: PeerId, _version: u16) {}

    fn on_peer_down(&mut self, _cx: &mut FeatureCx<'_>, peer: PeerId, _reason: PeerDownReason) {
        self.seq_by_peer.remove(&peer);
    }

    fn on_device_state(&mut self, _cx: &mut FeatureCx<'_>, state: DeviceState) {
        self.local_state = state;
    }

    fn on_message(
        &mut self,
        _cx: &mut FeatureCx<'_>,
        _peer: PeerId,
        _kind: u16,
        _payload: &[u8],
    ) -> Result<(), FeatureError> {
        Ok(())
    }

    fn on_datagram(
        &mut self,
        _cx: &mut FeatureCx<'_>,
        _peer: PeerId,
        _payload: &[u8],
    ) -> Result<(), FeatureError> {
        Ok(())
    }

    fn on_local(&mut self, cx: &mut FeatureCx<'_>, event: Box<dyn std::any::Any + Send>) {
        let Ok(cmd) = event.downcast::<Local>() else {
            return;
        };
        match *cmd {
            Local::Move { peer, dx, dy } => {
                if !self.can_send(cx, &peer) || (dx == 0 && dy == 0) {
                    return;
                }
                let seq = self.next_seq(peer);
                let motion = Motion::Relative { seq, dx, dy };
                match encode_payload(&motion) {
                    Ok(bytes) => cx.send_datagram(peer, bytes),
                    Err(e) => warn!("cannot encode relative motion: {e}"),
                }
            }
            Local::Button { peer, button, down } => {
                if !self.can_send(cx, &peer) {
                    return;
                }
                Self::send_msg(cx, peer, Button { button, down }.into());
            }
            Local::Click { peer, button } => {
                if !self.can_send(cx, &peer) {
                    return;
                }
                Self::send_msg(cx, peer, Button { button, down: true }.into());
                Self::send_msg(
                    cx,
                    peer,
                    Button {
                        button,
                        down: false,
                    }
                    .into(),
                );
            }
            Local::Wheel { peer, dx, dy } => {
                if !self.can_send(cx, &peer) || (dx == 0 && dy == 0) {
                    return;
                }
                let dx = dx.clamp(-MAX_WHEEL, MAX_WHEEL);
                let dy = dy.clamp(-MAX_WHEEL, MAX_WHEEL);
                Self::send_msg(cx, peer, Wheel { dx, dy }.into());
            }
            Local::Key { peer, usage, down } => {
                if !self.can_send(cx, &peer) || usage.0 > HidUsage::MAX {
                    return;
                }
                Self::send_msg(
                    cx,
                    peer,
                    Key {
                        usage,
                        down,
                        repeat: false,
                    }
                    .into(),
                );
            }
            Local::Text { peer, text } => {
                if !self.can_send(cx, &peer) {
                    return;
                }
                self.send_text(cx, peer, &text);
            }
            Local::ReleaseAll { peer } => {
                if !self.can_send(cx, &peer) {
                    return;
                }
                Self::send_msg(cx, peer, ReleaseAll.into());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_chunking_preserves_utf8_boundaries_and_sanitizes_control_chars() {
        let chunks = chunk_sanitized_text("Hello\r\n\u{001b}Мир\t!", 6);
        let rejoined: String = chunks.concat();
        assert_eq!(rejoined, "Hello\n\nМир\t!");
        assert!(chunks.iter().all(|c| c.len() <= 6));
    }
}

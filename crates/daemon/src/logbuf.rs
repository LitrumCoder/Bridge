//! Ring buffer and `tracing` layer for daemon logs exposed to the UI and CLI.

use std::collections::VecDeque;
use std::fmt::Write as _;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use bridge_ipc::{LogEntry, UiEvent};
use tokio::sync::broadcast;
use tracing::field::{Field, Visit};
use tracing::{Event, Level, Subscriber};
use tracing_subscriber::Layer;
use tracing_subscriber::layer::Context;

const MAX_LOGS: usize = 500;

#[derive(Clone)]
pub struct LogBuffer {
    inner: Arc<Mutex<(u64, VecDeque<LogEntry>)>>,
    tx: broadcast::Sender<UiEvent>,
}

impl LogBuffer {
    pub fn new(tx: broadcast::Sender<UiEvent>) -> Self {
        Self {
            inner: Arc::new(Mutex::new((0, VecDeque::with_capacity(MAX_LOGS)))),
            tx,
        }
    }

    pub fn push(&self, level: &str, target: &str, message: String) {
        let timestamp_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        let entry = {
            let mut g = self.inner.lock().unwrap_or_else(|p| p.into_inner());
            g.0 += 1;
            let seq = g.0;
            let entry = LogEntry {
                seq,
                timestamp_ms,
                level: level.to_owned(),
                target: target.to_owned(),
                message,
            };
            g.1.push_back(entry.clone());
            if g.1.len() > MAX_LOGS {
                g.1.pop_front();
            }
            entry
        };
        let _ = self.tx.send(UiEvent::Log(entry));
    }

    pub fn since(&self, since: u64) -> (u64, Vec<LogEntry>) {
        let g = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        (g.0, g.1.iter().filter(|e| e.seq > since).cloned().collect())
    }
}

impl Default for LogBuffer {
    fn default() -> Self {
        let (tx, _) = broadcast::channel(1);
        Self::new(tx)
    }
}

struct Visitor {
    message: Option<String>,
    fields: String,
}

impl Visit for Visitor {
    fn record_str(&mut self, field: &Field, value: &str) {
        if field.name() == "message" {
            self.message = Some(value.to_owned());
        } else {
            let _ = write!(self.fields, " {}={value}", field.name());
        }
    }

    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        if field.name() == "message" {
            self.message = Some(format!("{value:?}"));
        } else {
            let _ = write!(self.fields, " {}={value:?}", field.name());
        }
    }
}

pub struct LogLayer {
    buf: LogBuffer,
}

impl LogLayer {
    pub fn new(buf: LogBuffer) -> Self {
        Self { buf }
    }
}

impl<S: Subscriber> Layer<S> for LogLayer {
    fn on_event(&self, event: &Event<'_>, _ctx: Context<'_, S>) {
        let meta = event.metadata();
        if *meta.level() > Level::INFO {
            return;
        }
        let mut visitor = Visitor {
            message: None,
            fields: String::new(),
        };
        event.record(&mut visitor);
        let mut msg = visitor.message.unwrap_or_default();
        if !visitor.fields.is_empty() {
            msg.push_str(&visitor.fields);
        }
        self.buf.push(meta.level().as_str(), meta.target(), msg);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_bounded_history_and_queries_since() {
        let (tx, mut rx) = broadcast::channel(1024);
        let buf = LogBuffer::new(tx);
        for i in 0..505 {
            buf.push("INFO", "bridge_daemon", format!("msg {i}"));
        }
        let (next, all) = buf.since(0);
        assert_eq!(next, 505);
        assert_eq!(all.len(), MAX_LOGS);
        assert_eq!(all[0].seq, 6);

        let (next2, tail) = buf.since(503);
        assert_eq!(next2, 505);
        assert_eq!(tail.len(), 2);
        assert_eq!(tail[1].message, "msg 504");
        assert!(rx.try_recv().is_ok());
    }
}

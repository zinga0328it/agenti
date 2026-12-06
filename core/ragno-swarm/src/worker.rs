//! Elaborazione esclusivamente simulata, con deduplicazione per processo.

use crate::{identity::Transport, Adapter, Assignment, Error};
use serde::Serialize;
use std::collections::HashSet;

pub const MAX_MESSAGES: usize = 100;
pub const MAX_MESSAGE_BYTES: usize = 16 * 1024;

#[derive(Debug, Serialize)]
pub struct Report {
    pub id: Option<String>,
    pub status: &'static str,
    pub error: Option<&'static str>,
    pub revocation: &'static str,
}

impl Report {
    pub fn failure(id: Option<String>, error: &'static str, revocation: &'static str) -> Self {
        Self {
            id,
            status: "failed",
            error: Some(error),
            revocation,
        }
    }
}

pub struct Worker<T> {
    adapter: Adapter<T>,
    seen: HashSet<String>,
}

impl<T: Transport> Worker<T> {
    pub fn new(adapter: Adapter<T>) -> Self {
        Self {
            adapter,
            seen: HashSet::new(),
        }
    }

    pub async fn handle(&mut self, frame: &[u8]) -> Report {
        if frame.len() > MAX_MESSAGE_BYTES {
            return Report::failure(None, "message_too_large", "not_attempted");
        }
        let assignment: Assignment = match serde_json::from_slice(frame) {
            Ok(value) => value,
            Err(_) => return Report::failure(None, "invalid_json", "not_attempted"),
        };
        let id = assignment.id.clone();
        if let Err(error) = assignment.validate() {
            let code = match error {
                Error::UnknownAgent => "unknown_agent",
                _ => "invalid_assignment",
            };
            return Report::failure(assignment.valid_id().then_some(id), code, "not_attempted");
        }
        if self.seen.contains(&id) {
            return Report::failure(Some(id), "duplicate", "not_attempted");
        }
        if self.seen.len() >= MAX_MESSAGES {
            return Report::failure(Some(id), "message_limit", "not_attempted");
        }
        self.seen.insert(id.clone());
        if self.adapter.authenticate().await.is_err() {
            return Report::failure(Some(id), "authentication_failed", "unknown");
        }
        let result = self.adapter.simulate(assignment).await;
        let revoked = self.adapter.revoke().await.is_ok();
        if !revoked {
            let code = if result.is_err() {
                "simulation_and_revocation_failed"
            } else {
                "revocation_failed"
            };
            return Report::failure(Some(id), code, "unknown");
        }
        if result.is_err() {
            return Report::failure(Some(id), "simulation_failed", "revoked");
        }
        Report {
            id: Some(id),
            status: "simulated",
            error: None,
            revocation: "revoked",
        }
    }
}

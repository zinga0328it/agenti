//! Adattatore RAGNO: catalogo e incarichi esclusivamente simulati.

pub mod identity;
pub mod inventory;

use identity::{canonical_request, Client, Error as IdentityError, Transport};
use serde::Serialize;
use std::collections::HashMap;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum Error {
    #[error("identificatore o descrizione non validi")]
    Invalid,
    #[error("agente non presente nel catalogo")]
    UnknownAgent,
    #[error("incarico gia presente")]
    Duplicate,
    #[error("autenticazione ZINGA fallita: {0}")]
    Identity(#[from] IdentityError),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Assignment {
    pub id: String,
    pub agent: String,
    pub description: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SimulatedResult {
    pub assignment: Assignment,
}

/// Non avvia processi, agenti, servizi o operazioni sui progetti.
pub struct Adapter<T> {
    identity: Client<T>,
    results: HashMap<String, SimulatedResult>,
}

impl<T: Transport> Adapter<T> {
    pub fn new(identity: Client<T>) -> Self {
        Self {
            identity,
            results: HashMap::new(),
        }
    }

    pub async fn authenticate(&mut self) -> Result<(), Error> {
        self.identity.authenticate().await?;
        Ok(())
    }

    pub fn result(&self, id: &str) -> Option<&SimulatedResult> {
        self.results.get(id)
    }

    pub async fn simulate(&mut self, assignment: Assignment) -> Result<SimulatedResult, Error> {
        if assignment.id.is_empty()
            || assignment.id.len() > 64
            || !assignment
                .id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
            || assignment.description.trim().is_empty()
            || assignment.description.len() > 4096
        {
            return Err(Error::Invalid);
        }
        if !inventory::AGENTS.iter().any(|a| a.name == assignment.agent) {
            return Err(Error::UnknownAgent);
        }
        if self.results.contains_key(&assignment.id) {
            return Err(Error::Duplicate);
        }
        let payload = serde_json::to_vec(&assignment).map_err(|_| Error::Invalid)?;
        let request = canonical_request("ragno", "simulate_assignment", b"", &payload)?;
        self.identity.authorize(&request).await?;
        let result = SimulatedResult { assignment };
        self.results
            .insert(result.assignment.id.clone(), result.clone());
        Ok(result)
    }
}

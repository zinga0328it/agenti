//! ALE Swarm Switchboard — Centralino Rust per coordinamento nodi
//!
//! Architettura:
//! - ALE: Orchestratore centrale
//! - RAGNO: Primo nodo sperimentale
//! - ZINGA: Gestore credenziali (futuro)
//! - Yggdrasil/SSH: Comunicazione tra nodi
//! - Lia: Coordinamento tramite MCP

pub mod aaa_lab_dispatch;
pub mod agent_workspace;
pub mod ale_dev;
pub mod audit;
pub mod broker;
pub mod config;
pub mod db;
pub mod dispatcher;
pub mod identity;
pub mod locking;
pub mod mcp;
pub mod presidency_auth;
pub mod proposal;
pub mod ragno_dispatch;
pub mod registry;
pub mod zinga;

pub use audit::Audit;
pub use broker::Broker;
pub use config::Config;
pub use db::Database;
pub use dispatcher::Dispatcher;
pub use identity::IdentityProvider;
pub use locking::LockManager;
pub use ragno_dispatch::{RagnoConfig, RagnoDispatcher, SshTransport};
pub use registry::Registry;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeRole {
    Ale,
    Aaa,
    Ragno,
    Zinga,
    Lia,
}

impl std::fmt::Display for NodeRole {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Ale => write!(f, "ALE"),
            Self::Aaa => write!(f, "AAA"),
            Self::Ragno => write!(f, "RAGNO"),
            Self::Zinga => write!(f, "ZINGA"),
            Self::Lia => write!(f, "LIA"),
        }
    }
}

pub mod lab_client;

pub mod lab_transport;

pub mod lab_dispatch;

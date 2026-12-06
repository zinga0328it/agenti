use std::path::{Path, PathBuf};

/// Configurazione centralino Swarm
#[derive(Debug, Clone)]
pub struct Config {
    pub db_path: PathBuf,
    pub node_id: String,
    pub node_role: crate::NodeRole,
    pub listen_addr: String,
    pub yggdrasil_iface: String,
    pub message_timeout_secs: u64,
    pub audit_enabled: bool,
}

impl Config {
    pub fn new(node_id: String, role: crate::NodeRole) -> Self {
        Self {
            db_path: PathBuf::from("./swarm.db"),
            node_id,
            node_role: role,
            listen_addr: "127.0.0.1:9811".to_string(),
            yggdrasil_iface: "ygg0".to_string(),
            message_timeout_secs: 30,
            audit_enabled: true,
        }
    }

    pub fn with_db_path<P: AsRef<Path>>(mut self, path: P) -> Self {
        self.db_path = path.as_ref().to_path_buf();
        self
    }

    pub fn with_listen_addr(mut self, addr: String) -> Self {
        self.listen_addr = addr;
        self
    }

    pub fn with_timeout_secs(mut self, secs: u64) -> Self {
        self.message_timeout_secs = secs;
        self
    }
}

impl Default for Config {
    fn default() -> Self {
        Self::new("ale-node-1".to_string(), crate::NodeRole::Ale)
    }
}

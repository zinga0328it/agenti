//! Nomi degli agenti disponibili nella sessione, non verifica del filesystem.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Agent {
    pub name: &'static str,
    pub scope: &'static str,
}

pub const AGENTS: [Agent; 15] = [
    Agent {
        name: "apache2",
        scope: "Apache2",
    },
    Agent {
        name: "backend-project",
        scope: "backend Rust",
    },
    Agent {
        name: "bash",
        scope: "script Bash",
    },
    Agent {
        name: "fail2ban",
        scope: "Fail2Ban",
    },
    Agent {
        name: "falco",
        scope: "Falco",
    },
    Agent {
        name: "html-frontend",
        scope: "frontend statico",
    },
    Agent {
        name: "nftables",
        scope: "nftables",
    },
    Agent {
        name: "nftables-cli",
        scope: "automazione nftables",
    },
    Agent {
        name: "orchestratore-etc",
        scope: "coordinamento ETC",
    },
    Agent {
        name: "orchestratore-home",
        scope: "coordinamento HOME",
    },
    Agent {
        name: "orchestratore-var",
        scope: "coordinamento VAR",
    },
    Agent {
        name: "servicess-orchestrator",
        scope: "coordinamento generale",
    },
    Agent {
        name: "static-deploy",
        scope: "pubblicazione statica",
    },
    Agent {
        name: "tor",
        scope: "Tor",
    },
    Agent {
        name: "yggdrasil",
        scope: "Yggdrasil",
    },
];

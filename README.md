# ALE-SWARM — AI Super IDE

**Dall'idea al software, su infrastruttura di proprietà del cliente.**

Progetto R&D di Servicess.net per un ambiente di sviluppo agentico che mira a sostituire progressivamente gli IDE tradizionali nei flussi supportati. ChatGPT coordina progettazione, sviluppo, collaudo, revisione di sicurezza e distribuzione mediante strumenti MCP, agenti specializzati e infrastruttura modulare.

L'offerta prevista integra hardware, connettori, sviluppo, sicurezza e manutenzione professionale, con software e database ospitati sull'infrastruttura del cliente. Il primo pilot applicativo riguarda il gestionale Servicess distribuito tra RAGNO e AAA/PostgreSQL, con verifiche del livello web e delle identità distribuite. Il nucleo locale è operativo; l'autonomia completa e gli aggiornamenti hardware orchestrati sono obiettivi da collaudare.

**[Visione commerciale, architettura, progetto pilota e roadmap](core/swarm/VISION.md)** · [Documentazione tecnica MCP](core/swarm/README.md)

---

# agenti
Laboratorio R&amp;D per agenti AI distribuiti: architettura multi-nodo isolata, FastAPI, Yggdrasil, broker/relay, sicurezza fail-closed, Falco, honeypot e memoria decisionale dell’agente architetto.

## Come lavorano gli agenti

Qualsiasi agente (umano o AI) che opera su questo repository deve prima
leggere [`AGENTS.md`](./AGENTS.md): definisce i rami di lavoro per area
(`feat/apache-*`, `feat/nftables-*`, `feat/ollama-guard-*`,
`feat/cloudflared-*`, `feat/mcp-*`, `fix/*`, `docs/*`), la struttura logica
del repository (`core/`, `infra/`, `scripts/`, `memoria/`), le regole di
sicurezza per le configurazioni LIVE (backup, verifica, test, rollback prima
di ogni modifica) e cosa non deve mai finire in Git (password, token,
chiavi, secret). `main` contiene solo stato stabile: nessuno sviluppa
direttamente su `main`.

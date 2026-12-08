# ALE Swarm

Core Rust per il registro swarm, i progetti locali, i job, l'audit e lo
sviluppo ALE. SQLite conserva lo stato operativo; il server MCP usa il
trasporto stdio esistente e non apre porte di rete.

## Associazione agente-nodo

Le associazioni sono persistite in `agent_node_bindings`, con chiavi esterne
verso agenti e nodi e un solo nodo associabile a ciascun agente. La creazione
dello schema aggiunge la tabella senza modificare i record esistenti; non viene
creata alcuna associazione automatica.


La procedura per onboarding dei PC, test dei connettori e contributi GitHub e'
documentata in [NODE_ONBOARDING_AND_GITHUB.md](NODE_ONBOARDING_AND_GITHUB.md).
L'operatore locale associa esplicitamente un agente già registrato a un nodo:
Il connettore esistente espone 41 tool. Le funzioni swarm mantengono le
```bash
cargo run -- bind-agent --agent-id agent-ID --node-id RAGNO-ID --db ./swarm.db
```

Il comando rifiuta associazioni duplicate e registra il binding e l'evento
`AGENT_NODE_BOUND` nella stessa transazione. Le associazioni non sono
modificabili tramite MCP; `swarm_list_agents` mostra `node_id` (null se non
associato).

## Server MCP di Lia

Avvio diretto per test o configurazione in un host MCP:

```bash
cd core/swarm
cargo run -- mcp --db /percorso/locale/swarm.db
```

Il processo usa stdin/stdout come canale MCP; `stdout` contiene solo messaggi
JSON-RPC. Se `--db` e omesso usa `SWARM_DB_PATH`, oppure `./swarm.db`.
L'host MCP deve avviare questo comando come server stdio per Lia.
`swarm_register_node` accetta anche il ruolo `AAA`; il record non certifica
raggiungibilita' o inventario del nodo.

Per onboarding di PC, test connettori e flusso GitHub consultare
[NODE_ONBOARDING_AND_GITHUB.md](NODE_ONBOARDING_AND_GITHUB.md).

Il connettore esistente espone 41 tool. Le funzioni swarm mantengono le
operazioni di coordinamento; i tool `ale_dev_*` operano invece su tutti i
progetti sotto `/home/ale/einstein`. `project_id` e' un percorso relativo
(per esempio `einstein-gravity-lab` o `einstein-gravity-lab/src`); `.` indica
la radice. I percorsi assoluti, traversal e symlink sono rifiutati. La
creazione non ha un limite applicativo al numero di esperimenti.

`ale_dev_create_project` crea una cartella indipendente con `src`, `tests`,
`results` e `docs`; i template disponibili sono Cargo, Lean e Python.
`ale_dev_list_files` restituisce pagine da 1000 elementi usando `offset` e
`next_offset`. I file con nomi tipici di credenziali e `.ale-swarm` sono
esclusi dalla lettura MCP. Le modifiche file sono atomiche e salvano la
versione precedente nel database; `ale_dev_rollback_file` ripristina quel
file.

`ale_dev_snapshot_project` crea uno snapshot del codice in
`/home/ale/einstein/.ale-swarm/snapshots`; i task creano automaticamente uno
snapshot prima dell'esecuzione. Cache, symlink e file che sembrano contenere
credenziali sono esclusi. Snapshot oltre 20.000 file o 128 MiB vengono
rifiutati senza avviare il task. `ale_dev_rollback_project` conserva prima
uno snapshot di sicurezza dello stato corrente.

`ale_dev_start_task` accoda task persistenti Cargo, Lean/Lake/Mathlib e
Python. `python_env` crea `.venv`; `python_install` installa `requirements.txt`
in quell'ambiente; `python_run` accetta un file `.py` relativo opzionale.
`lake_run` avvia un eseguibile Lake indicato per nome.
I task ricevono un timeout di 30 minuti e log con limite di 512 KiB. Stato,
codice di uscita, log e snapshot ID sono recuperabili con
`ale_dev_get_task` e `ale_dev_list_tasks` dopo il riavvio del server.

L'immagine `ale-swarm-dev:latest` viene costruita al primo task se assente e
include Rust, Lean/Lake, Python, pytest, Node 22.18.0, Codex CLI 0.174.0,
Codex Security 0.12.1 e Tinyproxy.
Build/test/run usano container con root filesystem read-only, capability
rimosse, UID del proprietario del progetto e quote di CPU/memoria. Non vengono
montati home, socket Docker o credenziali standard dell'host.

Codex e Codex Security usano container con rete Docker `internal`: l'unica
uscita passa dal sidecar Tinyproxy, che accetta HTTPS CONNECT sulla porta 443
solo per `api.openai.com`, `auth.openai.com`, `chatgpt.com`,
`chat.openai.com`, `platform.openai.com` e `cdn.openai.com`. La rete interna
non ha route diretta verso Internet. I task Cargo/Python/Lean con download
esplicito mantengono le proprie regole di rete separate.

L'autenticazione e' dedicata e non riusa `~/.codex` o credenziali host.
Eseguire una volta dal terminale ALE; l'helper crea il profilo `0700`, avvia un
container senza mount di progetto e instrada il device login attraverso la
stessa allowlist OpenAI:

```bash
bash sandbox/authenticate.sh codex device
bash sandbox/authenticate.sh security device
```

Per autenticare con API key o access token, usare `api-key` o `access-token`
al posto di `device`; il CLI legge il segreto da stdin, direttamente nel
terminale, mai in un prompt MCP o argomento shell. Le due directory sono
separate e private (permessi 0700; `auth.json` deve essere leggibile solo dal proprietario) e
montate read-only nei task. L'auth viene copiata in tmpfs effimero; lo stato
si controlla con `ale_dev_auth_status`. Al 2026-12-08 entrambi i profili
risultano `authenticated=true`; verificare comunque lo stato prima di avviare
un task.
Copilot continua a usare solo tool di lettura/modifica file. Codex esegue il
lavoro senza conferme usando il bypass solo dentro il container esterno, che
non ha accesso ai file host fuori dal
progetto e non ha rete diretta; i prompt non sono persistiti.

`ale_dev_security_scan` esegue Codex Security senza `--patch`, con limite di
costo $5 e risultati in `.ale-swarm/security-results`; esiti e log restano
recuperabili via MCP. Le azioni e gli esiti locali sono registrati in
`audit_log`, senza contenuti dei file o prompt. Lo sviluppo locale non usa
ZINGA; ZINGA resta nel percorso di comunicazione distribuita verso RAGNO.

## Deploy e verifiche executor

Il binario release e' installato nel runtime gia' referenziato dal profilo
`ale-swarm` di `tunnel-client`; launcher, profilo, database path e credenziali
del tunnel non sono stati sostituiti. Health, readiness e control-plane poll
sono risultati OK. Il binario precedente e il database hanno backup sotto
`~/.local/libexec/ale-swarm/lab-v1/` e
`~/.local/state/ale-swarm/backups/`; il backup SQLite ha passato
`PRAGMA integrity_check`.

Verifiche del 2026-12-07: `cargo fmt --all -- --check`,
`cargo clippy --all-targets -- -D warnings` e `cargo test --all-targets`
passano (49 test lib, 10 binari, 1 MCP stdio, 4 client ZINGA; un test remoto
esistente resta ignored). Il test MCP stdio sul release passa. Il container ha
compilato Rust e Lean/Lake, eseguito test Lean e avviato Python/venv.
Codex Security dry-run nel container passa; il proxy raggiunge OpenAI
(HTTP 401 senza login), blocca `example.com` e impedisce l'egress diretto.
Non sono state eseguite deleghe Codex o scansioni Security complete perche'
entrambi i profili auth risultano ancora false.

Non sono esposti shell generica, comandi host arbitrari, accesso fuori da
Einstein, credenziali, operazioni di sistema, endpoint HTTP o deploy.

I tool con effetto remoto sono `swarm_dispatch_ragno_simulation` e
`aaa_swarm_run_readonly_check`. Il primo accetta `job_id` e `description`;
il secondo seleziona uno specialista AAA da una allowlist di 20 ruoli, crea
il job e richiede a ZINGA un permit firmato prima del forced executor. Entrambi
restituiscono l'esito strutturato alla chat e non espongono shell arbitraria.
Il dispatcher RAGNO ricava l'agente dal job e
accetta soltanto ruoli nel catalogo statico del worker RAGNO; la destinazione
deve essere il nodo RAGNO specificato da `node_id` nella configurazione locale
e coincidere con l'associazione persistente dell'agente. Agenti non associati
o associati a un nodo diverso vengono rifiutati. Riserva atomicamente il job
assegnato e l'ID in SQLite prima del trasporto: duplicati e risultati incerti
non vengono ritentati. Un esito positivo richiede ID corrispondente,
`status=simulated` e `revocation=revoked`; ID/status/revoca e audit vengono
persistiti. Il job incerto resta `running` e la riserva impedisce un nuovo
invio.

Il dispatch e disabilitato per default.
SWARM_RAGNO_CONFIG indica un JSON locale con enabled,
node_id, host, port, user, identity_file e known_hosts.
SSH invoca soltanto ragno-swarm-worker senza argomenti.
RAGNO gestisce autonomamente il collegamento a ZINGA.

## Proposte e decisioni locali

`swarm_submit_proposal` registra una proposta come dati, con `content`:
`agent_id`, `project_id`, `involved_agents`, `objective`, `motivation`,
`risks`, `paths` e `actions`. Gli agenti devono essere registrati nello
`swarm_list_proposals` e `swarm_get_proposal` restituiscono l'ultima
revisione, ID e impronta SHA256. Per una revisione inviare un nuovo
solo una proposta pending o con revisione richiesta puo essere rivista.

le righe non firmate gia presenti in `proposal_decisions` restano solo
storiche, e lo stato viene mostrato con prefisso `historical_`. Le nuove
decisioni passano dal modulo `presidency_auth`: `DecisionSigner` firma i
claim Ed25519 e `DecisionVerifier` verifica la firma prima di registrare.
la firma lega proposta, revisione, fingerprint SHA256, decisione, operatore,
motivazione, istante, scadenza e ambiente. Il verificatore riceve operatore,
ambiente e chiave pubblica fidata dalla configurazione esterna e richiede
corrispondenza esatta; nessuna chiave fidata viene letta dal database.
La decisione firmata e la riga audit sono scritte nella
stessa transazione. La migrazione crea solo la tabella additiva
`signed_proposal_decisions` e conserva le righe storiche. Una firma non valida,
scaduta, duplicata, di un operatore non fidato o di un agente coinvolto e'
rifiutata. Nessun endpoint MCP espone la registrazione delle decisioni.
Nessun dispatcher usa queste decisioni come esecuzione automatica.

## Correzioni al core

- I job richiedono agenti esistenti; i messaggi richiedono mittente e
  destinatario registrati e hanno ACK/fallimento validi solo dallo stato
  accodato.
- `swarm_send_message` risolve i nodi nei database MCP primario e Lab e
  persiste outbox/inbox nel relay ALE in una transazione. ID e ruoli restano
  nei database proprietari; ID duplicati tra registri sono rifiutati. Un
  `message_id` canonico opzionale consente retry idempotenti; ACK aggiorna
  inbox/outbox ed e' ripetibile. La ricezione continua a supportare i messaggi
  legacy locali.
- I risultati del dispatch Lab sono conservati come JSON limitato nel database
  del job e restituiti da `swarm_get_job_result`; questo migliora il trasporto,
  ma non attesta che il worker RAGNO sappia analizzare un progetto.
- Il worker versionato su `pc_ragno_swarm` resta esplicitamente simulato. Il
  controllo RAGNO autorizzato nel codice MCP e' limitato a `backend-project`
  / `hostname`; l'analisi progettuale reale non e' verificata.
- Le transizioni job restano condizionate allo stato precedente; i lock
  rifiutano TTL non positivi e rilascio da proprietari diversi o ripetuti.
- Una credenziale revocata/non esistente non puo essere revocata di nuovo;
  la rotazione resta atomica.
- Le query audit accettano solo limiti da 1 a 1000, evitando che un limite
  negativo SQLite venga interpretato come lettura senza limite.

## Verifiche locali

Comandi eseguiti il 2026-12-06:

| Comando | Esito |
|---|---|
| `cargo fmt --all -- --check` | Pass |
| `cargo test --all-targets` | Pass: 16 test (6 lib, 9 bin, 1 stdio end-to-end) |
| `cargo clippy --all-targets -- -D warnings` | Pass |
| `core/safety/ollama-guard`: `cargo test --all-targets` | Pass: 28 test (12 lib, 16 bin) |
| `cd core/mcp && ./.venv/bin/pytest server/ -q` | Pass: 11 test |
| Client MCP Python SDK v2 via stdio (Lia) | Pass: initialize, elenco tool e ciclo di vita job |
| Client HTTP MCP di osservabilita su loopback | Pass |

Il test stdio Rust verifica initialize, `tools/list`, registrazione nodi,
progetto/agente/job, messaggistica e ACK usando un database temporaneo. Il
test col client SDK verifica l'interoperabilita del protocollo reale.
Nessun servizio di sistema e stato modificato; nessun deploy o push e stato
eseguito.

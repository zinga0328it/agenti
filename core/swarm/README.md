# ALE Swarm

Core Rust per il registro dei nodi, i progetti, gli agenti, i job, i
messaggi, i lock, le credenziali e l'audit. SQLite e il solo storage; il
server MCP di Lia usa il trasporto standard stdio e non apre porte di rete.

## Associazione agente-nodo

Le associazioni sono persistite in `agent_node_bindings`, con chiavi esterne
verso agenti e nodi e un solo nodo associabile a ciascun agente. La creazione
dello schema aggiunge la tabella senza modificare i record esistenti; non viene
creata alcuna associazione automatica.

L'operatore locale associa esplicitamente un agente già registrato a un nodo:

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

Espone 19 tool a schema chiuso per registrare/elencare nodi e agenti,
creare/elencare progetti, creare e far avanzare job, e accodare/ricevere/
confermare messaggi tra nodi registrati. I ruoli dei nodi e i tipi messaggio
sono allowlist; le transizioni dei job sono verificate dal core Rust.
Messaggi e job sono record di coordinamento: creare o avviare un job non
esegue task. Non sono esposti shell, comandi arbitrari, accesso generico al
filesystem, credenziali, operazioni di sistema, endpoint HTTP o deploy.

Il solo tool con effetto remoto e `swarm_dispatch_ragno_simulation`, che
accetta `job_id` e `description`. Il dispatcher ricava l'agente dal job e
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
stesso progetto. Le identita dichiarate via MCP **non sono autenticate**.
`swarm_list_proposals` e `swarm_get_proposal` restituiscono l'ultima
revisione, ID e impronta SHA256. Per una revisione inviare un nuovo
`content` e `previous` con `id`, `revision` e `fingerprint` correnti;
solo una proposta pending o con revisione richiesta puo essere rivista.
Le versioni precedenti rimangono nel database.

Le decisioni non sono esposte via MCP. La CLI separata accetta soltanto
una decisione per la versione corrente, esattamente identificata da ID,
revisione e impronta. Approvazione e rifiuto non eseguono alcuna azione.
L'operatore deve esaminare la proposta e usare, ad esempio:

```text
swarm-proposals approve --db PATH --id ID --revision N --fingerprint SHA256 --operator LABEL --reason TEXT --expires 2027-01-01T00:00:00Z
swarm-proposals reject --db PATH --id ID --revision N --fingerprint SHA256 --operator LABEL --reason TEXT
swarm-proposals request-revision --db PATH --id ID --revision N --fingerprint SHA256 --operator LABEL --reason TEXT
```

Le decisioni e il relativo audit sono salvati atomicamente in
`proposal_decisions`; il termine e obbligatorio per l'approvazione. Dopo
la scadenza, le letture riportano `expired` senza modificare lo storico.
Decisioni ripetute, scadute o riferite a una versione diversa sono rifiutate.
La migrazione delle tabelle e additiva e non altera i record precedenti.

**Confine di fiducia:** questa CLI non autentica un operatore umano;
`--operator` e soltanto un'etichetta dichiarata. SQLite non separa i permessi
di scrittura per tabella: chi puo scrivere direttamente il database puo
anche falsificare le decisioni o eseguire la CLI. Impedire autoapprovazioni
fuori dall'API MCP richiede un confine OS/servizio autenticato separato,
non ancora implementato. Non trattare questi record come autorizzazioni
operative, ne esporre filesystem o CLI agli agenti. Non inserire segreti o
dati riservati nelle proposte. Nessun dispatcher usa queste decisioni.

## Correzioni al core

- I job richiedono agenti esistenti; i messaggi richiedono mittente e
  destinatario registrati e hanno ACK/fallimento validi solo dallo stato
  accodato.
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

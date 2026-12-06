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

Le decisioni non sono esposte via MCP. La vecchia CLI non registra decisioni:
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

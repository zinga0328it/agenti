# Stato ALE swarm

## Completato: dispatch simulazioni RAGNO (2026-12-06)

- Ramo `pc_ale_swarm`; lette governance, memoria ALE e README worker da
  `origin/pc_ragno_swarm`.
- Implementato `swarm_dispatch_ragno_simulation` con input `job_id` e
  `description`; ruolo agent ricavato dal job e limitato al catalogo statico
  RAGNO, destinazione letta dal registro e ammessa solo se esiste un unico
  nodo RAGNO. In assenza di una relazione agent→nodo nello schema precedente,
  non e stata introdotta una nuova assegnazione mutabile.
- Protocollo JSON del worker con verifica ID, `simulated` e `revoked`;
  prenotazione atomica job+dedup SQLite e audit per riserva, risultato e
  duplicato. Timeout/risposta malformata/esito incerto sono persistiti senza
  retry. SSH usa comando worker fisso, IPv6 Yggdrasil, `known_hosts`
  dedicato, strict host-key checking e solo algoritmo Ed25519; config locale
  esterna abilitata soltanto con `SWARM_RAGNO_CONFIG`.
- `cargo fmt --manifest-path core/swarm/Cargo.toml -- --check`: pass.
- `cargo test --manifest-path core/swarm/Cargo.toml --all-targets`: pass,
  30 test totali (16 lib, 9 bin, 1 MCP stdio, 4 client ZINGA); il dispatch
  usa solo trasporto simulato, inclusi dedup dopo riapertura DB e concorrenza.
- `cargo clippy --manifest-path core/swarm/Cargo.toml --all-targets -- -D
  warnings`: pass.
- Nessun contatto SSH reale a RAGNO, nessuna lettura di chiavi/segreti,
  modifica di servizi/SSH/firewall, deploy, commit o push.

- Incarico 2026-12-06 sul ramo `pc_ale_swarm`, base `39bc6e1`; broker
  esaminato con `git show` a `dedb76c`. Modifiche locali non committate.
- Client Rust separato con SSH Ed25519 e pinning host, firme applicative,
  credenziali a scadenza, rotazione, revoca propria proposta, nonce,
  timeout e comportamento fail-closed. Protocollo e limiti in ARCHITETTURA.
- Test simulati in `core/swarm/tests/zinga_client.rs`; inoltre una copia
  isolata del broker pubblicato e un adattatore temporaneo hanno verificato
  autenticazione, richiesta firmata e revoca senza collegamenti reali.
- Con `CARGO_TARGET_DIR` separato per ciascun progetto: swarm `cargo test
  --all-targets` 21 test e `cargo test --doc` superati; `cargo clippy
  --all-targets -- -D warnings` e `cargo fmt --all -- --check` superati.
  Broker copiato: 7 test e Clippy libreria/test superati.
  Ollama-guard: 28 test e doc test superati; Clippy con `-D warnings`
  fallisce sul preesistente `src/status.rs:244`, lint `io_other_error`
  con Rust 1.98. Test Python MCP server: 11 superati.
- Il broker pubblicato non contiene trasporto o adattatore remoto: il
  protocollo wire e una proposta non ancora concordata/implementata su
  ZINGA. Nessuna prova SSH reale; il client non e collegato ai gate MCP,
  mentre il vecchio provider locale resta uno stub non affidabile per
  autorizzazione. Servono integrazione, revisione e collaudo descritti in
  ARCHITETTURA prima dell'uso.
- Nessun intervento su SSH, firewall, systemd o binario MCP attivo; nessun
  deploy, merge o push. Il file `AGENTS.md` era gia modificato ed e stato
  lasciato invariato. Pubblicazione e coordinamento con ZINGA restano
  esterni al perimetro di questo incarico.

## Collaudo reale 06/12/2026
- Trasporto SSH su Yggdrasil verificato.
- Autenticazione Ed25519 riuscita.
- Firma e revoca verificate.
- Timeout risolto chiudendo stdin.
- Test reale superato in 16.82 secondi.
- Protezioni anti-flood ancora da implementare.
- Nessuna integrazione nel MCP di produzione.

## LabPermit AAA ricostruito e verificato (2026-12-08)

- Il sorgente originale ZINGA LabPermit non e stato trovato in branch, tag,
  commit, worktree o backup locali; esiste solo nel binario live.
- Aggiunto al client ALE `AaaLabPermit`: scope separato da RAGNO, destinazione
  `aaa`, specialist/operation allowlist, SHA256 payload, scadenza 90 secondi,
  firma ZINGA verificabile e risposta fail-closed.
- Ramo `pc_ale_swarm`; cargo fmt/clippy passano per il crate swarm.
- Nessun deploy o sostituzione del binario live ZINGA; nessun permesso reale
  viene dichiarato emesso fino al primo incarico autorizzato.

## Collaudo integrato 06/12/2026
- MCP locale, ALE, RAGNO e ZINGA: PASS.
- Comando SSH fisso senza argomenti.
- Autenticazione e revoca reale: PASS.
- Deduplicazione persistente: PASS.
- 30 test automatici superati.
- Nessun agente reale avviato.
- Connettore Lia ancora da aggiornare.

## Richiesta a Lia: MCP uniforme per tutti i PC (2026-12-08)

### Messaggio per Lia / ChatGPT

Progetta e revisiona un connettore MCP uniforme per ALE, AAA, RAGNO e ZINGA.
L'obiettivo e' aggiungere un nuovo PC allo sciame con una procedura ripetibile
di registrazione, identita'/trust, capability, executor e test, senza dover
inventare un adapter manuale diverso ogni volta. Il contratto MCP verso ChatGPT
deve essere coerente per tutti i nodi: capability elencate, job firmato dove
richiesto, risultato strutturato restituito alla stessa chat, errori e stato
del nodo espliciti.

Evidenze verificate l'8 dicembre 2026:

- Il MCP ALE configurato per ChatGPT usa `aaa-swarm.sqlite`: il registry
  principale elenca ALE e AAA, non RAGNO.
- Il DB separato `swarm-lab.db`, interrogato tramite server MCP stdio, contiene
  `RAGNO-89de322e-a631-411d-9d92-7fe033026c43`, progetto `ALE-SWARM - LAB` e
  15 agenti associati. Questo prova i record/binding, non i processi correnti
  del PC.
- `swarm_dispatch_ragno_lab` nel registry MCP principale rifiuta il job prima
  dell'SSH: il DB principale non ha job/binding RAGNO e manca `SWARM_LAB_SCOPE`.
- Il test live `lab_signed_roundtrip` e' stato eseguito: ZINGA restituisce
  `Rejected` mentre ALE richiede `LabPermit`, prima che il trasporto raggiunga
  RAGNO. Il wire server installato `zinga-identity-v1` supporta il permit AAA,
  ma non il tipo LabPermit richiesto dal client RAGNO.
- Il worker disponibile nel branch `pc_ragno_swarm` e' esplicitamente
  simulato: il catalogo `inventory.rs` elenca 15 ruoli ma dichiara di non
  verificare filesystem o processi live. Per policy, simulation worker, mock
  o dry-run non sono test validi di PC/connettori e non vanno eseguiti come
  sostituti del percorso reale.
- Il percorso MCP ALE→ZINGA→executor AAA e' invece stato eseguito live con
  `aaa-python`: permit autorizzato, rotazione credenziale e risultato
  `Python 3.14.4`, `exit_code=0`, `mutates_production=false` restituito alla
  chat.

Richieste di analisi per Lia:

1. Proponi un'unica architettura MCP multi-nodo con un registro condiviso e
   adapter/capability per nodo, senza confondere le trust anchor o i DB
   separati di AAA, RAGNO e ZINGA.
2. Indica il contratto ZINGA necessario per uniformare AAA e RAGNO: destinatario,
   scope, formato permit, rotazione, replay, revoca, timeout e restituzione
   del risultato; specifica come mantenere distinti i permessi di ciascun PC.
3. Definisci il bootstrap idempotente per aggiungere un nuovo PC da un manifest
   dichiarativo (identita', host-key pinning, node ID, capability, executor e
   policy), senza shell arbitraria e senza registrazioni parziali.
4. Proponi una migrazione dal DB MCP principale e `swarm-lab.db` separati verso
   un registry con visibilita' controllata, preservando record e audit.
5. Elenca i test live read-only necessari e i criteri di successo. Se un
   endpoint reale non e' disponibile, marcare la verifica `NON VERIFICATA`;
   non sostituirla con simulazioni.

Vincoli: nessuna shell remota generica; nessuna simulazione usata come test;
nessuna approvazione automatica delle proposte; nessuna modifica a firewall,
Docker, Yggdrasil, PostgreSQL o servizi di produzione senza approvazione
esplicita. Il rapporto puo' essere pubblicato sul branch ALE per revisione;
nessun merge o deploy automatico.

# Stato dello sciame AAA

## 2026-12-08

- Branch dedicato: `pc_aaa_swarm`, basato sullo stato ALE verificato; main non
  modificato.
- Ruolo `AAA` presente nel registro MCP ALE e testato con SQLite in-memory.
- Aggiunto catalogo con otto competenze e tool MCP di pianificazione
  read-only. Il piano non viene eseguito: crea solo una riga di audit e non
  crea job o connessioni verso AAA.
- Accesso SSH amministrativo key-only ad AAA verificato: `hostname` ha
  restituito `aaa-aaa` e `id -un` ha restituito `aaa`. Host key, porta e
  known_hosts dedicato sono stati forniti al client come impostazioni
  esclusive; nessuna modifica live è stata effettuata.
- Accesso SSH diretto via Yggdrasil rifiutato sulla porta documentata; nessun
  tentativo su porte alternative, nessun bypass.
- Inventario osservato: Ubuntu 26.04, 8 thread CPU, circa 12 GiB RAM; Yggdrasil
  e servizi applicativi attivi. PostgreSQL 17: tre cluster online, cluster
  `main` down; nessun restart, query dati, backup o modifica eseguiti.
- API Dipendenti: Python 3.14.4, Flask 3.1.3; i moduli top-level esaminati
  usano `sqlite3.connect`. La relazione dei cluster PostgreSQL con il
  gestionale richiede ulteriore verifica in ambiente autorizzato.
- Codex CLI 0.151.0 presente; Codex Security non trovato sul nodo.
- Non letti file di configurazione o dati DB. Non usati privilegi root.
- Test mirati del catalogo/planner MCP passati. Nessun test SSH/Yggdrasil,
  task remoto o test su DB produzione è stato eseguito.

## Blocchi e prossime azioni

1. Richiedere un endpoint SSH AAA raggiungibile via Yggdrasil e relativo
   host-key pinning; fino ad allora nessun dispatch remoto.
2. Verificare con il responsabile la mappa API-database e il ruolo dei cluster
   PostgreSQL, senza leggere righe e senza avviare il cluster `main`.
3. Creare un ambiente di collaudo separato con backup/restore provati e dati
   sintetici prima di test applicativi.
4. Provisionare l'identità `node:aaa` su ZINGA solo dopo approvazione,
   generazione della chiave privata sul nodo AAA e consegna fuori banda della
   chiave pubblica all'amministratore ZINGA.
5. Attivare executor/task assignment solo dopo test autenticazione, audit,
   messaggistica e verifica risultati su un incarico innocuo read-only.

Nessun servizio è stato riavviato, nessun dato di produzione modificato e
nessuna credenziale o informazione di accesso è inclusa in questo report.

### Identita dedicate AAA generate il 2026-12-08

- `id_ed25519_aaa_zinga` e stata generata sul nodo AAA con permessi `0600`;
  solo la chiave pubblica e stata consegnata fuori dal repository per il
  registro amministrativo ZINGA.
- `aaa.pem` e stata generata sul nodo AAA con permessi `0600` come identita
  applicativa Ed25519 `node:aaa`; la chiave privata non lascia AAA.
- Il known_hosts dedicato ZINGA e stato installato nella home `aaa` con
  permessi `0600`.
- Le identita sono indipendenti: una chiave SSH amministrativa non sostituisce
  la chiave SSH applicativa, e questa non sostituisce `aaa.pem`.

### Collaudo live ALE → AAA

- L'account applicativo `aaa-swarm-executor` e stato creato con shell
  non-interattiva, chiave SSH ALE dedicata, vincolo IPv6, restrict e forced
  command `/usr/local/libexec/aaa-swarm-execute`.
- Verificato `Accepted publickey` da ALE verso AAA; nessun shell interattivo
  e stato esposto dal canale applicativo.
- Check reale `python`: Python 3.14.4, exit 0, `mutates_production=false`.
- Check reale `postgresql`: pg_lsclusters ha riportato quattro cluster; nessuna
  query SQL, dump, migrazione o modifica; cluster main resta down.
- Payload arbitrario con chiavi `check/shell` e stato rifiutato
  `invalid_payload`.
- Audit live in `/var/log/aaa-swarm/executor.jsonl`, con timestamp, check,
  SHA256 del payload, exit code e flag read-only; nessun payload o stdout.

### Risoluzione SSH applicativo AAA → ZINGA

- Causa esatta preauth: `authorized_keys` era owner `root:zinga-identity`,
  mode `600`; `sshd` lo tentava di aprire dopo il drop dei privilegi e riceveva
  `Permission denied`.
- Correzione: owner `zinga-identity:zinga-identity`, mode `600`, backup creato,
  righe ALE/RAGNO/AAA e forced command invariati.
- Verificato SSH reale AAA→ZINGA: la chiave applicativa ha fingerprint
  `SHA256:epKnIXCwz+w2v7dcAjcW+cv2MsdNfv+qs2TaEuNH9Dw`.
- `node:aaa` ha completato: challenge, firma `aaa.pem`, authenticate `issued`,
  authorize `authorized`, nonce duplicato `rejected`, revoke `revoked` e
  post-revoke `rejected`.
- Il drop-in SSH diagnostico e stato rimosso; `sshd -t` passa e log level e
  tornato INFO.

### LabPermit AAA sorgente e verifiche

- Implementato nel client AAA il tipo `AaaLabPermit` separato da RAGNO,
  con destinatario `aaa`, specialist/operation allowlist, payload SHA256,
  scadenza 90 secondi e verifica Ed25519 ZINGA.
- Verificatore anti-replay persistente SQLx: nonce consumato atomicamente
  con insert-or-ignore, sopravvive alla riapertura del database temporaneo.
- Test AAA: 54 test lib, 10 test binari e 4 ZINGA client passano; la suite
  include replay persistente e scope recipient/specialist.
- Il binario live ZINGA non e stato modificato o sostituito.

### Blocchi live precisi

- Autorizzazione sudo interattiva tentata il 2026-12-08 su AAA e ZINGA con
  sessione TTY singola e doppia; entrambi i server hanno risposto
  `PTY allocation request failed on channel 0`. Il prompt `sudo -v` non e stato
  raggiunto, quindi `sudo -l` non e stato eseguito e nessuna password e stata
  richiesta o salvata in chat, script o log.
- `sudo -n` e insufficiente per dimostrare assenza di sudo, ma la negazione
  del PTY impedisce qui la procedura interattiva autorizzata dal titolare.
- `aaa` e `zinga` non hanno esposto sudo batch; non e stato possibile creare
  account/forced command, modificare authorized_keys oppure registrare identita
  nel database broker live.
- Il sorgente ZINGA pubblicato nel ramo dedicato espone solo challenge,
  authenticate, authorize e revoke; non implementa `LabPermitIssued` e il
  permesso RAGNO dell'ALE client non e interoperto dal broker installato.
- L'esecuzione reale AAA-ZINGA resta non attestata finche' non vengono
  verificati challenge live, autenticazione `node:aaa`, autorizzazione,
  rotazione, revoca e un controllo read-only end-to-end.

### Accesso amministrativo ALE → ZINGA

Verificato il 2026-12-08 separatamente dal collegamento ad AAA: `hostname`
ha restituito `zinga` e `id -un` ha restituito `zinga`. Questo probe conferma
solo l'accesso amministrativo a ZINGA. Non attesta il protocollo applicativo,
né challenge, autenticazione, autorizzazione, rotazione, revoca o permessi
laboratorio di uno sciame.

## Collaudo specialisti read-only (8 dicembre 2026)

- Eseguito dal connector ChatGPT un check firmato per ciascuno dei 20
  specialisti: hardware, boot, services, network, yggdrasil, edge-network,
  identity, security, containers, postgresql, application, python,
  dipendenti-api, ftth, torciabook, backup, scheduling, observability, updates
  e peripherals. Tutti hanno restituito `runner_completed`, `exit_code=0` e
  `mutates_production=false`.
- Le due richieste inizialmente rifiutate durante un batch simultaneo sono
  riuscite singolarmente; nessun controllo ha modificato servizi o dati.
- Challenge/permit/replay/revoca restano coperti dai test ZINGA locali. Il
  connector ChatGPT elenca ALE e AAA ma non RAGNO, pur essendo RAGNO visibile
  nel server MCP ALE installato multi-DB.

## Verifiche operative aggiornate (8 dicembre 2026)

- I 20 specialisti AAA sono stati invocati individualmente tramite il connector
  ChatGPT e ZINGA; tutti hanno restituito `runner_completed`, `exit_code=0` e
  `mutates_production=false`. I check hardware, Python e PostgreSQL erano gia'
  stati verificati separatamente; gli altri 17 sono stati eseguiti senza
  ripetere quei tre. Due richieste iniziali in parallelo sono state limitate dal
  rate-limit e hanno superato il singolo retry sequenziale.
- I tool MCP registrano i risultati con job ID; i controlli servizi, rete,
  backup, timer, aggiornamenti e periferiche hanno restituito metadati read-only.
  Nessun servizio e' stato riavviato o modificato.
- Codex ALE e' autenticato e il test isolato read-only ha restituito
  `CODEX_READY`. Codex Security e' autenticato ma il task non e' partito:
  Bubblewrap non puo' creare user namespace nel container corrente. Nessuna
  policy kernel/AppArmor e' stata indebolita per aggirare il blocco.
- Il dispatcher MCP ALE aggiornato usa il DB ALE primario e `swarm-lab.db`
  secondario; il connector ChatGPT in questa sessione continua pero' a mostrare
  solo ALE e AAA, non RAGNO.
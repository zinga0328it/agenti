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

## Ripristino route ZINGA LabPermit (8 dicembre 2026)

- Verificato via SSH il signer originale ZINGA `/etc/zinga-identity/lab-permit.key`:
  32 byte, `root:zinga-identity`, mode `0640`. La fingerprint SHA-256 dei 32 byte
  pubblici derivati coincide con la trust key ALE `zinga_public.key`; il seed non
  e' stato esposto.
- Verificato il binario legacy `/usr/local/libexec/zinga-identity-lab-5efcdda`
  presente e invariato (SHA-256 `3d82186b862646c768d105213543410c5d5bee9a341de2aeab6c11dce61196ba`).
- Installato il router allowlistato `/usr/local/libexec/zinga-identity-router`
  (SHA-256 `1da3c9cdd3d5dac5c089eb438973e8cbc21ed14ea4fa4a7b57fdacdd96aa26ec`).
  La chiave SSH ALE originale (`SHA256:wF9W...zhg`) ora instrada LabPermit al
  binario legacy e gli altri wire operation al v1. Le righe AAA e RAGNO in
  `authorized_keys` sono rimaste invariate; backup remoto:
  `/var/lib/zinga-identity/.ssh/authorized_keys.backup-original-labpermit-20261208T123456Z`.
- Collaudo live ZINGA riuscito: challenge SSH con la chiave ALE originale;
  emissione LabPermit, verifica firma/TTL nel client ALE e revoca della
  credenziale. Collaudo AAA Python eseguito dopo la modifica: `Python 3.14.4`,
  `exit_code=0`, nessuna mutazione di produzione.
- `RAGNO /etc/ale-swarm/lab-zinga-public.key`: **NON VERIFICATO direttamente**.
  L'identita' SSH RAGNO disponibile e' vincolata a un comando forzato; l'accesso
  amministrativo alternativo non e' autorizzato. Il ramo RAGNO recuperato espone
  solo il worker simulato, quindi nessun job RAGNO e' stato inviato. La
  corrispondenza tra signer ZINGA e file pubblico remoto RAGNO e il check live
  hostname/system restano **NON COLLAUDATI**.
- Nessuna chiave e' stata rigenerata o pubblicata; durante il ripristino non sono
  stati riavviati servizi ZINGA, AAA o RAGNO. La route ZINGA e' ripristinata, ma
  l'E2E ALE→ZINGA→RAGNO non e' dichiarato completato.

## Dispatcher MCP e check RAGNO live (8 dicembre 2026)

- Il tunnel ChatGPT ALE ora avvia il binario aggiornato dal path
  `~/.local/libexec/ale-swarm/lab-v1/swarm`, con `aaa-swarm.sqlite` primario e
  `swarm-lab.db` secondario. Il worker di simulazione non e' configurato nel
  launcher. Il servizio tunnel utente e' stato riavviato.
- Il `tools/list` del server installato espone il dispatcher comune e
  `swarm_list_nodes` restituisce ALE, AAA e RAGNO. Il check RAGNO comune accetta
  solo `backend-project/hostname`, con payload fisso e scope/binding verificati.
- Eseguito un solo dispatch firmato sul forced command RAGNO, job
  `job-e430734c-bb4e-40eb-9ed4-aeae63a6efc3`: risultato `runner_completed`, stato
  persistito `done`. L'executor remoto ha restituito solo lo stato, non il valore
  hostname; il dato hostname specifico resta quindi **NON VERIFICABILE**.
- La discovery degli strumenti ChatGPT del connector restituisce ancora solo
  `node-ale` e `node-aaa`; il suo `swarm_create_job` non trova l'agent RAGNO,
  mentre il server tunnel installato vede tutti e tre i nodi. Il limite e' nella
  registrazione/discovery del connector ChatGPT, non nell'autorizzazione del
  forced command RAGNO. Nessun job e' stato ritentato; il job di preparazione
  inutilizzato e' stato marcato `failed`.
- Non sono stati creati agenti o rigenerate chiavi. Il file pubblico remoto
  RAGNO `/etc/ale-swarm/lab-zinga-public.key` resta non leggibile tramite
  l'identita' forzata disponibile; la sua corrispondenza col signer resta
  **NON VERIFICATA**. Solo il servizio tunnel utente e' stato riavviato.

## Verifica specialisti e blocchi di completamento (8 dicembre 2026)

- AAA: tutti i 20 specialisti sono stati invocati singolarmente via ChatGPT,
  con permit ZINGA; ciascuno ha restituito `runner_completed`, `exit_code=0` e
  `mutates_production=false`. Le prime tre verifiche hardware/Python/PostgreSQL
  erano gia' state superate in precedenza; i restanti 17 sono stati eseguiti
  senza ripetizioni. Due richieste inizialmente limitate in un batch concorrente
  sono riuscite al retry sequenziale.
- ALE: `agent-codex` e `agent-codex-security` risultano registrati e autenticati.
  Codex ha completato un probe isolato read-only (`CODEX_READY`). Codex Security
  e' fallito prima della scansione: Bubblewrap non puo' creare user namespace nel
  container. Non e' stata indebolita la policy kernel/AppArmor.
- RAGNO: un solo check firmato `backend-project/hostname` ha terminato
  `runner_completed`, ma il forced command non ha restituito stdout/hostname.
  I restanti 14 ruoli sono record/catalogo, non agenti operativi verificati.
  Il file pubblico RAGNO e la sua corrispondenza col signer ZINGA restano
  **NON VERIFICATI**.
- MCP: il binario tunnel installato espone 45 tool e legge separatamente i DB
  ALE/AAA e RAGNO. La tool discovery ChatGPT continua a riportare 36 tool e solo
  ALE/AAA; il job lifecycle per l'agent RAGNO fallisce dal connector, mentre il
  binario tunnel locale lo instrada correttamente. L'azione richiesta al
  titolare e' riconnettere/aggiornare il connector ALE-SWARM da
  ChatGPT > Settings > Connectors e verificare la nuova discovery.
- Onboarding: bootstrap AAA e route ZINGA dispongono di script idempotenti; un
  manifest unico e testato per aggiungere ogni PC non e' ancora disponibile.
- Branch pubblicati: ALE `a5205bb`, AAA `b97e258`, ZINGA `1f74a4e`. Il test
  Codex Security e il ritorno dei dati hostname RAGNO restano bloccati dalle
  autorizzazioni/runtime sopra indicati; non dichiarare completato l'E2E di
  tutti i 37 agenti.

## Correzione relay cross-database (2026-12-08, verificata localmente)

- Riprodotto `swarm_send_message` ALE→RAGNO: ALE e' nel DB primario, RAGNO e
  il job `backend-project` nel DB Lab; il broker legacy cercava entrambi i nodi
  nel DB primario e restituiva `RowNotFound` prima dell'inserimento.
- Aggiunto un relay inbox/outbox persistente nel DB ALE. La risoluzione dei
  nodi controlla entrambi i registry e rifiuta identita' duplicate; send,
  receive e ACK sono instradati, l'ACK e il retry con `message_id` sono
  idempotenti, e i messaggi legacy restano compatibili.
- I risultati Lab sono persistiti nel DB che possiede il job e restituiti
  completi da `swarm_get_job_result`; limite di trasporto 48 KiB e persistenza
  64 KiB.
- Verifica locale: test MCP stdio su due DB temporanei distinti; invio,
  retry, restart del server, ricezione, ACK ripetuto e recupero di un risultato
  strutturato passano. `cargo test --all-targets` (con
  `SWARM_AAA_LIVE_TEST` rimosso) passa: 59 test lib, 10 CLI, 1 MCP stdio e 4
  client ZINGA; 2 test Lab live restano ignored. Fmt, Clippy e build release
  passano. I test locali non attestano un executor RAGNO reale.
- Evidenze alla revisione iniziale: `origin/pc_ragno_swarm` dichiara il worker
  di simulazione; il job esistente era assegnato al progetto ALE-SWARM Lab, non
  a FiberSpider, e non aveva dispatch. Analisi FiberSpider **NON VERIFICATA**.
- Commit iniziali del relay `8f5f61f`, report `dac4f4c` e follow-up schema
  `f5c7376` pubblicati su `origin/pc_ale_swarm`.

## Follow-up deploy e migrazione DB Lab (2026-12-08)

- Fornito dall'operatore e autorizzato il percorso sorgente FiberSpider
  `/home/ragno/apps/photaxon`; nessun file del gestionale e' stato letto o
  modificato.
- Distribuito il centralino dal commit pubblicato in worktree pulita, backup
  `swarm.backup-cross-db-20261208T172022Z`; tunnel e server MCP ALE riavviati.
- Il primo `swarm_get_job_result` live ha rivelato che il DB Lab esistente non
  aveva `job_results`; il test precedente chiamava `init_schema()` e non
  riproduceva un DB legacy. `open_lab_db()` ora assicura la migrazione
  additiva; il test MCP elimina la tabella prima dell'avvio e verifica che
  venga ricreata e che il recupero funzioni.
- Distribuita la correzione `f5c7376` con backup
  `swarm.backup-lab-migration-20261208T172407Z`; hash release/installato
  coincidenti. Il tunnel e il processo MCP locale sono stati riavviati.
- `swarm_get_job_result` ora legge il DB Lab legacy. Check firmato
  `backend-project/hostname` e dispatch diagnostico del job FiberSpider hanno
  entrambi restituito `runner_completed`; il secondo ha portato il job a
  `done`, ma il payload restituito contiene solo lo status, senza findings o
  riferimenti a file/righe. Inbox ALE vuota; nessun risultato analitico
  completo e' arrivato a Lia.
- Il registry MCP restituisce ALE, AAA e RAGNO, non ALEX; nessuna capability
  MCP disponibile legge il frontend ALEX. La causa GPS e l'eventuale problema
  di acquisizione browser restano **NON VERIFICATI**.
- Nessun file, servizio o dato FiberSpider e' stato letto o modificato. Gate
  locali sul codice corretto: fmt, test all-targets con il test live AAA
  disattivato, Clippy e build release superati.

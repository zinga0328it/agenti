# Stato identity broker

- Accesso amministrativo ALE -> ZINGA verificato il 2026-12-08:
  `hostname` ha restituito `zinga` e `id -un` ha restituito `zinga`.
  L'esito usa l'accesso amministrativo esistente su porta 2323 con host key
  dedicata. Non attesta alcun handshake applicativo, challenge, firma Ed25519,
  credenziale temporanea, rotazione o revoca. Nessuna modifica live, chiave
  privata o database e stato toccato.

- Implementato `zinga-identity-revoke`: revoca locale tramite
  `Broker::revoke_identity`, senza rate limit wire e senza creare database
  inesistenti. Non espone operazioni amministrative via wire o MCP.
- Verificata la revoca di identita, credenziali e challenge durante il blocco
  globale su database temporaneo; `cargo fmt`, `cargo fmt --check`, `cargo
  test` e `cargo clippy --all-targets -- -D warnings` riusciti dalla cartella
  del broker. Nessuna identita reale revocata; nessun deploy, commit o push.
- Prossima azione: revisione indipendente prima di qualsiasi uso operativo;
  restano le dipendenze di protezione e autorizzazione descritte in
  ARCHITETTURA.md.
- Implementate protezioni anti-flood nel comando wire: limite globale
  persistente, limite per nodo dopo prova crittografica e anti-replay, blocco
  temporaneo, 16 slot tra processi e timeout I/O. SQLite ha limite di pagine,
  pulizia dei soli dati scaduti e audit limitato senza segreti; gli errori
  negano l'accesso. I dettagli e i limiti sono in ARCHITETTURA.md.
- Test di carico esclusivamente locali su processi e database temporanei,
  saturazione SQLite, identita falsificate, replay, persistenza, concorrenza,
  timeout e enrollment. Eseguiti `cargo fmt`, `cargo test`,
  `cargo clippy --all-targets -- -D warnings` e `cargo fmt --check`.
  Nessuna modifica a firewall, SSH o systemd; nessun deploy, commit o push.
- Rimangono necessari revisione indipendente, dimensionamento delle soglie,
  protezione/monitoraggio dello storage e collaudo del trasporto prima dell'uso
  operativo; i limiti non impediscono la saturazione a monte del comando SSH.
- Implementato `zinga-identity-enroll` per registrare localmente nodi e agenti
  con chiave pubblica Ed25519 grezza in esadecimale; valida gli input prima di
  aprire il database e usa `Broker::register` senza sovrascrivere identita
  esistenti o revocate. Il protocollo wire SSH rimane separato.
- Verificati con database temporanei input invalidi, registrazione, duplicati,
  revoca e concorrenza; `cargo test`, `cargo fmt --check` e
  `cargo clippy --all-targets -- -D warnings` riusciti. Nessuna chiave privata
  letta; nessun intervento sui servizi, deploy, commit o push.
- Ramo `pc_zinga_identity`; libreria Rust locale, credenziali e chiavi solo
  simulate nei test. Nessun commit, push, deploy o intervento sui servizi live.
- Implementati challenge e firme per nodi/agenti, credenziali di 12 ore,
  rotazione alla richiesta, revoca, deduplicazione transazionale, SQLite,
  audit senza segreti, interfaccia Rust per ALE e comando `zinga-identity-v1`
  conforme al wire protocol del commit `ed52fff`.
- Il comando valida schema e frame (128 KiB), richieste canoniche (32 KiB),
  identita, codifiche esadecimali, firme e durata challenge; rifiuta replay e
  non pubblica operazioni amministrative. La revoca presentata dal titolare
  consuma nonce e revoca credenziale (anche la sostituta in caso di rotazione)
  con un'unica transazione.
- Verifiche: `cargo fmt`, `cargo test` e `cargo clippy --all-targets -- -D warnings`
  dalla cartella del broker. Test su interoperabilita wire simulata, firme,
  scadenza, revoca atomica, persistenza, replay e concorrenza; nessun test di
  integrazione su infrastruttura reale.
- Dipendenze e limiti per un eventuale collegamento: bootstrap e canale
  autenticati, protezione del database e del clock, policy ALE, gestione
  retention e audit di sicurezza indipendente. Prossima azione: revisione
  dell'interfaccia con ALE e valutazione dei limiti descritti in ARCHITETTURA.
- Verifica AAA (2026-12-08): aggiunto un test isolato `node:aaa` con chiave
  Ed25519 effimera e SQLite temporaneo. Enrollment amministrativo,
  challenge/authentication, separazione `Node`/`Agent` a parita' di nome e
  revoca passano; nessuna chiave o identita' reale e' stata provisionata.
- Tentativo sudo interattivo 2026-12-08: la sessione SSH a ZINGA con TTY e
  stata rifiutata con `PTY allocation request failed on channel 0`. Non e stato
  possibile raggiungere `sudo -v` o eseguire `sudo -l`; nessuna password e stata
  richiesta in chat, salvata in file o inclusa nei log.
- Confronto 2026-12-08: l'account `zinga-identity` esiste, ma l'utente
  amministrativo `zinga` non dispone di sudo batch. Non sono stati ispezionati
  authorized_keys root, binario installato, database o unità live. Pertanto
  binario/hash e forced command effettivi restano un blocco da verificare con
  privilegi amministrativi autorizzati.
- Provisioning live ZINGA 2026-12-08: backup creato per database
  `/var/lib/zinga-identity/lab/broker.sqlite` e authorized_keys; registrata
  soltanto la chiave pubblica `node:aaa` nel database lab.
- Aggiunta una riga SSH AAA→ZINGA vincolata all'IPv6 Yggdrasil AAA e al forced
  command live `zinga-identity-v1`; non sono cambiate le righe ALE/RAGNO.
- Il binario live `/usr/local/libexec/zinga-identity-lab-5efcdda` (SHA256
  3d82186b862646c768d105213543410c5d5bee9a341de2aeab6c11dce61196ba)
  contiene le operazioni LabPermit. Il ramo sorgente pubblicato non contiene
  ancora il modulo LabPermit: non sostituire il binario live.
- Collaudo challenge: sia la chiave ALE esistente sia la chiave AAA vengono
  rifiutate in preauth. Il collegamento SSH applicativo ZINGA resta bloccato;
  l'account `zinga-identity` originale e stato restaurato dal backup shadow.
- Causa risolta 2026-12-08: `authorized_keys` era owner root con mode 600.
  Il processo sshd utente non poteva aprire `/var/lib/zinga-identity/.ssh/authorized_keys`
  dopo il drop dei privilegi. Correzione verificata:
  owner `zinga-identity:zinga-identity`, mode 600; backup creato; tre righe,
  vincoli `from`, restrict e forced command preservati.
- Fingerprint autorizzati verificati: ALE
  `SHA256:wF9Wekw9U61tuKlOln3rv7BLYbh0QQCDwyV72kMfzhg`, RAGNO
  `SHA256:vGBfdDwZZU8FOge43WDhMsa03KGvzcQZ9WQZ8l1o1zA`, AAA
  `SHA256:epKnIXCwz+w2v7dcAjcW+cv2MsdNfv+qs2TaEuNH9Dw`.
- Test reali completati: ALE authenticate `issued`, authorize `authorized`,
  replay `rejected`, revoke `revoked`; AAA challenge, authenticate `issued`,
  authorize `authorized`, replay `rejected`, revoke `revoked`, post-revoke
  `rejected`. Questi test provano SSH, challenge, firma, credenziale temporanea,
  replay e revoca; non provano ancora un permesso LabPermit AAA.
- Il binario LabPermit live contiene operazioni lab ma il relativo sorgente
  ZINGA non e presente nelle branch locali o nello storico cercato. Il client
  ALE LabPermit punta a RAGNO. Non e stato sostituito il binario live e non e
  stato dichiarato un permesso AAA fino a sorgente riproducibile e test di
  scope AAA specifico.
- Implementazione LabPermit AAA ricostruita nel sorgente ZINGA: modulo
  `aaa_lab_permit.rs`, metodo broker transazionale, tabella nonce persistente
  e variante wire `AaaLabPermitIssued`. Scope separato da RAGNO con chiave
  signing ZINGA caricata soltanto da env `ZINGA_AAA_PERMIT_SIGNING_KEY_HEX`.
- Test temporanei: 18 test lib ZINGA, 5 test wire, anti-flood, enrollment e
  revoke passano. Aggiunti test concorrenza duplicate nonce, destinatario,
  scadenza, payload alterato e replay.
- Nessun binario live sostituito. Il nuovo codice richiede una chiave signing
  ZINGA fuori Git e un deployment esplicito revisionato prima del collaudo live.
- Il sorgente pubblico di `pc_zinga_identity` implementa challenge,
  authenticate, authorize e revoke, ma nessuna operazione `LabPermit` o
  risposta `LabPermitIssued`. Il client ALE che usa il permesso RAGNO non trova
  questa interfaccia nel broker ZINGA pubblicato. Non sostituire il binario
  live con una versione incompatibile né inventare un secondo protocollo.
- `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` e
  `cargo test --all-targets` passano (26 test). Il timeout SQLite bounded e'
  stato portato a 2 secondi per tollerare gli avvii wire concorrenti;
  saturazione anti-flood e rate limit restano fail-closed e testati.
- Collaudo SSH ZINGA: il TCP Yggdrasil risponde, ma la chiave pubblica
  disponibile e' stata rifiutata. Nessun comando broker remoto e' stato
  eseguito; nessuna configurazione o database ZINGA e' stato modificato.
  Il broker installato non e' stato confrontato perche' manca un login SSH
  autorizzato; non e' stata usata la password presente nello script locale.
- Verifica AAA (2026-12-08): `node:aaa` e compatibile con il modello identita
  esistente. Un test isolato con chiave effimera e database temporaneo ha
  verificato enrollment locale, challenge/authentication, separazione da
  `agent:aaa` e revoca; nessuna chiave o identita reale e stata provisionata.
  L'accesso SSH al nodo AAA resta bloccato: l'alias configurato non e
  Yggdrasil e il target LAN indicato rifiuta la connessione. Non sono stati
  interrogati PostgreSQL o servizi live.

## Aggiornamento route e scope (8 dicembre 2026)

- Verificato il signer originale `/etc/zinga-identity/lab-permit.key`:
  32 byte, owner `root:zinga-identity`, mode `0640`. Il pubblico derivato
  coincide con la trust key ALE locale SHA-256 `cf3e6c4e…d57a7daf9`; il seed non
  e' stato esposto. Il binario legacy LabPermit e' rimasto invariato.
- Installato il router allowlistato `/usr/local/libexec/zinga-identity-router`
  con backup di `authorized_keys`; solo il forced command ALE originale e'
  stato instradato al router. AAA resta su v1 e RAGNO sul legacy forced command;
  fingerprint e righe AAA/RAGNO sono rimaste invariate.
- Collaudo live: challenge SSH ALE, emissione LabPermit dal signer originale,
  verifica firma/TTL nel client e revoca credenziale; RAGNO non e' stato
  contattato durante questo test. Il check AAA Python e' passato dopo il cambio.
- Il wire v1 installato ha hash identico al release locale testato; le 20 coppie
  specialist/operation sono allowlistate nel sorgente e i gate locali passano.
  Nessun binario ZINGA e' stato sostituito in questo aggiornamento.
- E' stato eseguito un singolo check RAGNO firmato `backend-project/hostname`
  tramite il forced command autorizzato; ZINGA ha emesso il permit e il job e'
  terminato `runner_completed`. L'executor non ha restituito il valore
  hostname. Il file pubblico `/etc/ale-swarm/lab-zinga-public.key` non e' stato
  letto: l'identita' RAGNO disponibile e' limitata al forced command.
- I 20 check AAA firmati via ZINGA sono stati eseguiti individualmente e hanno
  restituito `runner_completed` con `mutates_production=false`. Due richieste
  rifiutate durante un batch concorrente sono riuscite una volta ritentate in
  serie; nessuna chiave o scope e' stato cambiato.
- La discovery del connector ChatGPT continua a riportare solo ALE e AAA,
  mentre il server tunnel aggiornato restituisce anche RAGNO. Non e' stato
  trovato nel tunnel un comando di refresh tool catalog; resta necessaria la
  riconnessione/refresh del connector dalla UI ChatGPT o dal suo titolare.

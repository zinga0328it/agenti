# Stato identity broker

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

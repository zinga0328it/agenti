# Stato identity broker

- Ramo `pc_zinga_identity`; libreria Rust locale, credenziali e chiavi solo
  simulate nei test. Nessun commit, push, deploy o intervento sui servizi live.
- Implementati challenge e firme per nodi/agenti, credenziali di 12 ore,
  rotazione alla richiesta, revoca, deduplicazione transazionale, SQLite,
  audit senza segreti e interfaccia Rust per ALE.
- Verifiche: `cargo fmt`, `cargo test` e `cargo clippy --all-targets -- -D warnings`
  dalla cartella del broker. Test su firme, scadenza, revoca, persistenza,
  replay e concorrenza; nessun test di integrazione su infrastruttura reale.
- Dipendenze e limiti per un eventuale collegamento: bootstrap e canale
  autenticati, protezione del database e del clock, policy ALE, gestione
  retention e audit di sicurezza indipendente. Prossima azione: revisione
  dell'interfaccia con ALE e valutazione dei limiti descritti in ARCHITETTURA.

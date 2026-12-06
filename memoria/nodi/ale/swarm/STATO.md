# Stato ALE swarm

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

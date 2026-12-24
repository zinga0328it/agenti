# Connettore MCP approvazioni ALE

## Stato

Il nuovo tunnel dedicato e' attivo come servizio utente
`ale-swarm-approval-tunnel.service`; il tunnel precedente e il suo servizio
`ale-swarm-tunnel.service` sono rimasti attivi e invariati. L'ID tunnel non
viene riportato in questo rapporto.

Il nuovo server MCP gira come `ale_swarm`, usa un database separato e
`ALE_SWARM_ISOLATED_MODE=1`. `tools/list` espone soltanto:

- `ale_prepara_comando`: `command` (stringa, 1-8192 byte), `request_id`
  facoltativo (UUID). Accoda il comando; non lo esegue. La risposta include
  l'ID, lo stato, la scadenza e il comando di approvazione terminale.
- `ale_stato_comando`: `id` (UUID). Restituisce stato, scadenza ed exit code.

Una chiamata diretta a qualsiasi tool non consentito e' stata rifiutata. La
health API del nuovo tunnel e' risultata `ready`; anche quella del tunnel
precedente e' rimasta `ready`.

## Approvazione e script canonico

Per la coda comandi ALE, lo script canonico e' `/usr/local/bin/aprova.sh
ID_RICHIESTA`; richiede un terminale interattivo e passa dal helper root-owned.
Lo script `annunci-win/aprova.sh ID_BOZZA` e' invece specifico per la
pubblicazione di bozze editoriali e non approva richieste della coda ALE.

Comando SSH/Termux per il titolare:

```sh
ssh -t ale@HOST /usr/local/bin/aprova.sh ID_RICHIESTA
```

Il server remoto non espone un tool di approvazione.

## Verifiche eseguite

- `tunnel-client admin tunnels get`: l'ID dedicato esiste ed e' leggibile
  con la chiave runtime gia' configurata.
- `tunnel-client doctor`: configurazione del nuovo tunnel valida; health
  listener effimera, MCP command ed eseguibile validi.
- `tunnel-client health`: nuovo tunnel e tunnel precedente `healthz` e
  `readyz` passano.
- Server del nuovo tunnel avviato con l'account `ale_swarm`: lista tool
  limitata ai due tool sopra; tool non consentito rifiutato.
- Lettura di uno stato UUID inesistente arriva all'helper protetto e torna
  come errore MCP controllato, senza creare una richiesta.
- I test precedenti con dati sintetici hanno verificato ZINGA, inserimento,
  approvazione locale, esecuzione, audit, rifiuto al servizio e anti-replay.
- Test reale della CLI Copilot, solo su un progetto sintetico: file previsto
  creato con shell negata; sessione leggibile dopo il riavvio del processo MCP.
  La cartella temporanea e' stata rimossa.
- `cargo test` mirati, `cargo build --release`, `bash -n`, `sh -n`,
  `systemd-analyze verify` e `git diff --check` passano.

## Limiti

La discovery e una chiamata end-to-end dal client Lia verso il nuovo tunnel
non sono ancora state osservate nei log. Lia deve essere collegata al tunnel
dedicato e verificare la lista tool, poi una richiesta sintetica e il relativo
stato.

La coda autentica l'impronta del comando, non l'impronta del diff Copilot o
il progetto. Non fornisce un diff sanitizzato e non equivale
all'approvazione delle modifiche locali: l'operatore deve ispezionare il diff
separatamente prima di eseguire il comando. Nessun comando operativo reale,
pubblicazione editoriale o modifica di produzione e' stato eseguito.

Il canale `harpoon` e' riservato al `call_target` REST integrato; il connettore
MCP approvazioni usa un tunnel distinto, non `harpoon`.

## Rollback

Per fermare e disabilitare soltanto il nuovo connettore:

```sh
systemctl --user disable --now ale-swarm-approval-tunnel.service
```

Il tunnel principale non viene modificato da questo comando. Il binario,
il profilo, il database e il backup d'installazione sono conservati per
ispezione o ripristino.

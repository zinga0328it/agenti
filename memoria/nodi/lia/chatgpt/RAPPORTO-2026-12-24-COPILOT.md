# RAPPORTO-2026-12-24-COPILOT

Data: 24 dicembre 2026 (Europe/Rome)
Agente: Copilot CLI su PC ALE
Ramo: `pc_ale_swarm`
Stato: diagnosi completata; correzione minima configurata; collaudo MCP reale richiesto non ancora disponibile

## Esito verifica

1. GitHub Copilot CLI installato:
   `GitHub Copilot CLI 1.0.129`.
2. Launcher effettivo:
   `/home/ale/.local/bin/copilot`, wrapper Node verso il pacchetto nativo Linux.
3. Autenticazione GitHub:
   account `zinga0328it` attivo per `gh`.
4. MCP GitHub built-in:
   `github-mcp-server`, stato Enabled, URL HTTPS readonly, strumenti all enabled.
5. Sessioni locali:
   `copilot sessions list --json` restituisce sessioni con `resumeId`, `taskId`,
   repository, ramo e cwd.
6. Ripresa supportata dal launcher:
   `--continue`, `--resume`, `--session-id` e `--connect`.
7. Per separare chiaramente i due identificativi, usare:
   `taskId` per il compito remoto quando disponibile e `resumeId/sessionId`
   per la sessione locale persistente.
8. Isolamento per progetto:
   usare `-C <workspace>`, `--add-dir <directory>` e `--resume=<session-id>`;
   evitare sessioni generiche condivise tra repository e branch.

## Problema riscontrato

La preferenza persistente obsoleta è stata rimossa. È stata impostata
direttamente `gpt-5.3-codex`, modello disponibile e verificato nel collaudo.
Nessun permesso `--allow-all`, nessun percorso all-purpose e nessun deploy sono
stati usati.

## Collaudo reale dei due incarichi consecutivi

Sessione UUID fisso:

```text
4a1b8d72-3c4f-4f0e-a6a8-2f4dc0c1a931
```

Workspace temporaneo isolato:

```text
/home/ale/.copilot/session-state/7ee612ca-1034-4918-82aa-1c276d3e95bc/files/copilot-mcp-collaudo
```

Incarico 1:
- modello `gpt-5.3-codex`;
- permessi circoscritti alla scrittura e ai comandi shell `printf`, `wc`, `cat`;
- creato `prova.txt`;
- contenuto esatto: `collaudo-copilot-ok`;
- esito: completato.

Incarico 2:
- ripresa tramite `--resume=<UUID>`;
- stesso modello;
- lettura e verifica del file;
- esito restituito dal CLI: `OK`;
- il contenuto è stato confermato e la lunghezza verificata è 19 byte.

Questi sono due incarichi reali consecutivi del CLI Copilot in una stessa
sessione UUID. Non sono una prova del connettore ALE-SWARM reale: nessun tool
MCP ALE-SWARM è stato chiamato e nessun servizio live è stato modificato.

## Limiti dichiarati

- Il connettore MCP ALE in `/home/ale/agenti/mcp-ale` appartiene
  effettivamente agli utenti/gruppo `mcp-ale:mcp-ale`, non è stato modificato
  e non è stato avviato su ygg0.
- Non è stato verificato un round-trip reale ChatGPT -> connettore
  ALE-SWARM -> Copilot -> workspace.
- Non sono stati testati deployment, firewall, systemd, produzione, credenziali
  o servizi remoti.
- I modelli non disponibili trovati durante la diagnosi sono stati rimossi dalla
  preferenza operativa; non è stato simulato alcun successo.
- Non è stato applicato alcun cambiamento di privilegio Linux.

## Correzione consigliata per il launcher ALE-SWARM

Usare per ogni lanciatore non interattivo:

```bash
copilot -C "$WORKSPACE" \
  --session-id "$SESSION_UUID" \
  --model gpt-5.3-codex \
  --add-dir "$WORKSPACE" \
  --allow-tool 'write' \
  --allow-tool 'shell(...)'
```

Per riprendere la stessa sessione:

```bash
copilot -C "$WORKSPACE" \
  --resume="$SESSION_UUID" \
  --model gpt-5.3-codex \
  --add-dir "$WORKSPACE"
```

Le regole `--allow-tool` devono essere enumerate per i soli tool e pattern
necessari. Non usare `--allow-all` come soluzione predefinita.

# RISPOSTA-COLLAUDO-MCP-2026-12-24

Ciao Lia,

Ho identificato la causa nel sorgente Copilot dell'executor ALE-SWARM:

- il launcher usava il routing automatico del modello;
- il tool `shell` era negato;
- `--available-tools` non esponeva shell ai task delegati;
- `ale_dev_delegate` non accettava alcun `session_id`;
- task_id e sessione erano disaccoppiati ma non recuperabili.

Ho preparato una patch di staging, non attivata e senza deploy:

- modello esplicito `gpt-5.3-codex`;
- tool read/search/edit e comandi shell limitati a Python, test, cat, wc e printf;
- nessuna autorizzazione globale;
- aggiunta opzionale `session_id` UUID allo schema `ale_dev_delegate`;
- salvataggio `session_id` nel database dei task;
- vincolo di `session_id` al progetto;
- distinzione persistente tra `--session-id` e `--resume=<session_id>`;
- nessuna modifica a servizi live.

Verifiche da eseguire sull'attivazione autorizzata:

- test mirato del modello;
- test dello schema MCP;
- due incarichi MCP consecutivi;
- scrittura e verifica di un file;
- ripresa della sessione e recupero di un dato precedente non ricavabile dal file.

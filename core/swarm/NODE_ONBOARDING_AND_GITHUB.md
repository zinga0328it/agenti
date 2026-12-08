# Onboarding PC, test e GitHub

Aggiornato: 2026-12-08. Questa guida e' il punto unico per aggiungere un nodo
allo swarm senza mescolare identita, executor o responsabilita.

## Topologia attuale

- **ALE** ospita il server MCP stdio e coordina i job; `.vscode/mcp.json` lo
  avvia localmente e il suo DB e' `~/.local/state/ale-swarm/aaa-swarm.sqlite`.
- **AAA** ha 20 specialisti read-only, bootstrap systemd idempotente e socket
  Unix MCP. I check remoti passano da permit ZINGA e forced executor.
 **RAGNO** ha un DB Lab separato `~/.local/state/ale-swarm/swarm-lab.db` con
   nodo `RAGNO-89de322e-a631-411d-9d92-7fe033026c43`, progetto
   `ALE-SWARM - LAB` e 15 record agente tutti associati al nodo. Questi sono
   record/job storici, non prova dei processi o servizi attivi sul PC.
   `inventory.rs` e' solo allowlist; il worker RAGNO nel branch e' simulato e
   non accetta shell generica. Il DB MCP principale configurato per ChatGPT
   (`aaa-swarm.sqlite`) non contiene RAGNO.
- **ZINGA** autentica ALE, firma i permit AAA e ruota credenziali secondo il
  protocollo. Le chiavi e gli store ZINGA non vanno copiati sugli altri nodi.
- **Codex** e **Codex Security** sono agenti ALE separati (`agent-codex` e
  `agent-codex-security`), eseguiti nei container isolati ALE, non su AAA.
  Security produce findings e non applica patch.

Gli esiti di Codex e dei check AAA tornano alla chat come risultati strutturati
o task persistenti. Le proposte di riunione restano `pending`: l'approvazione
e' umana e non esiste un tool MCP per auto-approvare.

## Rapporto di verifica

Verifiche del 2026-12-08:

| Area | Verifica | Esito |
|---|---|---|
| ALE/MCP | `cargo test --all-targets`, Clippy con `-D warnings` | Pass: 57 test lib, 10 bin, 1 MCP stdio, 4 client ZINGA; i test live Lab restano opt-in |
| AAA | `cargo test --all-targets`; test MCP stdio | Pass: 59 test lib, 11 bin e MCP stdio |
| Registry MCP unificato | `swarm_list_nodes` / `swarm_list_projects` sul binario tunnel | Il server ALE installato legge `aaa-swarm.sqlite` e `swarm-lab.db` separati e restituisce ALE, AAA e RAGNO. La discovery ChatGPT attuale mostra ancora solo ALE e AAA |
| DB Lab RAGNO via MCP stdio | `swarm_list_nodes`, `swarm_list_projects`, `swarm_list_agents`, `swarm_list_jobs` | Nodo RAGNO + progetto Lab; 15 record/binding; 5 job `done`, inclusi 2 `runner_completed`. Il job prima `assigned` e' stato visto poi `done` con audit di simulazione |
| Inventario PC RAGNO | MCP read-only live | **NON DISPONIBILE:** nessun tool legge servizi/processi/filesystem del PC; i 15 record non provano che i processi siano attivi |
| ALE→ZINGA LabPermit | Test live `live_zinga_issues_original_ragno_lab_permit` | Pass: il signer originale ha emesso un permit verificato da ALE; credenziale revocata |
| ALE→ZINGA→forced command RAGNO | `swarm_run_readonly_check` con `backend-project/hostname` | Pass: job firmato completato una volta, stato `runner_completed`; il forced command non ha restituito il valore hostname |
| ZINGA | `cargo test --all-targets`; permit AAA live dopo allineamento forced command ALE | Pass: permit autorizzato e firmato, rotazione attiva; executor AAA raggiunto tramite chiave dedicata |
| AAA executor | `aaa_swarm_run_readonly_check` con `aaa-python` | Pass: `Python 3.14.4`, exit code 0, `mutates_production=false` |
| Codex | `ale_dev_auth_status` | `authenticated=true`; nessun task Codex avviato durante questa verifica |
| Codex Security | `ale_dev_auth_status` | `authenticated=true`; nessuna scansione completa avviata durante questa verifica |

Il dispatcher ALE contiene staticamente questi ruoli RAGNO:
`apache2`, `backend-project`, `bash`, `fail2ban`, `falco`, `html-frontend`,
`nftables`, `nftables-cli`, `orchestratore-etc`, `orchestratore-home`,
`orchestratore-var`, `servicess-orchestrator`, `static-deploy`, `tor`,
`yggdrasil`. Questa lista e' un'allowlist, non prova che gli agenti o i servizi
siano installati o attivi sul PC RAGNO.

Il tool MCP di esecuzione AAA e' `aaa_swarm_run_readonly_check`; il catalogo
espone 20 specialisti. Il one-call e' stato provato live con Python; gli altri
19 check hanno allowlist e test statici, ma non sono stati eseguiti uno per uno
sul nodo. Un dispatch read-only firmato RAGNO e' stato completato con stato
`runner_completed`; non equivale a un inventario live e non ha restituito il
valore hostname. Il server MCP tunnel installato vede tre nodi, ma la discovery
ChatGPT `swarm_list_nodes` e il tool `swarm_create_job` non vedono ancora il DB
Lab secondario. Il simulatore e' escluso dalle verifiche live.

## Relay MCP cross-database (2026-12-08)

Il registry e i job restano nei rispettivi database. Il relay ALE valida in
quale database e' registrato ciascun nodo, rifiuta ID ambigui e scrive inbox e
outbox persistenti nel DB primario in una singola transazione. `receive` legge
per il nodo destinatario; `ack` aggiorna entrambe le code e accetta retry. Il
test MCP stdio usa due database temporanei distinti e verifica invio,
duplicazione idempotente, restart del server, ricezione e ACK ripetuto. E' un
test locale del centralino, non un test live di un agente RAGNO.

I risultati JSON del dispatch Lab vengono conservati nel DB proprietario del
job e sono leggibili tramite `swarm_get_job_result`. Il report remoto e'
limitato a 48 KiB. Al 2026-12-08 il codice RAGNO versionato su
`pc_ragno_swarm` dichiara il worker `ragno-swarm-worker` esclusivamente
simulato; il solo adapter read-only non simulato nel dispatcher ALE e' il
check `backend-project/hostname`. Il progetto del job corrente e' il progetto
Lab ALE-SWARM, non un checkout FiberSpider; non e' stata avviata un'analisi
FiberSpider e la capacita progettuale RAGNO resta **NON VERIFICATA**.

## Aggiungere un PC

1. **Scegliere ruolo e confini.** Registrare il PC come ALE, AAA, RAGNO,
   ZINGA o LIA. Un ruolo di registro non prova raggiungibilita' o identita'.
2. **Creare identita separate.** Usare chiavi SSH e identita' applicative
   distinte per ciascun trust domain. Verificare fuori banda la chiave host e
   salvarla nel `known_hosts` dedicato del ruolo. Non copiare chiavi private,
   credenziali, DB o profili Codex tra PC.
3. **Usare forced command.** Per il trasporto remoto autorizzare solo
   l'executor previsto; niente shell SSH, forwarding o comandi arbitrari.
   Proteggere file, DB nonce e audit con l'account di servizio del nodo.
4. **Registrare ID stabili e binding espliciti.** Usare un ID deterministico
   per agente; bootstrap e binding devono essere idempotenti. Non associare
   automaticamente un agente a un nodo basandosi sul nome dichiarato.
5. **Allineare tutte le allowlist quando si aggiunge uno specialista.** Per
   AAA aggiornare insieme:
   - `core/swarm/src/aaa_swarm.rs`: catalogo e comando read-only fisso;
   - `core/swarm/src/aaa_lab_dispatch.rs`: ID agente/operazione e scope;
   - `core/swarm/src/zinga/aaa_lab_permit.rs` e
     `core/identity-broker/src/aaa_lab_permit.rs`: firma e verifica ZINGA;
   - `core/swarm/deploy/aaa-swarm-execute.py`: mapping a eseguibile e argv
     fissi sul nodo.
6. **Aggiungere test prima del deploy.** Verificare ID unici, mapping esatto
   agente-operazione, payload canonico, firma, scadenza, replay, rifiuto di
   scope sconosciuti e output MCP strutturato. Per RAGNO aggiornare il catalogo
   worker e provare solo un endpoint reale non mutativo; se manca, dichiarare
   `NON VERIFICATO` e non sostituirlo con una simulazione.
7. **Abilitare al boot.** Installare runtime e unit systemd con backup
   verificato; controllare `systemctl is-enabled` e `is-active`. MCP locale
   resta stdio/socket Unix: non aprire porte TCP per comodita'.
8. **Verificare il percorso end-to-end con un check innocuo.** Confermare
   challenge/auth ZINGA, permit, executor, risultato di ritorno alla chat e
   audit senza segreti. Fare un solo test live per check necessario: ZINGA ha
   rate limit e i nonce non sono riutilizzabili.
9. **Scrivere il rapporto.** Indicare ruoli, ID, host key fingerprint,
   versioni, branch/commit, comandi di test, esiti live, backup, rollback e
   limiti non verificati. Non includere chiavi, token, contenuti `.env` o
   payload sensibili.

## Flusso GitHub

Il repository condiviso e' `zinga0328it/agenti`, con `main` come base. Le
worktree attuali usano `pc_ale_swarm`, `pc_aaa_swarm` e `pc_zinga_identity`;
controllare sempre lo stato prima di cambiare branch.

Snapshot GitHub del 2026-12-08: una PR aperta (`#2`, chiarimenti ai confini
di autonomia in `AGENTS.md`), zero issue aperte. Non sono state create PR o
issue durante questa sessione; i tre branch `pc_*` hanno diff locali non
committati.

1. Iniziare con `git status --short --branch`, `git worktree list` e
   `git fetch origin`. Non sovrascrivere o ripulire worktree sporche.
2. Creare un worktree pulito per una nuova integrazione, ad esempio:

   ```bash
   git worktree add ../pc_nuovo_swarm -b pc_nuovo_swarm origin/main
   ```

3. Tenere in una singola PR le modifiche coordinate di catalogo, dispatch,
   permit, executor, bootstrap, test e documentazione; evitare PR che aggiornano
   una sola allowlist lasciando le altre incoerenti.
4. Prima dello staging eseguire `git diff --check`, i test di tutti i crate
   toccati e un controllo dei file aggiunti. Non aggiungere `target/`, DB
   SQLite, `.env`, `*.pem`, chiavi private, token, profili auth o file runtime.
5. Aggiungere solo percorsi espliciti con `git add <file>`, rileggere
   `git diff --cached`, poi creare un commit descrittivo. Non usare force-push.
6. Pubblicare il branch e aprire una PR verso `main` includendo il rapporto di
   test. Non fare merge, deploy o rotazione chiavi senza approvazione esplicita.

Comandi di verifica standard:

```bash
# ALE
cargo fmt -- --check
cargo test --all-targets
cargo clippy --all-targets -- -D warnings

# AAA e ZINGA: eseguire dentro i rispettivi crate
cargo fmt -- --check
cargo test --all-targets
```

Le suite complete non sostituiscono il test live: il report deve separare
sempre risultati simulati, test unitari e verifiche su PC reali.
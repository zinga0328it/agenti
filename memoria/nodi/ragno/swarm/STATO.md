# Stato RAGNO swarm

- Incarico del 2026-12-06 sul ramo `pc_ragno_swarm`: adattatore Rust,
  inventario dei 15 agenti, incarichi simulati e autenticazione ZINGA.
- Letti `AGENTS.md`, `README.md` e `memoria/ARCHITETTURA.md`; consultata
  parte della documentazione e del codice di `origin/pc_ale_swarm`.
- Blocco: l'ispezione dell'inventario locale e il completamento dello studio
  del ramo sono stati negati. Non e possibile attestare i 15 agenti o
  completare l'integrazione senza tali verifiche.
- Nessun adattatore implementato; test, fmt e clippy non eseguiti.
  Prossima azione: ottenere l'accesso alle verifiche negate, completare lo
  studio e sviluppare l'adattatore.
- La verifica privilegiata di Yggdrasil e stata negata. Nessun segreto letto,
  nessun servizio o agente modificato, nessun deploy, commit o push.

## Verifica successiva dell'operatore
- Adattatore Rust implementato.
- Cinque test superati.
- Cargo fmt e Clippy superati.
- Incarichi e autenticazione simulati.
- Nessun deploy o modifica ai servizi.
- Prossimo passo: revisione del codice,
  pubblicazione e collegamento a ZINGA.
- Inventario verificato: 15 nomi su 15 corrispondenti.

## Collaudo reale 06/12/2026
- Autenticazione ZINGA riuscita.
- Incarico simulato verificato.
- Test reale superato in 3.33 secondi.
- Anti-flood ZINGA attivo.
- Nessun agente realmente avviato.
- Revoca client ancora da implementare.

## Incarico worker 06/12/2026
- Avviato sviluppo del worker stdin JSON nella sola crate `core/ragno-swarm`.
- Consultato il protocollo di revoca proposto nel ramo `origin/pc_ale_swarm`.
- Perimetro: simulazione, nessun avvio di agenti, deploy, commit o push.
- Implementati worker stdin, revoca firmata, limiti, rapporti e test
  con broker e chiavi simulate; documentata l'interfaccia nella crate.
- Il primo test non compilava per un errore corretto successivamente; il
  tentativo successivo ha individuato un secondo errore, anch'esso corretto.
  La riesecuzione dei test e stata negata: build e test finali non verificati.
- Fmt e Clippy sono stati negati; controlli finali non eseguiti. La verifica
  Yggdrasil richiesta dalle istruzioni globali e stata negata.
- Nessun intervento su servizi o SSH e nessun deploy, commit o push.
- Prossima azione: autorizzare ed eseguire test, fmt e Clippy sulla sola
  crate, quindi correggere eventuali problemi prima di usare il worker.

## Ripresa incarico worker
- Le modifiche al worker erano gia presenti nella working tree e sono state
  preservate; consultati il protocollo e lo stato di `origin/pc_ale_swarm`.
- Il controllo combinato fmt, test e Clippy e stato negato: la motivazione
  indica che `--all` per fmt eccede il perimetro autorizzato. Nessuno dei
  controlli combinati e stato eseguito; il worker resta non verificato.
- La verifica privilegiata di Yggdrasil e stata negata. Nessun segreto reale
  letto, nessuna modifica a SSH o servizi, deploy, commit o push.
- Corretto il caso di rifiuto esplicito dell'autorizzazione: la credenziale
  rimane disponibile solo per la revoca. Con comandi separati e limitati
  alla crate, `cargo test --offline` ha superato 12 test, `cargo fmt` e
  `cargo fmt -- --check` sono riusciti e `cargo clippy --offline --tests
  -- -D warnings` e riuscito. Broker e chiavi dei test sono simulati.
- L'integrazione reale ZINGA, i servizi e la rete non sono stati collaudati.
  Nessun commit, push o deploy; resta necessaria la revisione prima dell'uso.

## Diagnosi executor GPS FiberSpider (2026-12-08)

- Eseguito il dispatch firmato read-only sul job autorizzato attraverso il
  connector esistente. Il runner ha riportato `runner_completed` e il job e'
  passato a `done`, ma il risultato persistito contiene solo lo status: nessun
  exit code, output o riferimento file/linea. L'inbox ALE non contiene un
  report separato. Non e' quindi provato che il sorgente sia stato letto o
  analizzato.
- Il check firmato `backend-project/hostname` e' anch'esso terminato con
  `runner_completed`, senza restituire il valore hostname; prova il trasporto,
  non un'analisi di progetto.
- Nel branch RAGNO `Worker::handle` chiama esclusivamente
  `Adapter::simulate`; `Report` espone solo ID/status/error/revocation. Il
  comando remoto `swarm-lab-execute`, invocato dal trasporto Lab, non e'
  versionato nel branch RAGNO disponibile, quindi non posso correggerne o
  distribuire il contratto di output da questo checkout.
- Il path FiberSpider e' stato fornito e autorizzato per lettura diagnostica,
  ma non e' montato localmente; il dispatch remoto non ha restituito evidenze.
  Codice, service unit e dati produttivi FiberSpider non sono stati letti o
  modificati. Nessun servizio, chiave, ZINGA, AAA o centralino e' stato
  modificato.
- Analisi GPS **NON VERIFICATA**. Per implementare e collaudare un executor
  reale serve il sorgente versionato o il contratto/deployment autorizzato di
  `swarm-lab-execute` sul nodo RAGNO, che e' il componente che ha emesso
  `runner_completed` senza risultato.

## Executor a due modalita (2026-12-08, locale non deployato)

- Accesso amministrativo SSH `ragno` autenticato nella sessione; il lavoro
  operativo resta sul branch `pc_ragno_swarm`.
- Aggiunti localmente `deploy/dispatch-job`, `deploy/run-job`, template della
  unit e installer con backup. L'analisi di default e' read-only: snapshot
  Rust/docs/migrations filtrata, `/source` read-only, Copilot senza sudo/shell,
  report JSON con exit code, hash, path/linea/quote verificate.
- La modalita `change` richiede payload firmato esplicito (`apply=true`, path
  `.rs` allowlistati sotto `rust/src`, service `photaxon-api.service`). Agente
  modifica solo `/work`; dispatcher fa fmt/test/build offline in Bubblewrap,
  backup, apply atomico e restart user-service con rollback se fallisce.
- Il root del checkout è configurazione host root-owned fuori dal repository;
  non viene pubblicato né incluso nell’envelope dell’incarico.
- Test locali policy: 10 passano; sintassi Python/Bash verificata. Bwrap
  supporta mapping UID/GID non-root e `photaxon-api.service` e' una user unit
  attiva. Non sono ancora installati gli script RAGNO; nessun file del
  gestionale, binario o servizio applicativo e' stato modificato.
- Prossimi gate prima del push: review completa, regressione `runner_completed`
  senza report, installazione con backup dei soli forced-command scripts, un
  dispatch read-only GPS, verifica di output/evidence in MCP. Non invocare
  `change` durante il collaudo diagnostico.

## Correzione snapshot e output (2026-12-08)

- Il dispatch read-only dopo il deploy falliva con `analysis_io_failure` e
  `errno=17`. Individuata la causa nel duplicato di `rust/Cargo.toml`/
  `Cargo.lock` raccolto sia dall'albero Rust sia dalla lista esplicita e
  scritto con `O_EXCL`.
- Aggiunta deduplicazione per path relativo e test dedicato. Ridotti i limiti
  stdout/stderr per il trasporto MCP; gli errori evidence/schema ora hanno
  codici distinti e non sensibili.
- Deduplicazione snapshot pubblicata nel commit `74de920` e distribuita con
  backup; job falliti non ritentati.

## Parser report Copilot (2026-12-08, locale)

- Il dispatch GPS successivo ha avviato il servizio con exit code 0, ma
  l'output Copilot non era JSON puro; il validator ha rifiutato il risultato e
  il job è fallito, correttamente senza `done`.
- Il parser ora consente solo un singolo blocco Markdown `json` completo e
  continua a verificare schema e citazioni contro snapshot/linee. Non accetta
  testo libero o evidenze inventate. Dieci test policy locali passano.
- Il primo output Copilot non era JSON puro. Il runner è stato aggiornato con
  `--silent --no-color` per acquisire solo la risposta finale; un job
  successivo è necessario per verificare l’esito MCP. Il job fallito non verrà
  ritentato. Nessuna modifica applicativa è stata fatta.

## Collaudo GPS read-only e risultato MCP (2026-12-08)

- Installati i forced-command script dai commit RAGNO pubblicati, con backup
  datato in `/var/backups/ale-swarm-lab-executor`; SHA-256 installati e
  versionati coincidono. Nessuna modifica a `authorized_keys`, ZINGA, AAA,
  centralino, unit systemd o service Photaxon durante l'installazione.
- Un nuovo job diagnostico read-only è terminato `done`, exit code 0. MCP ha
  restituito l'intero JSON di analisi con 119 file nello snapshot, findings,
  unknowns e citazioni verificate path/line/quote. Nessun accesso a DB,
  secrets, foto o dati operativi; nessun file del gestionale modificato.
- Finding principale: `admin_photo_service::PhotoAssociation` non contiene
  coordinate; il servizio archivia byte/MIME/hash e l'associazione foto, ma i
  percorsi esaminati non estraggono EXIF GPS né restituiscono coordinate dal
  catalogo (`rust/src/services/admin_photo_service.rs:38,185,446`,
  `rust/src/services/media_store.rs:119`). Questo spiega l'assenza del GPS
  fotografico nel catalogo; non prova che gli originali contengano EXIF GPS.
- Il GPS strutturato di `PhysicalAsset` è separato dalla foto ed è opzionale;
  quando presente il validator richiede coordinate nei range geografici,
  `accuracy_m > 0`, `geolocated_at` RFC3339 e `source` (`rust/src/domain/physical_asset.rs:15,93,138-143`).
- Il workflow tecnico riceve coordinate Telegram e richiede
  `horizontal_accuracy`; persiste latitude/longitude/precisione nel record ROE
  prima della richiesta foto (`rust/src/telegram/workflow.rs:268,284,297,302`,
  `rust/src/services/field_operation_service.rs:700,755,771`). Queste sono
  coordinate della posizione tecnico/ROE, non EXIF della foto.
- Non verificato: se i byte originali avessero EXIF GPS, il comportamento
  browser/ALEX e il mapping delle coordinate in eventuali client frontend.
  Nessun dato produttivo o frontend ALEX è stato consultato.
- Executor/read-only/change documentati e pubblicati su `pc_ragno_swarm`;
  commit corrente `f957e12`. I job falliti precedenti non sono stati ritentati.

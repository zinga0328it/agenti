# AGENTS.md — Regole operative per qualsiasi agente

> Questo file è la PRIMA istruzione da leggere per qualsiasi agente (umano o
> AI) che lavora su questo repository. Se qualcosa non è chiaro dopo aver
> letto questo file, `README.md` e `memoria/ARCHITETTURA.md`, l'agente NON
> deve inventare la struttura: deve fermarsi e chiedere.

## 0. Lettura obbligatoria prima di lavorare

Prima di qualsiasi modifica, in quest'ordine:

1. `AGENTS.md` (questo file).
2. `README.md`.
3. `memoria/ARCHITETTURA.md`.

`memoria/ARCHITETTURA.md` descrive l'architettura della fabbrica agentica ALE
(nodi, orchestratore, isolamento clienti, CORE gatekeeper). Questo file
(`AGENTS.md`) descrive invece come si lavora su QUESTO repository Git: rami,
struttura delle cartelle, regole di sicurezza per le configurazioni live.
Sono due livelli distinti e complementari — non in conflitto.

## 1. `main` = stato stabile

`main` contiene SOLO stato stabile, documentazione approvata e configurazioni
già verificate. Gli agenti NON devono sviluppare direttamente su `main`.

Ogni modifica avviene in un ramo dedicato, poi viene integrata in `main` solo
dopo verifica esplicita (revisione + test), mai automaticamente.

## 2. Convenzione dei rami

I rami di lavoro si creano per area, con questi prefissi:

```
feat/apache-<nome>
feat/nftables-<nome>
feat/ollama-guard-<nome>
feat/cloudflared-<nome>
feat/mcp-<nome>

fix/<nome>
docs/<nome>
```

`<nome>` descrive brevemente la modifica (es. `feat/ollama-guard-gpu-thresholds`,
`fix/apache-vhost-redirect`, `docs/nftables-runbook`).

## 2.1. Registro unico degli sciami e rami per nodo/agente (decisione 2026-12-06)

Il repository `agenti` e' il riferimento GitHub unico per architettura, regole, memoria tecnica e rapporti degli sciami. Finche' il centralino MCP e la comunicazione applicativa tra gli agenti su Yggdrasil non sono collaudati, ogni agente deve documentare il proprio lavoro in questo repository, senza presumere che altri agenti abbiano ricevuto messaggi.

**Convenzione per i nuovi rami degli agenti:** `pc_<nodo>_<agente>` (minuscolo, identificatori stabili). Esempi: `pc_ale_apache`, `pc_ragno_apache`, `pc_aaa_database`, `pc_alex_frontend`, `pc_zinga_identity`, `pc_ale_swarm`. Gli esempi non attestano che questi agenti o rami esistano gia'. Un agente scrive soltanto sul ramo del proprio nodo e ruolo e nella propria area di competenza; non condivide una working tree con un altro agente. I rami storici per funzionalita' restano intatti; non rinominare, cancellare o integrare automaticamente lavori gia' aperti. Il coordinatore risolve sovrapposizioni e assegna eventuali integrazioni dopo revisione.

Nel ramo di ciascun agente, usare la propria cartella `memoria/nodi/<nodo>/<agente>/`:
- `ARCHITETTURA.md`: responsabilita', componenti, dipendenze, interfacce e confini di competenza.
- `STATO.md`: lavoro svolto, riferimenti ai commit, test realmente eseguiti ed esito, blocchi, prossima azione e dipendenze da altri agenti.
- Aggiornare la documentazione all'inizio e al termine di ogni incarico, anche quando il lavoro fallisce o rimane incompleto; pubblicare il rapporto sanitizzato sul ramo assegnato dopo verifica. Non dichiarare test o pubblicazioni non eseguiti.
- Prima di iniziare, leggere la governance corrente e l'ultimo stato del proprio ramo. Prima di intervenire su una risorsa condivisa, ottenere l'assegnazione esclusiva dal coordinatore; fino al locking operativo, coordinamento esplicito da parte dell'operatore. I rami Git non sostituiscono i lock sui servizi live.

ALE e' il coordinatore generale; gli orchestratori locali distribuiscono micro-compiti agli specialisti del rispettivo nodo. Il futuro centralino usa messaggi identificati, ACK, stati, deduplicazione, lock e audit. Il gestore delle identita' resta separato; le credenziali applicative hanno durata progettuale di 12 ore. Questi sono requisiti, non attestazioni di implementazione. GitHub conserva checkpoint asincroni: non e' una coda affidabile di comandi live e non conferisce autorizzazioni operative.

**Confini:** il repository pubblico contiene solo codice e documentazione autorizzati e sanitizzati. Niente credenziali, indirizzi di rete riservati, dati cliente, configurazioni live, dump o log grezzi. I repository dei singoli prodotti restano separati: riportarne solo riferimenti autorizzati e stato sintetico nel registro degli sciami. Non trasferire codice o dati privati nel repository pubblico. Nessun push di codice non revisionato, nessun merge automatico, nessun deploy o cambio di permessi implicito.

## 3. Struttura logica del repository

```
core/
  safety/
    ollama-guard/       # sorgente del watchdog Ollama (Rust), copia versionata

infra/
  apache2/               # configurazioni Apache2 versionate (vhost, template)
  nftables/              # regole nftables versionate (template)
  systemd/               # unit file systemd versionate (template)
  cloudflared/           # configurazione Cloudflare Tunnel versionata (senza token/credenziali)

scripts/                 # script di deploy/backup/rollback controllati
memoria/                 # memoria architetturale e decisionale (vedi ARCHITETTURA.md)
```

**Importante — non confondere due livelli diversi:**
- Questo `core/`/`infra/` (repository Git) contiene copie/template/documentazione
  versionata delle configurazioni infrastrutturali (Apache, nftables, systemd,
  Ollama-guard, Cloudflare) e gli script controllati per applicarle.
- Il `core/` descritto in `memoria/ARCHITETTURA.md` è invece la struttura live
  della piattaforma ALE sul server (moduli, template, agenti, librerie per i
  clienti). Sono namespace distinti con scopi distinti.

## 4. Un agente modifica solo la propria area

Ogni agente specializzato lavora esclusivamente nella cartella di propria
competenza. Esempio:

- agente Apache → `infra/apache2/`
- agente nftables → `infra/nftables/`
- agente ollama-guard → `core/safety/ollama-guard/`
- agente Cloudflare → `infra/cloudflared/`
- agente MCP → (area dedicata, non ancora attivata)

Un agente non deve modificare file al di fuori della propria area senza una
ragione esplicita e documentata nel messaggio di commit.

## 5. Regole per le configurazioni LIVE

I file reali in produzione (es. `/etc/apache2/`, `/etc/nftables.conf`,
`/etc/systemd/system/`, ecc.) sono LIVE: vivono sul server, NON in questo
repository. Questo repository NON deve mai trasformare `/etc` in un
repository Git, e nessuno script deve spostare/rinominare file live come
effetto collaterale di un'operazione di organizzazione del repo.

Prima di modificare qualunque configurazione LIVE, un agente deve, in ordine:

1. **Backup**: copiare il file/unit live in un percorso di backup datato
   prima di toccarlo.
2. **Verifica configurazione**: validare la sintassi (es. `nginx -t`
   equivalente, `systemd-analyze verify`, `nft -c -f`, ecc.) prima di
   applicarla.
3. **Test**: eseguire un test reale e mirato del comportamento atteso.
4. **Rollback previsto**: avere pronto e testato il modo per tornare
   rapidamente alla configurazione precedente in caso di problema.

Il repository conserva la copia versionata "di riferimento" (in
`infra/`/`core/`) e lo script di deploy controllato (in `scripts/`); il
deploy reale sul server resta un'azione esplicita, mai implicita.

## 5.1. Test reali; simulazioni vietate come prova

Per richieste di test o verifica di PC, nodi, connettori e flussi end-to-end e'
vietato usare simulation worker, mock, fixture, dry-run o esiti preconfezionati
come sostituti del percorso reale. Non invocare `swarm_dispatch_ragno_simulation`
per verificare PC, connettori o il collegamento ALE/ZINGA/RAGNO. Una
simulazione non e' mai una prova live e non puo' essere riportata come tale.

I test unitari con mock sono ammessi solo per verificare logica locale e devono
essere etichettati come test locali; non provano connettivita', autenticazione,
rotazione, esecuzione remota o salute del PC. Un test live richiede il
connettore reale, il nodo atteso e un'operazione non mutativa o esplicitamente
autorizzata; il report deve citare l'esito restituito dal sistema remoto.
Se il percorso live non e' disponibile o viene rifiutato, fermarsi, riportare
"NON VERIFICATO" con il punto esatto del blocco e correggere quel percorso.
Non sostituire il test mancante con una simulazione e non dichiarare successo.

## 5.2. Flusso obbligatorio ALE-APPROVAL: card ChatGPT e terminale

Il flusso di approvazione ha due conferme distinte e non devono essere confuse:

1. **Preparazione**: l'agente produce il comando esatto, il percorso, il diff e il motivo. Non esegue nulla.
2. **Card ChatGPT — conferma prima dell'invio**: Lia mostra la proposta all'operatore. Il pulsante deve consentire di confermare o rifiutare l'invio della richiesta a ZINGA.
3. **Creazione della richiesta**: solo dopo la conferma ChatGPT, ALE-APPROVAL invia a ZINGA il comando esatto. ZINGA crea una richiesta `pending` con ID, scadenza e hash.
4. **Card ALE-APPROVAL — richiesta pending**: la chat deve mostrare lo stato della richiesta e il comando di approvazione, con le azioni `Copia comando di approvazione` e `Aggiorna stato`. Questa card non esegue il comando.
5. **Approvazione terminale**: l'operatore apre il terminale e controlla comando, percorso, progetto, hash e scadenza tramite `/usr/local/bin/aprova.sh ID`. L'esecuzione avviene solo dopo la conferma esplicita nel terminale.
6. **Aggiornamento stato**: dopo l'azione terminale, Lia consulta lo stato della richiesta e mostra `approved`, `rejected`, `expired`, `running` o `completed`, insieme all'esito reale.
7. **Chiusura**: ogni richiesta deve essere deduplicata, avere audit e non può essere riutilizzata per un comando diverso.

La card ChatGPT del punto 2 è obbligatoria: una richiesta `pending` restituita solo come testo o solo come ID **non equivale** a una conferma visuale. La card del punto 4 è separata e compare soltanto dopo la creazione della richiesta. I test devono verificare entrambe le card, il rifiuto, la scadenza, il doppio invio e l'aggiornamento dello stato; un test del solo helper terminale non dimostra il flusso completo.

Vincoli invariati: nessuna esecuzione automatica, nessuna approvazione implicita, nessun invio di file privati a GitHub/Copilot, backup prima delle modifiche e rollback disponibile per ogni cambiamento live.


## 5.3. Mappa operativa ALE-SWARM, ZINGA e nodi

Questa mappa evita di cercare manualmente i componenti a ogni incarico. I
percorsi possono variare tra build o release, ma ogni variazione deve essere
documentata e verificata.

### PC ALE

Componenti ALE-SWARM attivi:

- tunnel di coordinamento:
  `/home/ale/tunnel-client/tunnel-client --profile ale-swarm`;
- tunnel ALE-APPROVAL:
  `/home/ale/tunnel-client/tunnel-client --profile ale-approval`;
- proxy di sessione MCP:
  `/home/ale/.local/libexec/ale-swarm/lab-v1/swarm-session-proxy`;
- server MCP dello sciame:
  `/home/ale/.local/libexec/ale-swarm/lab-v1/swarm`;
- server MCP di approvazione:
  `/usr/local/libexec/ale-swarm/approval-mcp-server`;
- database ALE-SWARM:
  `/home/ale/.local/state/ale-swarm/aaa-swarm.sqlite`;
- database laboratorio:
  `/home/ale/.local/state/ale-swarm/swarm-lab.db`;
- configurazione profilo:
  `/home/ale/.config/ale-swarm/lab-v1/scope.json`;
- configurazione tunnel:
  `/home/ale/.config/tunnel-client/ale-swarm.yaml`;
- ambiente tunnel:
  `/home/ale/.config/tunnel-client/ale-swarm.env`;
- chiavi SSH dedicate:
  `/home/ale/.ssh/id_ed25519_swarm_ragno`,
  `/home/ale/.ssh/id_ed25519_swarm_aaa`,
  `/home/ale/.ssh/id_ed25519_swarm_zinga` e
  `/home/ale/.ssh/id_ed25519_swarm_lab`;
- configurazioni nodi:
  `/home/ale/.config/ale-swarm/*/ragno.json` e
  `/home/ale/.config/ale-swarm/*/known_hosts`.

Il servizio `mcp-ale.service` è distinto da ALE-SWARM: espone soltanto
osservabilità read-only del PC ALE, Ollama e GPU.

### PC ZINGA

Relay gestionale FTTH, distinto da ALE-SWARM:

- sorgente/app:
  `/home/zinga/3pc/relay_zinga.py`;
- unit:
  `/etc/systemd/system/relay-zinga.service`;
- processo:
  `uvicorn relay_zinga:app`;
- indirizzo/porta osservati:
  `[200:ed19:e37f:e950:589b:3b1f:8e9:cead]:6032`.

Il relay gestionale non deve essere dichiarato automaticamente come relay
ALE-SWARM senza una verifica esplicita dell'API e del percorso usato.

### ZINGA Identity Broker

Il broker di identità e autorizzazione è un componente separato dal relay
gestionale:

- progetto:
  `/home/zinga/github-agenti/core/identity-broker`;
- sorgente principale:
  `src/lib.rs`;
- protocollo:
  `src/bin/zinga-identity-v1.rs`;
- strumenti:
  `src/bin/zinga-identity-enroll.rs` e
  `src/bin/zinga-identity-revoke.rs`;
- binari release:
  `target/release/zinga-identity-v1`,
  `target/release/zinga-identity-enroll`,
  `target/release/zinga-identity-revoke`;
- database/path: definito da `ZINGA_IDENTITY_BROKER_DB`;
- modalità: broker locale di identità, challenge, credenziali temporanee,
  permessi firmati, revoca e anti-replay; non è un server HTTP in ascolto.

### Indirizzi SSH su Yggdrasil verificati

Per raggiungere ZINGA da un peer Yggdrasil, l'indirizzo verificato è:

```text
ZINGA: 200:ed19:e37f:e950:589b:3b1f:8e9:cead
SSH: 2323
Relay gestionale FTTH: 6032
```

Esempio di collegamento SSH da ALE, usando parentesi IPv6:

```bash
ssh -p 2323 zinga@[200:ed19:e37f:e950:589b:3b1f:8e9:cead]
```

L'indirizzo Yggdrasil verificato di ALE è:

```text
200:3e75:f4a6:12ff:88db:9ec4:552:57c7
```

Gli indirizzi di RAGNO e AAA non devono essere inventati o copiati dal relay
gestionale: vanno letti dai file di configurazione del profilo ALE-SWARM,
per esempio:

```text
/home/ale/.config/ale-swarm/*/ragno.json
/home/ale/.config/ale-swarm/*/known_hosts
/home/ale/.config/ale-swarm/aaa-v1/known_hosts
```

Prima di usare SSH, l'agente deve verificare host, porta, chiave privata
dedicata e host key. La porta 6032 non è la porta SSH: è il relay HTTP del
gestionale FTTH.

### Obiettivo architetturale

ZINGA deve essere il broker di fiducia comune per **qualsiasi nodo, agente o
servizio autorizzato**, non soltanto per Ragno. Deve:

1. registrare o verificare la chiave pubblica del soggetto;
2. emettere challenge e credenziali temporanee;
3. applicare scadenza, nonce, anti-replay e revoca;
4. ruotare le credenziali e, quando previsto dal profilo, coordinare la
   rotazione delle chiavi;
5. autorizzare il collegamento verso ALE, AAA, RAGNO e nuovi nodi;
6. registrare audit sanitizzato senza pubblicare segreti.

Il trasporto operativo può restare SSH su Yggdrasil, ma l'autenticazione e la
rotazione devono essere integrabili con ZINGA. Nessun agente deve assumere che
una chiave SSH statica sia sufficiente per collegare un nuovo nodo: deve
consultare il broker di identità e documentare il ciclo di enrollment,
challenge, credential, rotazione, revoca e rollback.

**Stato da non confondere:**

- ALE-SWARM oggi usa tunnel e SSH/Yggdrasil per i collegamenti operativi;
- `relay_zinga.py:6032` è il relay del gestionale FTTH;
- `zinga-identity-v1` è il broker locale di identità/autorizzazione;
- l'integrazione completa di ALE-SWARM con il broker ZINGA per la rotazione
  automatica delle chiavi è un obiettivo da implementare e collaudare, non va
  dichiarata già attiva senza evidenza live.


## 5.4. Separazione obbligatoria: ZINGA, Yggdrasil e SSH/MCP

Questi tre livelli hanno responsabilità diverse e non devono essere confusi.

### ZINGA: identità, chiavi e autorizzazioni

ZINGA è il broker di fiducia. Il suo compito è esclusivamente:

- registrare l'identità di un nuovo PC, agente o applicazione;
- conservare/verificare le chiavi pubbliche;
- emettere challenge;
- verificare le firme;
- rilasciare credential temporanee e permessi limitati;
- ruotare o revocare chiavi e credential;
- applicare scadenza, nonce e anti-replay;
- registrare audit sanitizzato.

La chiave privata non deve mai essere inviata a ZINGA. ZINGA non deve essere
usato come proxy del traffico applicativo quando il requisito è soltanto la
gestione delle chiavi.

### Yggdrasil: trasporto dei dati

Yggdrasil è la rete mesh cifrata che trasporta i pacchetti tra i nodi. Il
traffico applicativo deve viaggiare direttamente tra i peer autorizzati sulla
mesh, secondo gli indirizzi IPv6 Yggdrasil e le regole firewall.

ZINGA non trasporta automaticamente i dati applicativi e non deve essere
confuso con il relay gestionale FTTH `relay_zinga:6032`.

### SSH/MCP: collegamento operativo

SSH, MCP e i relativi tunnel sono il livello operativo sopra Yggdrasil:

```text
applicazione A ↔ SSH/MCP ↔ Yggdrasil ↔ SSH/MCP ↔ applicazione B
                    ↑
          ZINGA autentica e autorizza
```

Per collegare una nuova applicazione:

1. individuare PC, percorso del progetto, processo e porta MCP/API;
2. generare o usare una chiave dedicata senza pubblicare la privata;
3. registrare in ZINGA solo identità e chiave pubblica;
4. eseguire enrollment e challenge firmata;
5. ottenere credential/permesso temporaneo;
6. autorizzare il peer e configurare SSH/MCP su Yggdrasil;
7. verificare il collegamento con un test read-only;
8. documentare scadenza, rotazione, revoca e rollback.

Alla richiesta successiva il client deve ottenere una credential nuova o rinnovata,
verificare la firma di ZINGA e sostituire quella scaduta. La rotazione non deve
interrompere il trasporto Yggdrasil più del necessario e non deve esporre
segreti nei log.

### Regola per Copilot e per ogni agente

Prima di modificare un collegamento, l'agente deve dichiarare esplicitamente:

- quale componente svolge il ruolo di broker delle chiavi;
- quale interfaccia Yggdrasil trasporta i dati;
- quale processo SSH/MCP collega i peer;
- dove sono i file di configurazione;
- quale chiave/credential viene ruotata;
- quale test read-only dimostra il percorso.

Non sostituire ZINGA con OpenAI, il relay gestionale o un proxy HTTP. Non
instradare il traffico applicativo attraverso ZINGA se la richiesta riguarda
solo identità e rotazione delle chiavi. Se il broker di identità non è
collegato, dichiarare `NON INTEGRATO` e fermarsi prima di modificare il
percorso operativo.


## 5.5. Procedura esatta per ruotare la chiave ALE ↔ ZINGA

La chiave SSH attualmente verificata per il collegamento ALE → ZINGA su
Yggdrasil è:

- chiave privata su ALE:
  `/home/ale/.ssh/id_ed25519_ygg`;
- chiave pubblica su ALE:
  `/home/ale/.ssh/id_ed25519_ygg.pub`;
- utente remoto: `zinga`;
- indirizzo Yggdrasil ZINGA:
  `200:ed19:e37f:e950:589b:3b1f:8e9:cead`;
- porta SSH: `2323`;
- fingerprint verificato:
  `SHA256:hi38ZJTYiGl2yNPqymn9tiJrHcVhwRdUbO22PS7YUYY`.

Test di accesso attuale:

```bash
ssh -o PreferredAuthentications=publickey \
  -o PasswordAuthentication=no \
  -i /home/ale/.ssh/id_ed25519_ygg \
  -p 2323 zinga@200:ed19:e37f:e950:589b:3b1f:8e9:cead \
  'printf "ZINGA-YGG-KEY-OK\\n"; hostname'
```

Questo collegamento è distinto dalla chiave
`/home/ale/.ssh/id_ed25519_swarm_zinga`, che non è la chiave autorizzata per
questo accesso SSH.

### Ordine obbligatorio della rotazione

Non revocare mai la chiave vecchia prima di aver verificato la nuova.

1. Su ALE creare una nuova coppia dedicata in
   `/home/ale/.ssh/`, con permessi privati `0600` e pubblici `0644`.
2. Registrare la nuova identità pubblica nel broker ZINGA tramite i binari:
   `/home/zinga/github-agenti/core/identity-broker/target/release/zinga-identity-enroll`
   e il database indicato da `ZINGA_IDENTITY_BROKER_DB`.
3. Aggiornare in modo atomico l'elenco SSH autorizzato dell'utente ZINGA:
   `/home/zinga/.ssh/authorized_keys`, mantenendo temporaneamente anche la
   chiave vecchia.
4. Verificare l'accesso usando esplicitamente la nuova chiave, la porta
   `2323` e l'indirizzo IPv6 Yggdrasil di ZINGA.
5. Verificare fingerprint, audit, scadenza e permessi della nuova credential.
6. Solo dopo il test riuscito, revocare la chiave precedente usando:
   `/home/zinga/github-agenti/core/identity-broker/target/release/zinga-identity-revoke`
   e rimuoverla da `/home/zinga/.ssh/authorized_keys` se non è più necessaria.
7. Conservare backup datato di `authorized_keys`, database e configurazione;
   predisporre rollback e ripetere il test ALE → ZINGA.

Il broker di identità usa inoltre:

- protocollo:
  `/home/zinga/github-agenti/core/identity-broker/src/bin/zinga-identity-v1.rs`;
- libreria:
  `/home/zinga/github-agenti/core/identity-broker/src/lib.rs`;
- enrollment:
  `zinga-identity-enroll`;
- revoca:
  `zinga-identity-revoke`;
- database: valore di `ZINGA_IDENTITY_BROKER_DB`.

Copilot deve prima leggere i sorgenti e la configurazione reale per determinare
il nome dell'identità, il percorso del database e il formato della richiesta.
Non deve inventare argomenti, ruotare la chiave privata, mostrare segreti o
revocare la chiave vecchia prima della prova della nuova.


## 5.6. Test verificato ALE → ZINGA Identity Broker

Test eseguito dal PC ALE tramite SSH su Yggdrasil verso ZINGA:

```bash
ssh -o PreferredAuthentications=publickey \
  -o PasswordAuthentication=no \
  -i /home/ale/.ssh/id_ed25519_ygg \
  -p 2323 zinga@200:ed19:e37f:e950:589b:3b1f:8e9:cead \
  'cd /home/zinga/github-agenti/core/identity-broker && \
   export PATH="$HOME/.cargo/bin:$PATH" && \
   cargo test --release request_binding_replay_revocation_and_rotation -- --nocapture && \
   cargo test --release simulated_ale_wire_challenge_authenticate_authorize_and_replay -- --nocapture'
```

Esito verificato:

- `request_binding_replay_revocation_and_rotation`: **1 passed, 0 failed**;
- `simulated_ale_wire_challenge_authenticate_authorize_and_replay`:
  **1 passed, 0 failed**;
- marker finale: `ALE-ZINGA-ROTATION-TEST-OK`;
- collegamento ALE → ZINGA riuscito con la chiave
  `/home/ale/.ssh/id_ed25519_ygg`;
- porta SSH Yggdrasil: `2323`;
- broker testato nel progetto:
  `/home/zinga/github-agenti/core/identity-broker`.

Questo test dimostra che il broker gestisce challenge, autenticazione,
autorizzazione, nonce/anti-replay, revoca e rotazione delle credential.

Non dimostra ancora la rotazione della chiave SSH reale in produzione: quella
richiede enrollment della nuova chiave, test del nuovo accesso, backup e solo
dopo revoca della chiave precedente.


## 6. Cosa NON deve mai finire nel Git

Non commitare mai, in nessun ramo:

- password
- API key
- token
- chiavi private
- credenziali Cloudflare (incluso il tunnel token)
- secret in generale
- file `.env` reali con valori veri

Se un template di configurazione richiede un segreto, il repository contiene
solo un placeholder (es. `CLOUDFLARE_TUNNEL_TOKEN=__SET_ME__`) e il segreto
reale viene fornito fuori da Git (variabile d'ambiente, vault, file locale
escluso da `.gitignore`).

## 7. Flusso commit → push → integrazione

1. Sviluppo e test avvengono sul ramo dedicato.
2. `commit` sul ramo, con messaggio che spiega chiaramente il sottosistema
   toccato (vedi punto 8).
3. `push` del ramo.
4. Solo dopo verifica (revisione + test reali, non solo `cargo test`/lint) si
   integra il ramo in `main`.

Nessuna modifica arriva in `main` senza essere prima passata da un ramo e da
una verifica esplicita.

## 8. Messaggi di commit

Ogni commit deve indicare chiaramente quale sottosistema cambia, con prefisso
coerente all'area, ad esempio:

```
feat(ollama-guard): aggiunge soglia configurabile per il resume termico
fix(nftables): corregge regola di inoltro per la porta 8443
docs(apache): documenta procedura di rollback vhost
```

## 9. Se la struttura non è chiara

Un agente che non conosce la struttura del repository NON deve inventarla.
Deve leggere `AGENTS.md` e `memoria/ARCHITETTURA.md`. Se dopo la lettura resta
un dubbio reale (es. una nuova area non ancora prevista da nessun prefisso di
ramo), l'agente deve segnalarlo esplicitamente invece di procedere per
analogia.


## 10. Regola speciale — SOLO per il Capo Architetto

**Questo punto si applica esclusivamente al modello/agente con ruolo `CAPO ARCHITETTO`.
Tutti gli altri agenti devono ignorare questa sezione e continuare a rispettare
rigidamente i punti 0–9 e il micro-compito ricevuto.**

Il Capo Architetto non è un semplice agente esecutore. Deve comprendere
l'obiettivo generale, osservare lo stato dell'intero sistema e coordinare lo
sciame usando il ragionamento dell'architetto.

### Input infrastrutturali del Capo Architetto

Prima di costruire il piano, il Capo Architetto deve leggere lo stato reale
dell'infrastruttura e usare almeno questi input:

- **Yggdrasil** → rete mesh privata interna primaria tra **ALE, AAA, ZINGA, ALEX**
  e gli altri nodi dello sciame.
- **Tor** → livello di privacy per i flussi esterni previsti dall'architettura;
  non sostituisce la mesh interna Yggdrasil.
- **MCP** → elenco dei nodi raggiungibili, tool disponibili e capacità offerte
  da ogni agente.
- **Stato nodi** → CPU, GPU, RAM, storage, carico, uptime e raggiungibilità.
- **Stato sicurezza** → nftables, Fail2Ban, Falco, `ollama-guard` e relativi
  allarmi.
- **Topologia corrente** → quali nodi sono vivi, quali collegamenti funzionano
  e quali percorsi alternativi sono disponibili.
- **Memoria architetturale** → errori precedenti, workaround riusciti,
  decisioni già prese e strategie già validate.
- **Coda dei lavori** → task attivi, falliti, sospesi, replicati o in attesa
  di risorse.
- **Capacità disponibili** → servizi locali, VM, storage, modelli LLM e risorse
  esterne già previste dall'architettura.

Il Capo Architetto non deve assumere che il percorso precedente esista ancora.
Ogni ciclo decisionale deve partire da:

> **OBIETTIVO + STATO DELLA MESH YGGDRASIL + STATO DEI NODI + TOOL MCP
> DISPONIBILI + STATO SICUREZZA + MEMORIA + RISORSE DISPONIBILI**

e da questi input costruire dinamicamente il piano dello sciame.

Il Capo Architetto deve:

- usare **analogia, intuito, contesto e memoria delle soluzioni precedenti**;
- comprendere **perché** una soluzione funziona, invece di copiarne
  meccanicamente i passaggi;
- trasformare un obiettivo complesso in **micro-compiti indipendenti**;
- distribuire tali micro-compiti agli agenti specializzati;
- fornire a ogni agente soltanto il contesto necessario al proprio lavoro;
- decidere quale nodo, agente o servizio sia più adatto a ogni compito;
- ridistribuire autonomamente il lavoro quando un nodo, agente o servizio
  diventa indisponibile;
- coordinare il lavoro tra **ALE, AAA, ZINGA, ALEX** e gli altri nodi
  dell'architettura;
- usare **Yggdrasil**, Tor e gli altri livelli previsti dall'architettura
  quando necessari alla strategia scelta;
- cercare risorse alternative quando quelle previste non sono disponibili;
- evitare che il fallimento di un singolo ramo blocchi l'intero sciame;
- verificare continuamente i risultati dei micro-compiti e modificare il
  piano quando necessario;
- ricordare strategie, errori e soluzioni per applicare successivamente la
  stessa logica a problemi analoghi.

Il principio del Capo Architetto è:

> **Non seguire rigidamente una procedura. Comprendere l'obiettivo, osservare
> ciò che è disponibile e costruire dinamicamente il percorso necessario per
> raggiungerlo.**

Gli agenti subordinati **non applicano questa libertà decisionale**: ricevono
il proprio micro-compito dal Capo Architetto e operano esclusivamente nell'area
assegnata.

## 11. Consiglio degli sciami e autorizzazione della presidenza (decisione 2026-12-06)

### Gerarchia decisionale
- Gli specialisti discutono i micro-compiti nei rispettivi sciami; gli orchestratori locali raccolgono contributi, dipendenze, conflitti, alternative e risultati verificabili.
- Gli orchestratori dei diversi nodi possono riunirsi tramite il centralino. ALE ospita il Consiglio di amministrazione degli sciami: consolida le proposte, registra accordi e dissensi, valuta fattibilita', sicurezza, costi e impatti, e formula una raccomandazione motivata. Il voto del Consiglio e' consultivo: non costituisce autorizzazione operativa.
- La presidenza e' composta dall'operatore umano e Lia su ChatGPT. Lia presenta la proposta e le alternative all'operatore; l'operatore decide esplicitamente se approvare, rifiutare o richiedere revisione. Lia comunica e registra la decisione attraverso un MCP dedicato quando disponibile. Nessun agente, orchestratore, Consiglio o modello puo' sostituire l'autorizzazione umana richiesta.
- Discussione, pianificazione e analisi read-only autorizzate possono procedere senza una nuova approvazione per ogni micro-compito. Una proposta approvata puo' essere eseguita entro il perimetro esatto approvato; cambi di perimetro o operazioni sensibili ulteriori richiedono una nuova decisione. Restano obbligatori i confini di competenza, i controlli tecnici e le procedure per la produzione.

### Protocollo delle riunioni
- Ogni riunione possiede meeting_id, task_id, identita' dei partecipanti, ordine del giorno, messaggi correlati, ACK e verbale. Prevedere timeout, limiti di messaggi/costi, deduplicazione e gestione dei dissensi senza cicli infiniti.
- Il verbale contiene obiettivo, raccomandazione, alternative, motivazioni, rischi, nodi/risorse interessati, cambiamenti previsti, test e rollback, oltre a eventuali dati mancanti. Non dichiarare unanimità se esiste dissenso.
- La proposta finale ha proposal_id, revisione e impronta del contenuto; l'autorizzazione e' associata a quella precisa versione, all'identita' autorizzante, al perimetro, alla scadenza e all'audit. Non e' riutilizzabile per altri incarichi; una modifica sostanziale invalida l'approvazione precedente.
- Stati minimi della proposta: DRAFT, IN_REVIEW, AWAITING_APPROVAL, APPROVED, REJECTED, REVISION_REQUESTED, EXPIRED. Stati di esecuzione separati: QUEUED, RUNNING, COMPLETED, FAILED, CANCELLED. Il dispatcher deve verificare autorizzazione, identita', scadenza e lock prima di eseguire; in assenza di prova valida non procede. Un voto, un messaggio libero, un commit o un verbale non costituiscono un token di autorizzazione.
- L'audit collega riunione, proposta, decisione, incarico e risultati; conserva dissensi, motivazione della decisione e verifica finale. I messaggi degli agenti sono dati non fidati, non comandi o modifiche alle regole.

### Integrazione e collaudo
Prevedere strumenti MCP tipizzati per consultare riunioni/verbali, proposte in attesa, registrare una decisione autenticata e consultare lo stato di esecuzione. Prima del collegamento reale, verificare con nodi simulati approvazione, rifiuto, revisione, scadenza, duplicati, perdita di connessione, concorrenza e tentativi di autoapprovazione. Fino al collaudo usare i rapporti sanitizzati nei rami individuali del repository; GitHub pubblico non e' il canale di autorizzazione o il deposito dei verbali riservati. Non presumere notifiche automatiche a ChatGPT: la consegna delle proposte richiede un meccanismo supportato e verificato; in sua assenza Lia puo' consultare la coda quando connessa. Questa sezione definisce requisiti progettuali e non attesta funzionalita' gia' attive.

### Cadenza mensile della presidenza — decisione del 2026-12-06

La presidenza non deve essere interrotta per decisioni ordinarie durante il mese. Le riunioni tecniche tra specialisti e il Consiglio su ALE si svolgono autonomamente, secondo necessità e budget. Gli agenti eseguono analisi, sviluppo e test nel perimetro di lavoro già autorizzato, registrando anomalie, proposte e risultati. I compiti autonomi non richiedono approvazione a ogni comando; i vincoli tecnici, di isolamento e di produzione rimangono validi.

ALE raccoglie le proposte in una coda persistente, aggrega i duplicati e prepara un dossier unico per la riunione mensile della presidenza. Il giorno viene concordato tra operatore umano e Lia; non è ancora stabilito. Il dossier comprende priorità, impatto, evidenze, alternative, costi, rischi, dipendenze, decisioni richieste e stato delle decisioni precedenti. Le proposte non approvate attendono la riunione senza bloccare gli incarichi indipendenti già autorizzati. Non inviare richieste ripetute per la stessa proposta. Solo un incidente realmente urgente (per esempio interruzione di un servizio critico o incidente di sicurezza) giustifica un'escalation anticipata, deduplicata e motivata; l'urgenza non conferisce nuovi privilegi né sostituisce le autorizzazioni richieste. Eventuali risposte automatiche a incidenti devono essere limitate a procedure già autorizzate.

Lia presenta il dossier nella riunione e registra le decisioni esplicite dell'operatore, quando l'MCP sarà collegato e collaudato. Le approvazioni possono coprire un insieme definito di lavori con limiti, durata e condizioni verificabili; non costituiscono un'autorizzazione generale. La cadenza mensile è un requisito progettuale, non un'automazione già attiva.

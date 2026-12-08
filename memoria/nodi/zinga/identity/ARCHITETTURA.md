# Identity broker ZINGA

## Perimetro

`core/identity-broker` e una libreria Rust locale, non un servizio attivo.
Autentica identita di tipo `Node` o `Agent`, separate anche a parita di nome.
Non modifica configurazioni live, non implementa autorizzazioni operative,
policy di ruolo, associazione agente-nodo, trasporto o MCP. Autenticazione non
significa autorizzazione della presidenza o permesso di eseguire un incarico.

## Protocollo e interfaccia ALE

- `src/bin/zinga-identity-v1.rs` implementa il comando wire usato dal client
  ALE del commit `ed52fff`: un singolo frame JSON UTF-8 su stdin, una risposta
  JSON su stdout e nessun log sul canale. Frame massimo 131072 byte; richieste
  ALE canoniche massimo 32768 byte. Schema, identita, campi esadecimali,
  firme e forma canonica vengono validati; input malformato o non autorizzato
  restituisce solo `{"status":"rejected"}`. Errori interni terminano con
  codice non zero senza risposta di successo. Il database e selezionato dal
  launcher tramite `ZINGA_IDENTITY_BROKER_DB`.
- Le operazioni disponibili sul wire sono `challenge`, `authenticate`,
  `authorize`, `aaa_lab_permit` e `revoke`. Il comando non espone
  registrazione, revoca identita o revoca amministrativa di credenziali.
- `revoke` vincola la firma alla richiesta canonica `zinga` /
  `revoke_credential` con contesto e payload vuoti; verifica identita,
  credenziale e nonce e revoca nella stessa transazione `IMMEDIATE`.
  Se la verifica ruota la credenziale, revoca nella transazione anche la
  sostituta, prima del commit. Il nonce viene consumato atomicamente: replay e
  richieste concorrenti non possono autorizzare o revocare due volte.
- `authorize` accetta solo frame canonici con prefisso ALE, quattro campi
  `ale/request/v1\0 || u64be(lunghezza) || campo` ripetuto per destinatario,
  operazione, contesto e payload; destinatario/operazione sono UTF-8 non vuoti
  e non sono ammessi byte residui. La firma usa
  `identity-broker/request/v1\0 || SHA256(credential) || nonce || SHA256(request)`.
  Rifiuta l'operazione riservata di revoca; il servizio destinatario resta
  responsabile di verificare che la richiesta sia indirizzata a lui e di
  eseguire esattamente i byte firmati.
- `aaa_lab_permit` accetta solo identita `node:ale`, destinatario `aaa`, una
  coppia specialista/operazione nell'allowlist dei 20 controlli read-only e un
  payload JSON canonico entro il limite. La firma usa la credenziale corrente,
  un nonce casuale e la richiesta completa canonica; il broker emette un
  `AaaLabPermit` Ed25519 valido 90 secondi, consuma il nonce e ruota la
  credenziale secondo la policy. Il wire server non esegue il check: ALE
  inoltra permit e payload all'executor AAA forzato, che verifica firma,
  scope e anti-replay prima di un argv fisso. Il risultato read-only torna a
  MCP come JSON strutturato.
- Il processo fidato registra fuori banda con `Broker::register` l'identita e
  la chiave pubblica Ed25519; non sono ammessi nomi arbitrari o chiavi deboli.
  La registrazione non sostituisce una procedura autenticata di bootstrap.

### Identita nodo AAA

Il nome `aaa` e valido come identita `Kind::Node` e usa lo stesso ciclo di
challenge, autenticazione, scadenza, rotazione e revoca degli altri nodi.
La chiave pubblica AAA va registrata localmente dall'amministratore tramite
`zinga-identity-enroll`; la chiave privata deve essere generata e custodita
sul nodo AAA e non viene trasferita a ZINGA. Non esiste enrollment remoto o
bootstrap automatico: prima dell'uso occorrono verifica fuori banda della
chiave, autorizzazione del titolare e trasporto Yggdrasil fissato. Il test
automatizzato usa una chiave effimera e SQLite temporaneo e non registra
l'identita AAA reale.
- `challenge` genera un nonce casuale, valido cinque minuti. Il possessore
  della chiave privata firma `challenge_message`; `authenticate` verifica la
  firma e consuma atomicamente la challenge, rilasciando una credenziale casuale
  di 256 bit con scadenza esattamente dopo 12 ore.
- ALE integra `authorize_request`: il chiamante firma `request_message` con la
  stessa chiave, la credenziale, un nonce univoco di 32 byte e la richiesta.
  La serializzazione canonica include destinatario, operazione, contesto e
  intero payload, ed e usata sia per la firma sia per l'esecuzione. Il risultato
  contiene identita e, nell'ultima
  ora di validita, una nuova credenziale; la precedente viene revocata nella
  stessa transazione. La rotazione e automatica **alla richiesta**, non
  periodica: senza richieste la credenziale scade e serve una nuova challenge.
- Il nonce deve identificare stabilmente la richiesta logica anche nei retry:
  la sua unicita per credenziale e registrata atomicamente. Un nuovo nonce
  rappresenta una nuova richiesta, anche se il payload e identico. Il broker
  impedisce replay, ma non garantisce esecuzione exactly-once: il chiamante
  deve gestire crash, retry e idempotenza delle operazioni ALE.
- La perdita della risposta di rotazione o richieste concorrenti con la vecchia
  credenziale richiedono una nuova autenticazione; il vecchio segreto non resta
  valido per facilitare la consegna.
- `revoke_credential` e `revoke_identity` sono operazioni amministrative locali.
  Le verifiche successive al commit rifiutano subito la credenziale o identita;
  la revoca non annulla operazioni gia autorizzate o in esecuzione.

## Registrazione amministrativa locale

`zinga-identity-enroll <database> <node|agent> <nome> <chiave-pubblica-hex>`
registra una sola identita tramite `Broker::register`. La chiave e fornita
come 64 caratteri esadecimali rappresentanti i 32 byte pubblici Ed25519 grezzi,
non un file o una chiave nel formato OpenSSH. Il comando non legge chiavi
private. Il nome deve contenere 1-64 caratteri ASCII alfanumerici, `_` o `-`.
Tipo, nome, codifica e chiave (incluso il rifiuto di chiavi deboli) sono
verificati prima di aprire il database. `--help` mostra la sintassi.

Il database e un percorso esplicito, non una variabile implicita: puo essere
creato se assente, nella directory protetta predisposta dall'amministratore.
Per registrare nel database del broker wire occorre scegliere esplicitamente
lo stesso percorso. La registrazione e l'audit sono atomici; una identita
esistente, anche revocata, non viene sovrascritta o riattivata, anche in caso
di esecuzioni concorrenti. Nodi e agenti con lo stesso nome sono distinti.
Successo e errori sono segnalati rispettivamente con codice zero o non zero.

Questo comando e locale e separato da `zinga-identity-v1`: non aggiunge
operazioni amministrative al protocollo SSH. L'accesso al comando e al
database va ristretto all'amministratore autorizzato; il comando non
autentica l'operatore e non verifica la provenienza della chiave pubblica.
Autorizzazione e verifica fuori banda della chiave restano indispensabili.

## Revoca amministrativa locale

`zinga-identity-revoke <database> <node|agent> <nome>` usa
`Broker::revoke_identity` per revocare atomicamente l'identita, tutte le sue
credenziali e le challenge pendenti, registrando l'evento nell'audit. Tipo e
nome distinguono identita diverse; un'identita inesistente o gia revocata
produce un errore e codice non zero. Il database deve gia esistere: il comando
non crea database o schema. `--help` mostra la sintassi.

Il comando opera direttamente sul database locale, senza ammissione o limiti
del wire, anche durante il blocco globale. Non e esposto dal protocollo SSH o
da MCP. Accesso al comando e al database deve essere riservato
all'amministratore autorizzato: il comando non autentica l'operatore. La
revoca non interrompe operazioni gia autorizzate o in esecuzione.

## Persistenza e sicurezza

SQLite conserva chiavi pubbliche, hash SHA-256 delle credenziali casuali,
challenge, nonce consumati, scadenze, revoche e audit strutturato. L'audit
contiene solo evento, tempo e, dove verificata, identita, mai firme,
credenziali o payload. Le transazioni `IMMEDIATE` serializzano autenticazione, replay,
rotazione e revoca anche tra connessioni; errori DB negano l'operazione.
Ed25519 e SHA-256 usano `ed25519-dalek` e `sha2`; la casualita proviene dal
sistema operativo, la credenziale viene azzerata alla distruzione e il suo
`Debug` e redatto.

## Anti-flood del comando wire

- Prima di leggere stdin ogni processo acquisisce uno dei 16 lock esclusivi
  nei file `<database>.slots/0..15`, rilasciati dal sistema anche alla morte
  del processo. Se tutti occupati, risponde `rejected`; un frame incompleto
  viene interrotto dopo 10 secondi; anche l'invio della risposta ha un timeout
  di 10 secondi. Il limite include lettura e gestione della risposta, non i
  processi SSH creati prima del comando.
- L'ammissione globale usa SQLite con transazione `IMMEDIATE`: massimo 120
  avvii ammessi in una finestra di 60 secondi, poi blocco di 60 secondi.
  Comprende input invalidi e identita non autenticate. Il blocco e condiviso
  dai processi e non viene prolungato dai tentativi durante il blocco.
- Per ogni identita `Node` registrata e non revocata sono ammessi 30
  autenticazioni o richieste firmate nuove in 60 secondi, poi blocco di 60
  secondi. Il conteggio avviene solo dopo verifica della firma e, per le
  richieste, dopo il controllo anti-replay; challenge, firme false e replay
  non bloccano un nodo impersonato. Gli agenti non hanno un limite individuale:
  l'architettura non associa ancora agenti a nodi autenticati. La challenge
  consumata o il nonce di una richiesta firmata oltre il limite non sono
  riutilizzabili. Un blocco globale puo negare servizio anche ai nodi legittimi.
- Lo stato dei limiti e persistente, con una sola riga globale e righe solo
  per nodi realmente autenticati. L'audit conserva al massimo gli ultimi 1024
  eventi, senza dati della richiesta; gli eventi wire non attribuiscono
  identita dichiarate ma non provate. Il primo superamento produce un evento
  anonimo, non uno per ogni rifiuto.
  Non e un archivio di audit durevole o anti-manomissione.
- Ogni apertura limita SQLite a 16384 pagine; database gia piu grandi e
  errori di scrittura, lock, clock o storage negano l'accesso. Il timeout di
  attesa del lock SQLite e 2 secondi, per tollerare burst di avvii concorrenti
  senza attese indefinite. A ogni ammissione si eliminano a lotti
  challenge e credenziali scadute e i nonce delle sole credenziali scadute,
  mai i nonce ancora necessari alla protezione anti-replay. Il limite riguarda
  il database principale, non sostituisce quota e monitoraggio del filesystem
  per journal, file temporanei, backup e spazio disponibile.

Tutti i processi devono usare lo stesso database e la stessa directory
protetta; percorsi hard link diversi o sostituzione/rimozione dei file di lock
non sono supportati. Il comando usa il percorso canonico quando possibile;
directory e lock devono essere accessibili solo all'utenza fidata. Le API
Rust locali sono un confine amministrativo e non applicano l'ammissione
globale o i lock del comando: un altro trasporto deve applicare controlli
equivalenti. Le soglie sono fisse, non dimensionate per produzione.

L'applicazione ospitante e il confine di fiducia: deve proteggere processo,
database e directory (inclusi journal/backup), chiavi private e trasporto
autenticato e cifrato, e impedire ai chiamanti non privilegiati di accedere
alle API amministrative o al database. Il clock di sistema deve essere
affidabile e non arretrare: non esiste protezione contro rollback dell'orologio
o ripristino di vecchi backup SQLite, che possono riabilitare credenziali o
nonce e ripristinare vecchi limiti. Le API Rust non limitano la dimensione
delle richieste. La gestione storage, il monitoraggio, questi aspetti, la gestione
del provisioning e del canale ALE richiedono progettazione e audit separati:
non collegare il prototipo alla produzione. Le prove del comando sono
interoperabilita simulate con il formato wire ALE; non attestano un account
SSH forzato, un database live protetto, raggiungibilita di rete o collaudo
end-to-end.

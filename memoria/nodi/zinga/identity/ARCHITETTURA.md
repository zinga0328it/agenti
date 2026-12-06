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
- Le operazioni disponibili sul wire sono esclusivamente `challenge`,
  `authenticate`, `authorize` e `revoke`. Il comando non espone registrazione,
  revoca identita o revoca amministrativa di credenziali.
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
- Il processo fidato registra fuori banda con `Broker::register` l'identita e
  la chiave pubblica Ed25519; non sono ammessi nomi arbitrari o chiavi deboli.
  La registrazione non sostituisce una procedura autenticata di bootstrap.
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

## Persistenza e sicurezza

SQLite conserva chiavi pubbliche, hash SHA-256 delle credenziali casuali,
challenge, nonce consumati, scadenze, revoche e audit strutturato. L'audit
contiene solo evento, tempo e identita validata, mai firme, credenziali o
payload. Le transazioni `IMMEDIATE` serializzano autenticazione, replay,
rotazione e revoca anche tra connessioni; errori DB negano l'operazione.
Ed25519 e SHA-256 usano `ed25519-dalek` e `sha2`; la casualita proviene dal
sistema operativo, la credenziale viene azzerata alla distruzione e il suo
`Debug` e redatto.

L'applicazione ospitante e il confine di fiducia: deve proteggere processo,
database e directory (inclusi journal/backup), chiavi private e trasporto
autenticato e cifrato, e impedire ai chiamanti non privilegiati di accedere
alle API amministrative o al database. Il clock di sistema deve essere
affidabile e non arretrare: non esiste protezione contro rollback dell'orologio
o ripristino di vecchi backup SQLite, che possono riabilitare credenziali o
nonce. Non e presente audit anti-manomissione. I record crescono senza
retention automatica; sono necessari limiti, rate limiting, gestione storage,
monitoraggio e una politica di pulizia sicura prima di un uso operativo.
Le API non limitano la dimensione delle richieste. Questi aspetti, la gestione
del provisioning e del canale ALE richiedono progettazione e audit separati:
non collegare il prototipo alla produzione. Le prove del comando sono
interoperabilita simulate con il formato wire ALE; non attestano un account
SSH forzato, un database live protetto, raggiungibilita di rete o collaudo
end-to-end.

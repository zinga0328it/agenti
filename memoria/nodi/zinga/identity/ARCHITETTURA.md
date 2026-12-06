# Identity broker ZINGA

## Perimetro

`core/identity-broker` e una libreria Rust locale, non un servizio attivo.
Autentica identita di tipo `Node` o `Agent`, separate anche a parita di nome.
Non modifica configurazioni live, non implementa autorizzazioni operative,
policy di ruolo, associazione agente-nodo, trasporto o MCP. Autenticazione non
significa autorizzazione della presidenza o permesso di eseguire un incarico.

## Protocollo e interfaccia ALE

- Il processo fidato registra fuori banda con `Broker::register` l'identita e
  la chiave pubblica Ed25519; non sono ammessi nomi arbitrari o chiavi deboli.
  La registrazione non sostituisce una procedura autenticata di bootstrap.
- `challenge` genera un nonce casuale, valido cinque minuti. Il possessore
  della chiave privata firma `challenge_message`; `authenticate` verifica la
  firma e consuma atomicamente la challenge, rilasciando una credenziale casuale
  di 256 bit con scadenza esattamente dopo 12 ore.
- ALE integra `authorize_request`: il chiamante firma `request_message` con la
  stessa chiave, la credenziale, un nonce univoco di 32 byte e la richiesta.
  ALE deve definire una serializzazione canonica non ambigua comprendente
  destinatario, operazione, contesto e intero payload, e utilizzarla sia per
  la firma sia per l'esecuzione. Il risultato contiene identita e, nell'ultima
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
non collegare il prototipo alla produzione.

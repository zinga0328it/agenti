# ALE swarm: client identita ZINGA

## Nuovo incarico: dispatch simulazioni RAGNO

Implementato il tool MCP `swarm_dispatch_ragno_simulation` con input `job_id`
e `description`, dedicato alle sole simulazioni del worker RAGNO. L'agente
viene ricavato dal ruolo associato al job nel registro e accettato soltanto
se presente nel catalogo statico del worker; la destinazione si ricava dal
registro solo quando esiste un unico nodo RAGNO. Non essendoci una relazione
agent→nodo nello schema precedente, non e stata introdotta una nuova
assegnazione mutabile. Prenotazione/deduplicazione e audit sono persistiti
atomicamente in SQLite. Il protocollo JSON verifica ID, `simulated` e revoca
confermata; ogni esito incerto resta senza retry. Il trasporto di produzione
e SSH a comando fisso con verifica Ed25519 della host key; configurazione
locale esplicita, disabilitata per default. Test e integrazione MCP usano
esclusivamente un trasporto simulato; nessun collegamento reale a RAGNO o
modifica di servizi.

Incarico 2026-12-06: sviluppare un client Rust separato dal server MCP
attivo, per il broker pubblicato su `pc_zinga_identity`. Il broker e una
libreria locale, non un servizio di rete; il collegamento richiede un
adattatore ZINGA e un protocollo concordato, non ancora distribuiti.

## Confini e utilizzo

`core/swarm/src/zinga.rs` e una libreria client per l'identita ALE, non un
server, un endpoint MCP o un gate collegato ai job. Il chiamante fornisce
identita e chiave applicativa Ed25519 gia registrate fuori banda, un trasporto
fidato e l'intera richiesta canonica; deve eseguire esattamente i campi
autorizzati. `Client::authenticate` ottiene la credenziale; `authorize`
contatta sempre ZINGA, verifica l'identita restituita e non fornisce un
successo offline. Un successo prova soltanto l'identita: non sostituisce
policy, lock o autorizzazione della presidenza.

Il precedente `IdentityProvider` locale e uno stub dimostrativo separato,
non verifica ZINGA, non implementa scadenza reale e **non e un gate di
accesso**. Il nuovo client non lo sostituisce implicitamente e non intercetta
i tool MCP esistenti: l'integrazione dei punti di accesso richiede un lavoro
esplicito e una revisione. La chiave applicativa deve essere protetta e
provisionata fuori Git; e distinta dalla chiave SSH.

## Trasporto proposto

Una connessione OpenSSH per scambio, su indirizzo IPv6 Yggdrasil `200::/7`,
utente e porta espliciti, senza configurazione SSH dell'utente, agente SSH,
forwarding o autenticazione interattiva. Sono ammessi solo algoritmi Ed25519
per chiave host e autenticazione SSH; occorrono file di identita e
`known_hosts` assoluti, provisioning fuori banda e file `known_hosts`
contenente solo le chiavi host ZINGA fidate. Verificare permessi e impronte
fuori banda; non usare wildcard o CA non autorizzate. La chiave SSH deve
essere non interattiva. Il comando remoto fisso e `zinga-identity-v1`:
su ZINGA va vincolato a un account/forced command dedicato, con privilegi
minimi e senza shell generica. Nessuna configurazione live e stata creata.

Il client chiude stdin, limita risposta e richiesta a 128 KiB e impone un
timeout complessivo; disconnessione, uscita non zero, risposta malformata,
rifiuto o timeout non concedono accesso. Dopo un errore il client elimina la
credenziale: non riprova automaticamente e richiede nuova autenticazione.
Il canale SSH deve proteggere anche la risposta: non sono previste firme
applicative delle risposte. Proteggere memoria, chiavi, host e processo;
non registrare frame, segreti, firme o payload nei log.

## Contratto wire v1 — proposta per ZINGA

Il broker `origin/pc_zinga_identity` a `dedb76c` **non implementa** questo
contratto. Prima dell'uso l'adattatore ZINGA deve implementarlo e sottoporlo
a revisione condivisa. Ogni processo riceve su stdin un oggetto JSON UTF-8
terminato da newline e risponde con un solo oggetto JSON terminato da newline
su stdout; EOF termina la richiesta. Dimensione massima frame: 131072 byte.
Non emettere log su stdout. Campi binari in hex; nonce e credenziale sono
32 byte, firma 64 byte. `identity` e `{"kind":"node"|"agent","name":"..."}`
con nome ASCII alfanumerico, `_` o `-`, lunghezza 1-64.

| Richiesta | Risposta |
|---|---|
| `{"op":"challenge","identity":IDENTITY}` | `{"status":"challenge","identity":IDENTITY,"nonce":HEX,"expires_at":SECONDI}` |
| `{"op":"authenticate","identity":IDENTITY,"nonce":HEX,"expires_at":SECONDI,"signature":HEX}` | `{"status":"issued","credential":HEX,"expires_at":SECONDI}` |
| `{"op":"authorize","credential":HEX,"nonce":HEX,"request":HEX,"signature":HEX}` | `{"status":"authorized","identity":IDENTITY,"replacement":null}` oppure `replacement` con `credential` ed `expires_at` |
| `{"op":"revoke","credential":HEX,"nonce":HEX,"signature":HEX}` | `{"status":"revoked"}` |

Il rifiuto esplicito e `{"status":"rejected"}`; errori interni non devono
essere trasformati in successi. Il server valida schema, lunghezze e limiti,
ignora eventuali dati non fidati come comandi e non rivela i motivi sensibili.
`expires_at` e tempo Unix in secondi. Challenge valide al massimo 300 secondi;
il broker emette credenziali valide 43200 secondi e ruota solo durante
`authorize_request` nell'ultima ora. Il client controlla scadenza e limite
massimo, sostituisce la credenziale solo alla ricezione di una risposta valida
e la conserva solo in memoria; il clock dei due nodi deve essere affidabile.

La firma di challenge e Ed25519 su `identity-broker/challenge/v1\0`, poi
kind e nome, ciascuno prefissato da lunghezza unsigned big-endian a 64 bit,
nonce grezzo e scadenza signed big-endian a 64 bit. La firma richiesta e
Ed25519 su `identity-broker/request/v1\0 || SHA256(credential) || nonce ||
SHA256(request)` come nelle funzioni del broker. La richiesta canonica e
`ale/request/v1\0` seguita da destinatario UTF-8, operazione UTF-8, contesto
binario e payload binario, ciascuno con lunghezza unsigned big-endian a
64 bit; massimo complessivo 32768 byte. Stessi byte per verifica ed
esecuzione; il ricevente deve rifiutare encoding non canonici, operazioni
non consentite e richieste non destinate a lui.

Per `revoke`, il server deve ricostruire la richiesta canonica con destinatario
`zinga`, operazione `revoke_credential`, contesto e payload vuoti; verifica
firma, nonce e credenziale mediante `authorize_request`, quindi revoca
**solo** la credenziale autenticata, oppure la sostituta se la verifica ha
effettuato una rotazione. Risponde `revoked` solo dopo revoca riuscita. La
revoca amministrativa di altre credenziali o identita resta locale su ZINGA
e non viene esposta da questo client. La revoca e la verifica non sono una
transazione unica nell'API del broker: l'adattatore deve serializzarle ed
escludere l'uso concorrente della credenziale e della sostituta; su crash
o perdita della risposta l'esito remoto e incerto e va verificato
amministrativamente. `forget` elimina solo la copia locale, non revoca.

Nonce casuali distinti per richiesta, firma vincolata al contenuto e registro
transazionale dei nonce nel broker contrastano i replay. Un retry logico non
va reinviato con un nonce nuovo come se fosse exactly-once: il client non
effettua retry e il chiamante deve gestire idempotenza e risultato incerto.
La revoca e applicata alle verifiche successive, non annulla operazioni gia
autorizzate. La perdita di risposta durante rotazione invalida localmente la
vecchia credenziale e richiede nuova challenge.

## Limiti prima dell'uso reale

Servono adattatore ZINGA rivisto, bootstrap e pinning delle chiavi, isolamento
dell'account, protezione del database e backup del broker, clock affidabile,
retention, rate limiting, audit indipendente e collaudo SSH end-to-end.
L'adattatore temporaneo dei test non e un servizio distribuibile. Le prove
simulate non dimostrano raggiungibilita Yggdrasil, policy di firewall,
autorizzazioni SSH o sicurezza operativa.

## Relay MCP cross-database (2026-12-08)

Il DB ALE resta il relay durevole; il DB Lab conserva separatamente nodi,
agenti, binding e job RAGNO. Prima dell'invio il centralino risolve mittente e
destinatario in entrambi i registri e rifiuta un node ID presente in entrambi.
Outbox e inbox sono scritti atomicamente nel DB ALE con l'identificativo del
database proprietario; non vengono copiati o fusi i record d'identita. La
ricezione valida il nodo destinatario e legge la inbox; l'ACK aggiorna inbox e
outbox nella stessa transazione. `message_id` canonici opzionali rendono
idempotenti i retry; gli ACK ripetuti sono idempotenti. I messaggi legacy
restano leggibili e ACKabili dal DB locale.

I dispatch Lab conservano il risultato JSON completo, entro 64 KiB, nel DB del
job; il trasporto SSH accetta risposte fino a 48 KiB. `swarm_get_job_result`
restituisce risultato, stato Lab e campi completi disponibili del dispatch
RAGNO.

Questi cambiamenti hanno superato test locali con DB temporanei separati,
restart MCP e ACK/retry. Non provano l'esecuzione di un agente reale. Il branch
RAGNO esaminato definisce `ragno-swarm-worker` come simulatore; il dispatcher
MCP consente solo il check read-only `backend-project/hostname`. Il job
operativo osservato e' assegnato al progetto ALE-SWARM Lab, senza dispatch,
mentre il codice e il percorso autorizzato FiberSpider non sono disponibili
in questo checkout. L'analisi progettuale reale resta **NON VERIFICATA**;
nessuna simulazione e' stata usata come prova.

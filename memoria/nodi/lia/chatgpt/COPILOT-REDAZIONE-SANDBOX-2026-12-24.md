# Collaudo Copilot e redazione - 24 dicembre 2026

## Sandbox

Il servizio usa l'account ALE e il launcher Copilot richiede la sandbox.
La creazione dello user namespace richiesta dal launcher fallisce con
`Operation not permitted`: AppArmor limita gli user namespace non privilegiati.
Anche Bubblewrap fallisce; disattivare la sandbox o il controllo globale non
e' una correzione accettabile. Non e' stata applicata alcuna modifica al
sistema e la correzione deve ancora essere progettata e verificata.

## Redazione

Il sistema editoriale esistente contiene operazioni per elenco, bozza,
anteprima, pubblicazione e nota. Un test Rust mirato e i test SQL esistenti
sono passati usando un PostgreSQL temporaneo senza rete e senza dati di
produzione. I test coprono, tra l'altro, scadenze, versioni superate e
duplicati.

L'interfaccia MCP editoriale non e' ancora implementata. L'eseguibile
editoriale usa un'identita' di sistema distinta; la conferma in chat attuale
e' procedurale, non una prova indipendente dell'identita' del titolare.
L'anteprima esistente contiene un codice privato che non deve essere
restituito al client. Prima di integrare pubblicazione e note servono un
collegamento a privilegi minimi e un controllo dell'approvazione coerente
con questi vincoli.

## Stato operativo

La sessione segnalata risultava aperta durante la verifica. Non sono stati
eseguiti deploy, riavvii o modifiche ai dati di produzione. Il titolare ha
scelto di esaminare la richiesta in ChatGPT e autorizzare la pubblicazione
da terminale Termux via SSH. Il collegamento tra questa autorizzazione,
la versione esatta e l'operazione editoriale resta da implementare e testare.

## Aggiornamento sull'incarico segnalato

Alla verifica del 24 dicembre dopo le 11:34 UTC, il quarto incarico risulta
terminato alle 11:32:44 UTC con stato `done`, exit code 0 e risposta salvata;
la sessione e' aperta e disponibile. Non risultava un worker Copilot attivo
sotto il servizio. Il launcher usa stdin chiuso e `--no-ask-user`; il limite
di esecuzione del processo e' 30 minuti. Il codice di uscita non dimostra
che gli obiettivi richiesti siano stati completati: sandbox e integrazione
editoriale restano da correggere e verificare.

Nessun incarico duplicato, riavvio o deploy e' stato eseguito. Lia puo'
recuperare la risposta con `copilot_session_read` nella sessione esistente.

## Incidente durante la verifica LXD

Un mio comando informativo `lxc image list` ha attivato il demone LXD
tramite socket. All'avvio, LXD ha disabilitato la restrizione AppArmor sugli
user namespace e creato un override temporaneo. Questo cambiamento globale
e' stato un effetto collaterale non previsto del mio controllo, non una
correzione accettabile della sandbox.

La verifica successiva non ha rilevato istanze LXD. La restrizione user
namespace e' stata ripristinata a 1 e verificata. LXD e' stato configurato per
non disattivarla automaticamente; l'override temporaneo e' stato conservato
fuori dalla directory sysctl. Il servizio MCP e la sessione sono rimasti
attivi. La soluzione mirata della sandbox e il collaudo dopo il ripristino
restano aperti.

## Aggiornamento redazione locale

Nel sorgente locale e' stata preparata una migrazione aggiuntiva per registrare
in transazione il nonce, l'operazione e l'attore dichiarato. Il riutilizzo
concorrente dello stesso nonce viene rifiutato. La richiesta MCP di
pubblicazione restituisce uno stato di approvazione terminale necessaria e non
pubblica; la pubblicazione manuale resta separata.

Test unitari e test concorrenti su PostgreSQL temporaneo senza rete sono
passati; la migrazione non e' stata applicata in produzione. L'attore MCP
resta un'identita' dichiarata, non la prova dell'identita' del titolare.
Il collegamento ALE-SWARM al programma editoriale e la soluzione della
sandbox restano da realizzare e verificare prima di qualsiasi deploy.

## Separazione dei privilegi editoriali

E' stata preparata localmente una migrazione che separa il ruolo MCP
dall'editore: il ruolo MCP non puo' leggere la tabella delle bozze ne'
eseguire la funzione di pubblicazione. L'anteprima usa una vista dedicata.
La migrazione non e' stata applicata in produzione.

I test su PostgreSQL temporaneo senza rete hanno verificato i permessi,
elenco, bozza, anteprima, richiesta di pubblicazione, nota, rifiuto del
replay concorrente e controlli editoriali esistenti. La pubblicazione nel
test e' stata simulata nel database isolato, non tramite Termux o sul sito.
Restano da realizzare e collaudare il ponte ALE-SWARM, il provisioning
protetto e la correzione mirata della sandbox; nessun deploy eseguito.

## Ulteriore collaudo locale

Le scritture editoriali del ruolo MCP ora passano da funzioni che registrano
il nonce nella stessa transazione; l'accesso diretto alle funzioni editoriali
e' negato. La chiave di verifica non e' piu' selezionabile tramite ambiente:
il sorgente richiede un file protetto, il cui provisioning non e' stato fatto.

I test isolati hanno verificato permessi, firme alterate, conferme mancanti,
rollback e replay concorrente. La verifica della sandbox continua a fallire
con la restrizione AppArmor attiva. Il ponte ALE-SWARM non e' ancora stato
implementato; non e' stato eseguito alcun deploy ne' riavvio del servizio.

## Bridge e nuovo collaudo sandbox

Il sorgente locale ora include i cinque strumenti editoriali e un helper a
operazioni fisse. Bozze e note richiedono una proposta firmata, approvata,
non scaduta e legata ai dati esatti; la pubblicazione resta subordinata al
terminale. L'identita' verificata e' il nodo ALE condiviso, non la persona
in chat. Gli strumenti e l'helper non sono stati installati o attivati.

Test isolati verificano il contratto MCP, le firme, le approvazioni e il
database temporaneo. Non e' stato ancora eseguito un collaudo completo del
ponte con identita' di sistema, ZINGA e servizio effettivi.

Per la sandbox, Bubblewrap semplice funziona dentro un container limitato,
con AppArmor globale attivo. Tuttavia, un test della CLI con provider
fittizio esclusivamente locale mostra che `glob` fallisce ancora sul
montaggio `/proc` nel namespace PID annidato. La CLI termina con exit 0
anche se lo strumento fallisce: questo non costituisce un test superato.
La correzione della sandbox e il deploy restano aperti.

Un esperimento diagnostico successivo ha confermato che `glob` funziona
quando si rimuovono temporaneamente le maschere Docker su `/proc` nel solo
container di test. Questa opzione riduce una protezione e non e' stata
adottata ne' distribuita: serve prima una protezione equivalente verificata.
La restrizione AppArmor globale e' rimasta attiva e la sessione e' aperta.

## Coda comandi e isolamento

E' stata preparata localmente una coda che richiede la conferma esplicita
del comando esatto prima dell'esecuzione. Un intermediario limita le
richieste a ZINGA senza consegnare le chiavi del nodo al servizio isolato.
ZINGA attesta il nodo, non l'identita' della persona.

I test mirati e un collaudo completo senza rete sono passati, usando un
broker ZINGA simulato: approvazione, esecuzione, stato e audit sono stati
verificati. Non e' una verifica di ZINGA reale. La sessione esistente
risultava ancora aperta e non erano in corso incarichi.

Il nuovo percorso non e' attivo: restano da verificare la policy ZINGA
reale, gli accessi ai progetti, la continuita' della sessione e la sandbox.
Non sono stati effettuati deploy o riavvii del servizio.

Successivamente ZINGA reale ha autorizzato entrambe le richieste sintetiche
per la coda comandi e le sessioni Copilot; non e' stato eseguito alcun
comando tramite la coda reale. L'operatore ha chiesto di mantenere
disponibili tutti i progetti. Accessi, sessione nel nuovo account e
sandbox restano da collaudare prima dell'attivazione.

## Installazione parziale e prova reale

Sono stati installati l'account separato, l'helper, la coda protetta e lo
script di approvazione. Un collaudo con dati sintetici ha verificato il
percorso reale MCP isolato, ZINGA, approvazione, esecuzione e audit.
La sessione esistente e' ancora aperta e il tunnel non e' stato riavviato.

La coda non e' ancora collegata a Lia. Prima del passaggio restano da
garantire l'accesso sicuro a tutti i progetti, la continuita' della sessione
e il funzionamento della sandbox Copilot.

## Nuove verifiche di isolamento

Il sorgente ora blocca l'avvio isolato se ci sono sessioni occupate o task
in corso, senza modificarne lo stato. I test MCP verificano questo controllo.

Una prova con dati fittizi ha verificato dal server MCP la creazione e la
modifica di file con la CLI Copilot reale, usando un container ristretto
senza rete. La prova disabilitava la sandbox interna della CLI e usava
quella esterna del container: non dimostra l'equivalenza delle protezioni
e non e' stata attivata per i progetti reali.

## Flusso di verifica richiesto

Il flusso concordato e': Lia invia il lavoro a Copilot; Copilot modifica il
checkout locale e restituisce un report; il proprietario esamina report e
diff con Lia e poi lancia l'approvazione dalla propria sessione SSH.
Lo script `/usr/local/bin/aprova.sh ID` e la coda locale sono installati e
collaudati con una richiesta sintetica. Il tunnel MCP attivo non e' ancora
stato riconfigurato per esporre questi tool a Lia; quindi Lia non puo'
ancora creare una richiesta reale per l'approvazione SSH.

Il codice sorgente e' rimasto nel checkout locale, non e' stato pubblicato
su GitHub. Questo rapporto sanitizzato documenta stato e test; GitHub non
attiva il connettore sul server. L'esperimento Copilot usa un provider
sintetico e non ha inviato codice del progetto a GitHub Copilot.

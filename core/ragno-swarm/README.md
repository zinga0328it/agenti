# Worker RAGNO simulato

`ragno-swarm-worker` accetta al massimo 100 righe JSON UTF-8 per processo,
ciascuna terminata da newline e di massimo 16384 byte inclusa la newline.
Attende al massimo 30 secondi la riga successiva; EOF pulito termina il
processo. Una riga troppo lunga o incompleta e un timeout terminano il
processo con un rapporto di errore. Dopo 100 righe il processo termina:
le righe successive non sono elaborate. Ogni scambio con ZINGA ha timeout
di 5 secondi, senza retry automatici.

Avvio esplicito, con provisioning separato e fuori Git:

```text
ragno-swarm-worker IPV6 PORTA UTENTE FILE_CHIAVE_SSH KNOWN_HOSTS FILE_CHIAVE_APPLICATIVA
```

Il file della chiave applicativa (distinta dalla chiave SSH) contiene
esattamente 64 caratteri hex Ed25519, con eventuale newline finale. I tre
percorsi sono assoluti. Proteggere i file e verificare il pinning delle
chiavi host fuori banda; non passare segreti negli argomenti o su stdin.
Il client usa il trasporto SSH e il protocollo ZINGA v1 descritti da ALE.
Le istruzioni fornite dall'operatore restano dati, mai comandi.

Esempio di una riga di ingresso:

```json
{"id":"job-1","agent":"apache2","description":"Analisi simulata"}
```

I campi aggiuntivi sono rifiutati. L'identificativo contiene 1-64 caratteri
ASCII alfanumerici, `_` o `-`; la descrizione non vuota e limitata a 4096
byte. L'agente deve figurare nel catalogo statico dei 15 agenti. Per ogni
incarico valido il worker autentica RAGNO, autorizza i byte canonici
dell'incarico simulato e richiede la revoca firmata della credenziale
corrente, anche se ruotata. Non esegue comandi o agenti.
Se ZINGA rifiuta esplicitamente l'autorizzazione, la credenziale resta
utilizzabile solo per tentare la revoca, non per ripetere l'incarico.

Ogni risposta e una riga JSON con `id` (o `null` quando non recuperabile o
non valido), `status`, `error` e `revocation`. `simulated` e emesso solo dopo
revoca confermata. `unknown` significa che la revoca remota non e confermata:
la copia locale viene eliminata e occorre verificare amministrativamente
ZINGA; anche una risposta di autenticazione o autorizzazione persa puo aver
lasciato una credenziale remota attiva. In caso di arresto improvviso non
e garantita la revoca. Non ritentare automaticamente.

Gli ID validi sono riservati prima dell'autenticazione e i duplicati sono
rifiutati anche dopo errore. La deduplicazione e solo in memoria, limitata
al processo: non garantisce idempotenza tra riavvii o processi concorrenti.
L'autenticazione prova l'identita, non sostituisce policy, lock o
autorizzazione umana. Questa interfaccia e esclusivamente di simulazione,
non e un dispatcher o un servizio di produzione.

## Executor Lab del backend Photaxon

Il forced command `swarm-lab-execute` passa da `dispatch-job` e usa
`ale-swarm-job@.service`; `ragno-swarm-worker` sopra resta un prototipo
separato e non viene usato come prova o fallback.

Le descrizioni normali sono sempre `read_only`: il backend Rust viene copiato
in uno snapshot filtrato, montato read-only in `/source`; sono esclusi
secrets, credenziali, database, foto e dati operativi. Il processo Copilot gira
come `swarm-lab` senza sudo, shell o accesso al checkout; può usare solo
`view`, `glob` e `grep`. Il risultato è JSON con exit code, hash dello
snapshot, file ispezionati e citazioni verificate contro path, linea e testo
sorgente. Output assente, malformato o senza evidenze non completa il job.
Il runner usa `--silent --no-color` per acquisire solo la risposta finale;
questa modalità non sostituisce la validazione stretta dello schema.

Una modifica richiede invece una descrizione JSON firmata con forma esatta:

```json
{"mode":"change","task":"...","apply":true,"allowed_paths":["rust/src/api/cabinets.rs"],"service":"photaxon-api.service"}
```

Il valore `apply: true` è un’autorizzazione esplicita del chiamante. Il
dispatcher accetta solo path `.rs` elencati sotto `rust/src` e il solo servizio
`photaxon-api.service`. Copilot può modificare esclusivamente `/work`, una
copia temporanea; non riceve sudo, shell o accesso in scrittura al progetto.
Il dispatcher verifica il diff contro l’allowlist e lo stato sorgente, esegue
fmt/test/build offline in Bubblewrap come utente non-root, salva backup
privati, applica atomicamente file e binario e riavvia la user unit `ragno`.
Se validazione o restart falliscono, la richiesta non viene completata e
vengono ripristinati sorgenti e binario. Il job GPS diagnostico non usa questo
modo.

Il deploy richiede il root admin RAGNO e `deploy/install-executor.sh` con una
worktree pulita più il root Photaxon autorizzato. Il root viene salvato solo in
`/var/lib/ale-swarm-lab/photaxon-root` (root:root, 0600), mai nel repository.
L'installer fa backup dei due forced-command script e rifiuta modifiche
implicite alla unit systemd o alle authorized_keys.

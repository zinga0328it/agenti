# Architettura dello sciame AAA

## Ruolo e confini

AAA ospita il gestionale Servicess e i relativi servizi dati/applicativi. Lo
sciame AAA è coordinato tramite il centralino MCP ALE esistente: non avvia un
secondo connettore, non apre listener e non invia incarichi direttamente al
database. Il broker ZINGA fornisce identità distribuite; l'enrollment resta
amministrativo e fuori banda.

Il ruolo `AAA` nel registro ALE è una dichiarazione di ruolo, non prova di
raggiungibilità, hardware o identità. Il tool `aaa_swarm_list_specialists`
espone il catalogo delle competenze; `aaa_swarm_plan_inventory` produce un
piano read-only auditato ma marcato `not_started`. L'esecuzione di un piano
richiede un executor/trasporto AAA autorizzato e non è simulata dal catalogo.

## Competenze

| Specialista | Perimetro iniziale | Limite |
|---|---|---|
| `aaa-postgresql` | Versione, stato cluster, readiness e metadati | Nessuna query applicativa o modifica senza backup e autorizzazione |
| `aaa-python` | Import, runtime e dipendenze del gestionale | Nessuna esecuzione su produzione; test in copia isolata |
| `aaa-yggdrasil` | Stato servizio/interfaccia e raggiungibilità | Nessun restart o modifica rete |
| `aaa-security` | Revisione sanitizzata e findings | Nessuna patch automatica |
| `aaa-backup` | Presenza/età e prove di restore | Nessuna sovrascrittura dei backup esistenti |
| `aaa-hardware` | CPU, memoria, storage e capacità | Nessuna modifica firmware/hardware |
| `aaa-services` | Unit attive e dipendenze systemd | Nessun restart/stop |
| `aaa-application` | Mappa sintetica API/componenti/dipendenze | Dati cliente e segreti esclusi |

## Snapshot read-only

Verificato il 2026-12-08 via SSH key-only: sistema Ubuntu 26.04, kernel
Linux 7.0.0, CPU x86_64 AMD Ryzen 5 3550H (4 core/8 thread), RAM circa 12 GiB
e filesystem root di circa 468 GB. Interfaccia e servizio Yggdrasil risultano
attivi. La sessione SSH read-only all'host ha funzionato; il collegamento SSH
diretto sull'interfaccia Yggdrasil è stato rifiutato. Non sono riportati
hostname, indirizzi, porte, username, path privati o fingerprint.

Servizi rilevati attivi: Apache2, API Dipendenti, servizi FTTH, servizi
Torciabook, Docker e Yggdrasil. Tre cluster PostgreSQL 17 risultano online;
il cluster predefinito `main` risulta down e non è stato avviato. `pg_isready`
sul socket/porta predefinita ha risposto accepting; non sono stati eseguiti
SELECT, dump, migrazioni o letture di righe.

Il runtime osservato è Python 3.14.4 e Flask 3.1.3. L'analisi AST dei file
Python top-level dell'API Dipendenti rileva Flask, python-dotenv, FPDF,
`sqlite3.connect` e moduli standard; non rileva connessioni PostgreSQL in
quei file. `psycopg2` 2.9.11 è installato nell'ambiente ma non compare negli
import top-level analizzati: la relazione fra i cluster PostgreSQL e il
gestionale non è ancora stabilita. Codex CLI 0.151.0 è installato; Codex
Security non è disponibile. I processi osservati includono Python/Uvicorn e
Yggdrasil, senza un daemon dedicato dello sciame AAA verificato.

## Esecuzione e audit

Ogni specialista riceve uno scope esplicito, accesso minimo e un incarico
tracciato tramite i job/messaggi già presenti nel centralino. Le azioni
iniziali sono esclusivamente read-only. Prima di qualsiasi modifica applicativa
o DB servono ambiente separato, dati sintetici/anonimizzati, backup verificato,
test e rollback. Privilegi amministrativi possono essere concessi solo a un
executor isolato per un'operazione autorizzata; non al processo orchestratore.

Ogni piano e ogni risultato devono essere registrati nell'audit ALE con ID
task, specialista, scope, timestamp, stato, esito e hash dei log; i log non
devono contenere dati cliente o credenziali. Il catalogo attuale pianifica e
audita soltanto, non esegue SSH, shell, SQL o modifiche remote.
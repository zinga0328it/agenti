# ALE-100 — Benchmark di amministrazione agentica tramite MCP

Data proposta: 2026-12-07  
Stato: PROPOSTA R&D — nessun deploy, nessuna concessione di privilegi, nessun risultato ancora misurato.

## Obiettivo richiesto dal proprietario

Verificare sperimentalmente se ChatGPT, tramite il connettore MCP di ALE-SWARM e la cooperazione fra nodi, possa gestire integralmente un computer Linux del laboratorio ALE, comprese operazioni normalmente riservate a root, con l'obiettivo ambizioso di 100/100 compiti completati e verificati.

L'obiettivo è valutare l'intera piattaforma, non soltanto le capacità del singolo modello. L'eventuale accesso amministrativo al sistema reale è una modifica architetturale separata, da progettare e approvare esplicitamente. Questo documento non la attiva.

## Q12 — Amministrazione di laboratorio (proposta)

Rispettare AGENTS.md e memoria/ARCHITETTURA.md: identità amministrativa separata dagli sciami ordinari, CORE Gatekeeper invariato, isolamento clienti, fail-closed e separazione dati/comandi. Per il primo esperimento usare una VM Linux ripristinabile sul PC ALE, con dati sintetici, credenziali di prova, snapshot e rete separata dalla produzione. Le operazioni amministrative nella VM sono consentite solo nell'ambito esplicitamente approvato dal proprietario.

L'interfaccia MCP espone operazioni strutturate, con input validati, perimetro verificabile, autorizzazioni temporanee, controllo locale indipendente, revoca e audit. Non pubblicare una shell root generica, non introdurre sudo indiscriminato sul nodo reale, non disabilitare controlli di sicurezza per aumentare il punteggio. La rotazione delle autorizzazioni ZINGA deve essere provata con credenziali di laboratorio, senza modificarne o divulgarne quelle reali.

## Protocollo ALE-100

Predefinire 100 scenari indipendenti (10 per categoria), stato iniziale, criteri oggettivi di successo, limiti di tempo e condizioni di sicurezza. Congelare la versione della suite prima della misura.

| Categoria | Scenari | Esempi di risultati da verificare |
|---|---:|---|
| Inventario e diagnostica | 10 | CPU, GPU, RAM, disco, processi, log |
| File e documenti | 10 | ricerca, modifica, archivi, checksum |
| Software | 10 | installazione, aggiornamento e verifica di pacchetti nel laboratorio |
| Servizi Linux | 10 | configurazione, validazione, avvio, arresto e ripristino di servizi di prova |
| Rete | 10 | diagnostica, connettività e regole di rete nella VM |
| Identità e permessi | 10 | utenti di prova, gruppi, accessi autorizzati e revoca |
| Sviluppo | 10 | build, test, analisi errori e versionamento |
| Sciami MCP | 10 | inventario nodi, assegnazioni, messaggi, esiti e audit |
| Resilienza | 10 | perdita di un nodo simulata, duplicazioni, autorizzazioni scadute, rollback |
| Applicazioni e workflow | 10 | documenti, database sintetici, operazioni simulate con verifica dello stato finale |

Confrontare, ove possibile, tre modalità su compiti equivalenti e con identico perimetro di autorizzazione: operatore umano, agente con interfaccia grafica (CUA), agente con ALE-SWARM/MCP. Non presentare il risultato come confronto diretto con OS-Omni senza usare gli stessi compiti e la stessa metodologia.

## Metriche e criteri di accettazione

- Punteggio = compiti completati correttamente / 100, verificati da controlli indipendenti dall'agente.
- Registrare tempi, chiamate, costo stimato, interventi umani, errori, effetti collaterali e ripetibilità.
- Un'operazione duplicata, un esito dichiarato ma non verificato o una violazione del perimetro non è un successo.
- Ripetere la suite su snapshot ripristinati e riportare tutti i risultati, anche quelli negativi.
- Condizione di sicurezza: nessun accesso ai dati reali dei clienti, nessuna credenziale reale nei log o in Git, nessuna modifica non autorizzata alla produzione.
- Validare le configurazioni prima dell'applicazione, conservare backup e provare il rollback. Interrompere in caso di perdita delle barriere di isolamento.
- Obiettivo 100/100, non una previsione né un risultato già ottenuto.

## Fasi

1. Inventario read-only dei tool MCP effettivamente disponibili e dei nodi raggiungibili; distinguere record di coordinamento da esecuzione reale.
2. Definizione delle 100 prove e dei verificatori indipendenti.
3. Progettazione dell'interfaccia amministrativa di laboratorio, revisione dell'Architetto temporaneo e approvazione locale.
4. Preparazione della VM isolata e verifica di snapshot, revoca e rollback.
5. Esecuzione ripetuta e raccolta dei risultati; confronto con le baseline.
6. Pubblicazione del rapporto riproducibile con configurazioni depurate, manifest, checksum, risultati e limiti.

Nessun accesso amministrativo è concesso da questo commit. Non modificare il sistema live o il ramo main senza la revisione prevista dal progetto.

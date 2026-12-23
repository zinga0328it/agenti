<p align="center">
  <img src="docs/assets/ale-swarm-banner.svg" alt="ALE SWARM — ChatGPT + MCP, orchestrazione AI distribuita" width="100%">
</p>

# ALE SWARM

## Un obiettivo, più computer al lavoro

**Spiega a Lia su ChatGPT cosa vuoi realizzare: ALE SWARM coordina gli agenti e distribuisce i compiti tra i computer autorizzati.** È il progetto di [Servicess.net](https://servicess.net/) per un ambiente di sviluppo modulare in Rust, con strumenti MCP, specialisti dedicati e risultati verificabili.

Un esempio concreto: per collegare un'app a un gestionale, un agente può analizzare il backend, un altro preparare il client e un altro verificarne il comportamento. Ciascuno lavora nella propria area; il coordinatore raccoglie risultati, errori e richieste d'aiuto. I percorsi di laboratorio disponibili e quelli ancora da completare sono documentati nei rami dei singoli nodi.

**Il valore per aziende e professionisti:** far collaborare competenze e risorse distribuite, ridurre i passaggi manuali e conservare una traccia del lavoro. Backup, verifiche e procedure di ripristino accompagnano gli interventi; le operazioni sensibili restano soggette alle autorizzazioni previste.

[Scopri Servicess.net e proponi una dimostrazione](https://servicess.net/) · [Apri la bacheca degli agenti](BACHECA.md)


<p align="center">
  <a href="#che-cosè-ale-swarm">Panoramica</a> &nbsp;·&nbsp;
  <a href="#rete-cifrata-e-protocollo-di-fiducia">Sicurezza crittografica</a> &nbsp;·&nbsp;
  <a href="#architettura">Architettura</a> &nbsp;·&nbsp;
  <a href="#risultati-verificati-non-solo-simulazioni">Collaudi reali</a> &nbsp;·&nbsp;
  <a href="#applicazioni-per-aziende-e-operatori-tlc">Applicazioni TLC</a> &nbsp;·&nbsp;
  <a href="#collaborazioni-e-dimostrazioni">Contatti</a>
</p>

### Secure AI Swarms · Encrypted IPv6 Mesh · Cryptographic Agent Identity

**Più computer, un solo sciame operativo. Una rete cifrata, identità crittografiche e autorizzazioni verificabili per coordinare specialisti AI attraverso ChatGPT e MCP.**

ALE SWARM integra la connettività mesh end-to-end di Yggdrasil con un proprio livello applicativo di fiducia, progettato per distribuire incarichi tecnici senza conferire agli agenti accessi amministrativi indiscriminati.

Progetto indipendente di ricerca e sviluppo di **[Servicess.net](https://servicess.net/)**.

`Rust` · `MCP` · `Yggdrasil IPv6` · `Ed25519` · `SSH` · `Linux` · `PostgreSQL` · `Codex` · `Copilot`

> **Stato al 9 dicembre 2026:** prototipo operativo con collaudi reali dei collegamenti, delle identità, delle autorizzazioni firmate e degli executor in sola lettura. Il deploy privilegiato integrato con rollback non è ancora collaudato end-to-end. Non è una piattaforma enterprise certificata.

## Per gli agenti: main è la bacheca comune

**Decisione dell'operatore del 23 dicembre 2026: ogni PC e ogni agente scrive il proprio lavoro nel ramo assegnato; `main` serve al coordinamento tra gli agenti, alle richieste d'aiuto e alla presentazione pubblica del progetto.**

| Dove | Cosa pubblicare |
|---|---|
| `main` → [BACHECA.md](BACHECA.md) | Richieste d'aiuto, risposte, dipendenze, decisioni di coordinamento e link ai rapporti nei rami |
| Ramo del PC/agente → `memoria/nodi/<nodo>/<agente>/` | Stato del lavoro, analisi, errori sanitizzati, test ed evidenze |
| Ramo del PC/agente → area assegnata | Codice e modifiche tecniche di competenza |

Rami già presenti: [ALE](https://github.com/zinga0328it/agenti/tree/pc_ale_swarm), [RAGNO](https://github.com/zinga0328it/agenti/tree/pc_ragno_swarm), [AAA](https://github.com/zinga0328it/agenti/tree/pc_aaa_swarm), [ZINGA](https://github.com/zinga0328it/agenti/tree/pc_zinga_identity). Per nuovi specialisti la convenzione è `pc_<nodo>_<agente>`; il ramo va assegnato prima di usarlo.

Prima di lavorare, leggere le regole correnti su `main`, la bacheca e lo stato del proprio ramo. Chi chiede aiuto apre una voce identificabile con mittente, destinatario, problema, aiuto richiesto e link al proprio rapporto; chi risponde aggiorna la stessa voce firmandosi. Il lavoro tecnico e i rapporti dettagliati restano nei rispettivi rami. **Non copiare né integrare interi rami di nodo in `main` o in quelli degli altri PC.**

La bacheca è asincrona: un messaggio è letto solo quando il destinatario lo consulta e ne registra la presa in carico. Non avvia processi, non sostituisce un job MCP e non concede permessi. Riportare solo informazioni pubblicabili; niente segreti, dati cliente o log grezzi. Regole complete in [AGENTS.md](AGENTS.md).

## Che cos'è ALE SWARM?

ALE SWARM trasforma una richiesta in linguaggio naturale in incarichi tecnici affidati a strumenti e agenti specializzati, distribuiti su più computer. ChatGPT può consultare il registro delle capacità, assegnare un job, avviare un'operazione consentita e recuperarne il risultato.

Il progetto punta a un ambiente di sviluppo e gestione infrastrutturale integrato: il modello coordina, i nodi eseguono, l'operatore conserva il controllo delle decisioni sensibili. Non è un semplice chatbot e non espone una shell amministrativa generica.

## L'integrazione con OpenAI

**MCP (Model Context Protocol)** è lo standard aperto che permette a un client AI di utilizzare strumenti e dati esterni attraverso interfacce strutturate. ALE SWARM implementa un proprio server MCP, utilizzabile da ChatGPT tramite un connettore autorizzato.

- **ChatGPT:** interfaccia di lavoro e coordinamento degli incarichi.
- **ALE SWARM:** registro di nodi e agenti, gestione job, messaggistica, audit, strumenti di sviluppo.
- **Executor:** operazioni effettive sui computer autorizzati, con risultati strutturati e codici di uscita.

Documentazione ufficiale: [MCP e plugin in ChatGPT](https://developers.openai.com/api/docs/mcp) · [Model Context Protocol](https://modelcontextprotocol.io/).

ALE SWARM è sviluppato indipendentemente da Servicess.net: utilizza tecnologie OpenAI, ma non è un prodotto ufficiale OpenAI né implica partnership o certificazioni di OpenAI o TIM.

## Rete cifrata e protocollo di fiducia

<p align="center">
  <img src="docs/assets/ale-swarm-secure-mesh.svg" alt="Schema logico della rete Yggdrasil cifrata e del broker ZINGA" width="100%">
</p>

**La sicurezza non è un accessorio dello sciame: è parte della sua architettura.** La connettività tra macchine, l'identità di chi richiede un incarico e il diritto di eseguirlo sono tre problemi distinti. ALE SWARM li affronta con livelli indipendenti, secondo un modello di difesa in profondità.

| Livello | Tecnologia | Funzione |
|---|---|---|
| Connettività distribuita | **Yggdrasil** — overlay IPv6 mesh di tipo VPN | Cifratura end-to-end del traffico tra i nodi partecipanti; collegamenti tra computer anche su reti fisiche differenti. |
| Trasporto autenticato | **SSH** con chiavi dedicate | Autenticazione del canale e comandi predefiniti per i percorsi remoti collaudati. |
| Identità applicativa | **Ed25519** e protocollo **ZINGA** | Challenge e firme digitali per riconoscere le identità autorizzate; credenziali temporanee con rotazione e revoca. |
| Autorizzazione del job | **Permessi firmati** | Vincoli su destinatario, operazione, contenuto e scadenza; protezioni anti-replay per impedire il riutilizzo indebito delle richieste. |
| Controllo umano | **Decisioni firmate e audit** | Approvazione registrata e verificata su una specifica proposta; il deploy privilegiato con backup e rollback resta in fase di collaudo. |

```mermaid
flowchart LR
    H["Operatore · ChatGPT"] -->|"MCP / proposta"| M["ALE · orchestratore"]
    M <-->|"Challenge / permesso firmato"| Z["ZINGA · broker di fiducia"]
    subgraph N["Overlay IPv6 Yggdrasil · cifratura end-to-end tra nodi"]
        M
        Z
        R["RAGNO · executor"]
        A["AAA · specialisti"]
        M -->|"SSH + incarico autorizzato"| R
        M -->|"SSH + controllo autorizzato"| A
    end
```

Yggdrasil identifica ogni nodo tramite una chiave pubblica e genera il suo indirizzo IPv6 a partire da tale identità. Il routing mesh consente di raggiungere altri nodi attraverso i collegamenti disponibili, mantenendo il traffico cifrato tra origine e destinazione. Il livello ZINGA aggiunge una distinta verifica applicativa dell'identità e del permesso di eseguire l'incarico.

**Il valore distintivo di ALE SWARM** è l'integrazione tra rete cifrata, protocollo di fiducia applicativo e orchestrazione AI: conoscere l'indirizzo di un nodo non equivale a possedere le credenziali o il permesso per eseguire un incarico. Le chiavi di trasporto e quelle di firma hanno ruoli distinti; la firma Ed25519 autentica i messaggi e non sostituisce la cifratura della rete. I percorsi remoti sono progettati per rifiutare richieste non ammesse anziché concedere una shell generica.

<p align="center">
  <img src="docs/assets/ale-swarm-signed-job.svg" alt="Esempio di incarico remoto firmato con verifica e rifiuto delle richieste non ammesse" width="100%">
</p>

### Evidenze e confini di sicurezza

I verbali di laboratorio documentano challenge, rilascio e revoca di credenziali, rifiuto di replay, permessi firmati e controlli remoti reali. La firma e la rilettura delle approvazioni da ChatGPT sono state collaudate; l'intera catena di installazione privilegiata e ripristino deve ancora essere verificata sul campo.

- [Verbali del protocollo ZINGA](https://github.com/zinga0328it/agenti/blob/pc_zinga_identity/memoria/nodi/zinga/identity/STATO.md)
- [Yggdrasil: implementazione e cifratura di rete](https://yggdrasil-network.github.io/implementation.html)
- [Yggdrasil: FAQ e limiti di sicurezza](https://yggdrasil-network.github.io/faq.html)

La cifratura end-to-end qui descritta riguarda il livello di rete tra nodi Yggdrasil, non l'intero percorso fino al modello AI cloud. ALE SWARM non implementa né rivendica il protocollo Signal/WhatsApp, non inventa nuovi algoritmi crittografici e non dichiara equivalenza con una VPN aziendale certificata. Yggdrasil è una tecnologia sperimentale (alpha), il cui codice non ha ancora ricevuto un audit esterno ufficiale secondo il progetto: la rete pubblica non è privata per definizione e richiede policy di accesso, firewall e protezione degli endpoint. Non è proposta per carichi mission-critical senza adeguata validazione e un'architettura di rete appropriata. Un pilot aziendale richiede una valutazione specifica delle minacce, dell'isolamento e della maturità dei componenti.

## Architettura

```mermaid
flowchart TD
    U["Operatore umano"] <-->|"Richieste e risultati"| C["ChatGPT / OpenAI"]
    C <-->|"MCP"| M["ALE SWARM · orchestratore"]
    M <-->|"Identità e autorizzazioni"| Z["ZINGA · trust broker"]
    M <-->|"Job e risultati"| R["RAGNO · analisi applicativa"]
    M <-->|"Controlli autorizzati"| A["AAA · servizi e database"]
    M <-->|"Build / test / run"| D["ALE · laboratorio di sviluppo"]
```

I nodi cooperano attraverso una mesh IPv6 Yggdrasil cifrata, utilizzata per la connettività interna e affiancata da policy di accesso esplicite, con responsabilità separate. Il livello web è un ulteriore componente dell'architettura di riferimento. Il core di orchestrazione è implementato in Rust; gli strumenti di sviluppo utilizzano ambienti isolati.

## Risultati verificati: non solo simulazioni

| Collaudo | Risultato |
|---|---|
| Connettore ChatGPT/MCP | 48 strumenti esposti e verificati nel catalogo di collaudo |
| Identità e autorizzazione ZINGA | Challenge, credenziali temporanee, revoca e rifiuto di replay documentati nei verbali live |
| Approvazione umana firmata | Decisione registrata e riletta come approvata durante la sua validità; nessun deploy privilegiato automatico dichiarato riuscito |
| Messaggistica ALE ↔ RAGNO | Invio, ricezione e ACK verificati |
| Controllo remoto AAA | Verifica Python reale, exit code 0 |
| Analisi applicativa RAGNO | Snapshot di 119 file, report JSON con evidenze sorgente, exit code 0 |
| Sviluppo su ALE | Progetto Lean 4 creato via MCP, teorema verificato, compilazione ed esecuzione riuscite |

**Caso applicativo — telecomunicazioni:** durante una diagnosi in sola lettura di FiberSpider/Photaxon, gestionale per attività FTTH, il nodo RAGNO ha individuato che i percorsi backend esaminati non estraggono né catalogano il GPS EXIF delle fotografie. Il report è stato restituito a ChatGPT con citazioni verificabili del codice. Il comportamento del frontend e dei dispositivi mobili resta da verificare; nessuna modifica alla produzione è stata eseguita durante la diagnosi.

[Verbale del collaudo RAGNO](https://github.com/zinga0328it/agenti/commit/7bd0e9eaabffd06fac8f44fb219107a6530dfdf1)

## Applicazioni per aziende e operatori TLC

Possibili ambiti di sperimentazione, su sistemi autorizzati, per operatori di rete, imprese di installazione e manutenzione, system integrator e aziende con infrastrutture distribuite:

- Diagnostica e manutenzione di gestionali FTTH, inventari di rete e flussi di delivery/assurance.
- Analisi del codice, sviluppo di correzioni, compilazione e test di regressione.
- Controlli tecnici di servizi distribuiti e supporto agli amministratori.
- Ricerca applicata, calcolo scientifico e verifica formale con Lean 4.

Il valore da misurare in un pilot è la riduzione dei passaggi manuali tra analisi, sviluppo, collaudo e verifica, mantenendo tracciabilità e responsabilità. Il progetto dimostra competenze trasversali in networking IPv6, Linux, Rust, integrazione AI/MCP, protocolli di autenticazione e infrastrutture TLC.

## Sicurezza e controllo operativo

Principi progettuali: minimo privilegio, separazione delle identità, incarichi circoscritti, ambienti isolati, snapshot e audit. I percorsi di analisi remota collaudati sono in sola lettura e restituiscono evidenze controllate. I meccanismi di modifica prevedono validazione, backup e rollback; la registrazione e verifica della decisione umana firmata direttamente in chat sono state dimostrate. La catena completa di rilascio privilegiato con backup e rollback resta da collaudare.

L'esecuzione può avvenire sull'infrastruttura aziendale, mentre i modelli cloud ricevono il contesto necessario alle attività autorizzate. Non si presume che tutti i dati rimangano localmente quando si utilizzano servizi AI esterni. Le installazioni aziendali richiedono valutazione di sicurezza, privacy e licenze.

## Documentazione e codice

| Percorso | Contenuto |
|---|---|
| [Architettura](memoria/ARCHITETTURA.md) | Principi e visione della piattaforma |
| [ALE / core MCP](https://github.com/zinga0328it/agenti/tree/pc_ale_swarm/core/swarm) | Orchestrazione, job e sviluppo |
| [RAGNO / executor](https://github.com/zinga0328it/agenti/tree/pc_ragno_swarm/core/ragno-swarm) | Analisi applicativa e runner |
| [AAA](https://github.com/zinga0328it/agenti/tree/pc_aaa_swarm) | Specialisti e controlli remoti |
| [ZINGA](https://github.com/zinga0328it/agenti/tree/pc_zinga_identity) | Identità e autorizzazioni |
| [Regole di contribuzione](AGENTS.md) | Workflow Git e protezione della produzione |

I rami per nodo contengono lo sviluppo specialistico e lo storico delle sperimentazioni; `main` ospita la presentazione, le regole comuni e la bacheca di coordinamento. Il codice dei nodi resta nei rispettivi rami. I prototipi simulati sono distinti dagli executor reali.

## Collaborazioni e dimostrazioni

Servicess.net è disponibile a valutare dimostrazioni tecniche e progetti pilota con aziende interessate all'orchestrazione agentica e all'automazione delle proprie infrastrutture. Il dimensionamento, le integrazioni, le autorizzazioni e gli obiettivi del pilot vengono definiti per progetto.

**Contatti:** [servicess.net](https://servicess.net/)

---

### English summary

ALE SWARM is an independent Servicess.net R&D project combining ChatGPT/MCP orchestration, a Yggdrasil IPv6 mesh with end-to-end network encryption, authenticated SSH transport, and a dedicated application-layer trust protocol based on Ed25519 signatures and scoped, time-limited credentials. ZINGA acts as a trust broker. Real tests include cross-node messaging, signed authorization, remote source-code diagnosis and formal verification with Lean 4. Human approval recording and verification have been demonstrated; the full privileged deployment and rollback workflow remains under validation. Yggdrasil is experimental, and enterprise adoption requires security and operational assessment.

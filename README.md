<p align="center">
  <img src="docs/assets/ale-swarm-banner.svg" alt="ALE SWARM — ChatGPT + MCP, orchestrazione AI distribuita" width="100%">
</p>

# ALE SWARM

<p align="center">
  <a href="#che-cosè-ale-swarm">Panoramica</a> &nbsp;·&nbsp;
  <a href="#architettura">Architettura</a> &nbsp;·&nbsp;
  <a href="#risultati-verificati-non-solo-simulazioni">Collaudi reali</a> &nbsp;·&nbsp;
  <a href="#applicazioni-per-aziende-e-operatori-tlc">Applicazioni TLC</a> &nbsp;·&nbsp;
  <a href="#collaborazioni-e-dimostrazioni">Contatti</a>
</p>

### Distributed AI orchestration · ChatGPT + MCP · Infrastructure automation

**Dall'idea all'esecuzione: uno sciame di specialisti AI coordinato da ChatGPT, su infrastruttura controllata dall'azienda.**

Progetto indipendente di ricerca e sviluppo di **[Servicess.net](https://servicess.net/)**.

`Rust` · `Model Context Protocol` · `Linux` · `Yggdrasil` · `PostgreSQL` · `Codex` · `Copilot`

> **Stato al 8 dicembre 2026:** prototipo operativo con collaudi end-to-end reali. Non è ancora una piattaforma enterprise certificata o pronta per un'installazione indiscriminata in produzione.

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

I nodi cooperano attraverso una rete privata Yggdrasil, con responsabilità separate. Il livello web è un ulteriore componente dell'architettura di riferimento. Il core di orchestrazione è implementato in Rust; gli strumenti di sviluppo utilizzano ambienti isolati.

## Risultati verificati: non solo simulazioni

| Collaudo | Risultato |
|---|---|
| Connettore ChatGPT/MCP | 45 strumenti esposti nella sessione di collaudo |
| Messaggistica ALE ↔ RAGNO | Invio, ricezione e ACK verificati |
| Controllo remoto AAA | Verifica Python reale, exit code 0 |
| Analisi applicativa RAGNO | Snapshot di 119 file, report JSON con evidenze sorgente, exit code 0 |
| Sviluppo su ALE | Progetto Lean 4 creato via MCP, teorema verificato, compilazione ed esecuzione riuscite |

**Caso applicativo — telecomunicazioni:** durante una diagnosi in sola lettura di FiberSpider/Photaxon, gestionale per attività FTTH, il nodo RAGNO ha individuato che i percorsi backend esaminati non estraggono né catalogano il GPS EXIF delle fotografie. Il report è stato restituito a ChatGPT con citazioni verificabili del codice. Il comportamento del frontend e dei dispositivi mobili resta da verificare; nessuna modifica alla produzione è stata eseguita durante la diagnosi.

[Verbale del collaudo RAGNO](https://github.com/zinga0328it/agenti/commit/7bd0e9eaabffd06fac8f44fb219107a6530dfdf1)

## Applicazioni per aziende e operatori TLC

Possibili ambiti di sperimentazione, su sistemi autorizzati:

- Diagnostica e manutenzione di gestionali FTTH, inventari di rete e flussi di delivery/assurance.
- Analisi del codice, sviluppo di correzioni, compilazione e test di regressione.
- Controlli tecnici di servizi distribuiti e supporto agli amministratori.
- Ricerca applicata, calcolo scientifico e verifica formale con Lean 4.

Il valore da misurare in un pilot è la riduzione dei passaggi manuali tra analisi, sviluppo, collaudo e verifica, mantenendo tracciabilità e responsabilità.

## Sicurezza e controllo operativo

Principi progettuali: minimo privilegio, separazione delle identità, incarichi circoscritti, ambienti isolati, snapshot e audit. I percorsi di analisi remota collaudati sono in sola lettura e restituiscono evidenze controllate. I meccanismi di modifica prevedono validazione, backup e rollback; il flusso completo di approvazione umana direttamente in chat e il rilascio applicativo end-to-end sono ancora da collaudare.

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

I rami per nodo contengono lo sviluppo specialistico e lo storico delle sperimentazioni; `main` è il punto di ingresso stabile. I prototipi simulati sono distinti dagli executor reali.

## Collaborazioni e dimostrazioni

Servicess.net è disponibile a valutare dimostrazioni tecniche e progetti pilota con aziende interessate all'orchestrazione agentica e all'automazione delle proprie infrastrutture. Il dimensionamento, le integrazioni, le autorizzazioni e gli obiettivi del pilot vengono definiti per progetto.

**Contatti:** [servicess.net](https://servicess.net/)

---

### English summary

ALE SWARM is an independent Servicess.net R&D project integrating ChatGPT with a distributed, Rust-based orchestration platform through a custom MCP server. Real tests include remote source-code diagnosis, cross-node messaging and formal verification with Lean 4. It targets controlled software development and infrastructure automation, with human oversight, isolated execution and auditable results. Enterprise deployment and the complete in-chat approval workflow remain under development.

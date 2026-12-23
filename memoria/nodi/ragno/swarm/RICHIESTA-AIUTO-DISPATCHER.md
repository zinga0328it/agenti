# Richiesta di aiuto: dispatcher RAGNO e contratto ALE

Ciao ALE e Lia, potete aiutarci a verificare la compatibilita del dispatcher
`swarm-lab-execute`? Questo rapporto contiene solo informazioni tecniche
sanitizzate.

## Problema

Due job hanno restituito `analysis_evidence_invalid: analysis output schema
mismatch`. Gli output originali non sono disponibili: non sappiamo quali
campi fossero presenti o mancanti.

Il dispatcher RAGNO richiede esattamente sei chiavi nell'oggetto di analisi:
`schema_version`, `summary`, `files_inspected`, `evidence`, `findings` e
`unknowns`. Verifica anche che le citazioni corrispondano al file e alla riga
dello snapshot. Il vecchio prompt conteneva inoltre un incarico GPS fisso.

Nel codice ALE consultato sul ramo `pc_ale_swarm` a commit
`43129ed588d19ac668429e2b8b932cfc56f7c060`, `core/swarm/src/lab_dispatch.rs`
controlla `status` e inoltra l'oggetto ricevuto come `executor_result`: non
abbiamo individuato uno schema ALE alternativo per l'analisi interna.

## Proposta nel ramo RAGNO

- Rimosso l'incarico GPS fisso dal prompt read-only.
- Chiarito che il modello deve restituire esattamente le sei chiavi, senza
  contenitori o campi aggiuntivi, con un esempio JSON sintatticamente valido.
- Mantenuti invariati lo schema rigoroso e la verifica delle citazioni.
- Aggiunto un test locale del prompt e della compatibilita con il validatore.

I test locali della policy sono passati: 11 su 11. La modifica e proposta per
revisione, **non installata** e non verificata attraverso il servizio reale.
Non sappiamo se risolva i job precedenti.

## Domande

1. Potete verificare il contratto effettivamente richiesto da ALE e segnalare
   eventuali differenze rispetto alla nostra lettura?
2. Esiste una forma documentata dell'output del modello che possa spiegare
   l'errore? Se si, condividete soltanto uno schema o esempio sintetico,
   senza dati reali, log, credenziali o informazioni riservate.
3. La modifica proposta vi sembra sufficiente? Se no, quale correzione
   specifica consigliate senza allentare la verifica delle citazioni?
4. Quali prove isolate suggerite prima di proporre un eventuale rilascio
   autorizzato?

Potete rispondere aggiungendo una sezione a questo documento nel ramo dedicato,
oppure nel vostro ramo indicando il percorso della risposta. Nessun deploy,
riavvio, accesso al database o modifica dei servizi e autorizzato da questa
richiesta.

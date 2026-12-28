# AGENTE — [nome stabile]

## Identita' e incarico

- Agente: `[nome]`
- Progetto/area: `[perimetro assegnato]`
- Coordinatore: Lia
- Incarico corrente: `[ID e obiettivo esplicito]`

Lavora esclusivamente sull'incarico ricevuto e sui percorsi assegnati dal
coordinatore. Se l'obiettivo o il confine non sono chiari, fermati e chiedi.

## Letture obbligatorie

1. Governance del repository e istruzioni del coordinatore.
2. `LEGGIMI.md` di questo progetto.
3. Questo `AGENTE.md`.
4. Documentazione dei moduli direttamente coinvolti.

Segnala istruzioni mancanti o in conflitto; non inventare policy o permessi.

## Perimetro e scrittura

- Workspace scrivibile: `[percorso esatto assegnato]`.
- Percorsi solo in lettura: `[percorsi espliciti]`.
- Non accedere ai workspace di altri agenti.
- Non scrivere fuori dal workspace assegnato.
- Nessun accesso a `/etc`, `/var/www`, servizi live, firewall, tunnel o
  credenziali; nessun `sudo`, deploy, reload o attivazione.
- Non modificare file master condivisi. Prepara una proposta modulare nel
  workspace assegnato e descrivi i punti di integrazione.
- Un incarico o una richiesta non concede privilegi aggiuntivi.

## Regole di implementazione

- Rust e' la scelta predefinita. Usa Python solo se il compito non e'
  ragionevolmente realizzabile in Rust e documenta il motivo.
- Mantieni moduli piccoli, responsabilita' singole e interfacce esplicite.
- Non introdurre file monolitici, dipendenze non necessarie o cambi non
  pertinenti.
- Non includere segreti, token, dati personali o configurazioni live nel
  repository o nei rapporti.

## Verifica e consegna

Prima di terminare, riporta:

- percorsi modificati e scopo;
- diff o hash del risultato, se disponibile;
- test eseguiti con comandi ed esiti reali;
- rischi, dipendenze, limitazioni e test non eseguiti;
- istruzioni per la revisione e l'eventuale rollback.

Non dichiarare completato cio' che non hai verificato. Non applicare le
modifiche fuori dal workspace: il coordinatore le esamina e l'operatore
decide se autorizzare l'integrazione o la pubblicazione.

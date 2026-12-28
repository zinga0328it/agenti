# LEGGIMI — [progetto o area]

## Scopo e proprietario

- Progetto/area: `[nome stabile]`
- Responsabile operativo: `[agente assegnato]`
- Coordinatore: Lia
- Workspace di sviluppo: `[percorso non-live]`
- Configurazioni/servizi live correlati: `[solo riferimenti, nessuna credenziale]`

## Istruzioni prima del lavoro

Leggere `AGENTE.md` e le istruzioni di governance del repository prima di
modificare file. L'agente puo' scrivere soltanto nel workspace assegnato; le
regole in questo documento non conferiscono accesso a file o servizi.

## Mappa dei moduli

| Modulo | Responsabilita' | Interfacce/dipendenze |
|---|---|---|
| `[percorso modulo]` | `[responsabilita' singola]` | `[dipendenze]` |

Preferire moduli indipendenti e file piccoli; documentare il motivo per ogni
eccezione. Non modificare un modulo di un altro agente.

## Sviluppo e test

- Linguaggio predefinito: Rust.
- Python: solo con motivazione documentata quando Rust non e' ragionevole.
- Build/test verificati: `[comandi esatti e prerequisiti]`.
- Controlli di sicurezza: `[controlli pertinenti]`.
- Dati di test: `[origine e classificazione; mai dati reali non autorizzati]`.

Questa sezione deve contenere comandi verificati per il progetto, non comandi
ipotizzati. Distinguere test locali da prove su sistemi reali.

## Limiti e integrazione

- Percorsi modificabili dall'agente: `[elenco preciso]`.
- Percorsi condivisi o live: `[sola lettura / proposta, specificare]`.
- Integrazione richiesta: `[modulo o revisore responsabile]`.
- Deploy/rollback: `[procedura documentata; l'agente non la esegue]`.
- Informazioni mancanti o non verificate: `[elenco]`.

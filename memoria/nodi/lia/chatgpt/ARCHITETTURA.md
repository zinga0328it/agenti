# Architettura del coordinatore di Lia

## Stato

Specificazione iniziale, in attesa di revisione dell'operatore. Non e' stato
creato o avviato un coordinatore Rust, non sono stati creati processi agenti e
non sono stati cambiati permessi Linux. Le istruzioni qui sotto sono obiettivi
architetturali, non attestazioni di funzionalita' gia' attive.

## Collocazione e responsabilita'

Il percorso previsto per il coordinatore e' `~/einstein/coordinatore/`, in una
cartella dedicata e distinta dai progetti e dai workspace degli agenti. La
cartella e il programma non sono ancora stati creati. Il codice del
coordinatore sara' Rust e modulare. Questo repository GitHub conserva la
specifica comune e i rapporti sanitizzati; non contiene credenziali o
configurazioni live.

Il coordinatore:

- riceve da Lia l'obiettivo e chiarisce requisiti mancanti prima di assegnare;
- legge le istruzioni e lo stato del progetto interessato;
- seleziona un agente specialista gia' assegnato a un solo perimetro;
- invia incarico, contesto minimo, percorso consentito e criteri di verifica;
- resta in sola lettura rispetto al workspace dell'agente;
- raccoglie diff, test, dipendenze, rischi e rapporto;
- mostra i risultati all'operatore e attende il suo controllo;
- dopo approvazione, integra o pubblica nei percorsi condivisi/live secondo
  un'operazione esplicita, limitata e verificata.

Il coordinatore non scrive direttamente nei file sorgente del progetto che
sono sotto la responsabilita' dell'agente. Se il lavoro richiede modifiche
ulteriori, assegna un nuovo incarico all'agente competente invece di alterarne
la cartella.

## Workspace e istruzioni

Ogni progetto o area specialistica ha un perimetro di lavoro stabile e isolato.
La radice assegnata contiene:

- `AGENTE.md`: identita', responsabilita', percorsi autorizzati, divieti e
  criteri di completamento dell'agente;
- `LEGGIMI.md`: contesto del progetto, mappa dei moduli, dipendenze, comandi
  di test verificati e istruzioni locali pertinenti.

L'agente legge entrambi prima di lavorare e puo' scrivere soltanto nel proprio
workspace assegnato. Non puo' leggere o modificare aree non necessarie,
cartelle di altri agenti o file live. Le istruzioni non concedono permessi:
il confine dovra' essere applicato anche dal sistema operativo prima di
attivare agenti autonomi.

La cartella `/etc/.../ISTRUZIONI-ALE/` puo' contenere documentazione specifica
del servizio, ma le configurazioni di lavoro restano in workspace non-live.
Gli agenti Apache, Cloudflare, nftables, Fail2Ban, Tor, Falco e SSH preparano
proposte modulari separate; non modificano i file master condivisi e non
applicano cambiamenti alla macchina.

## Flusso di un nuovo sito

1. Lia descrive il nuovo cliente e il risultato desiderato.
2. Il coordinatore sceglie un nuovo progetto isolato e assegna l'agente
   applicativo; le istruzioni del progetto definiscono stack, limiti e test.
3. L'agente sviluppa e verifica il progetto nel proprio workspace, senza
   accesso a `/var/www` o alle configurazioni live.
4. Agenti specialistici preparano, ciascuno nel proprio workspace, proposte
   separate per VirtualHost/porta Apache, tunnel Cloudflare e controlli di
   sicurezza richiesti. Le porte e i flussi devono rispettare le istruzioni
   locali e non diventano pubblici per effetto della sola proposta.
5. Il coordinatore controlla che i risultati rispettino i contratti, che i
   test dichiarati siano stati eseguiti e che il diff resti nel perimetro.
6. L'operatore controlla il lavoro e autorizza o rifiuta l'integrazione.
7. Solo dopo l'autorizzazione, il coordinatore applica i moduli infrastrutturali
   e pubblica il sito nella DocumentRoot dedicata. Prima del reload o
   dell'attivazione si eseguono i controlli di sintassi, i test previsti e si
   prepara il rollback.
8. Il coordinatore riporta esito, hash/diff, test, percorsi modificati e
   rollback; nessun esito non verificato viene indicato come riuscito.

## Scrittura e pubblicazione

| Area | Agente specialista | Coordinatore | Operatore |
|---|---|---|---|
| Workspace del progetto assegnato | Scrive nel solo perimetro assegnato | Sola lettura | Controlla il diff |
| Workspace degli altri agenti | Nessun accesso | Sola lettura | Controlla i risultati |
| `/etc`, servizi, firewall e tunnel live | Nessuna scrittura o sudo | Unico attore tecnico autorizzato dopo approvazione | Approva o rifiuta |
| `/var/www/clienti` e pubblicazione | Nessuna scrittura | Pubblica solo dopo approvazione | Approva o rifiuta |
| CORE/moduli condivisi | Propone in area isolata | Revisiona e inoltra al CORE Gatekeeper | Approva o rifiuta la promozione |

Per ora non viene concesso alcun nuovo permesso. La futura implementazione
dovra' dimostrare i confini con identita' Linux distinte, directory separate,
controlli di accesso verificabili e audit; un prompt o un file Markdown non e'
un controllo di sicurezza.

## Linguaggi e modularita'

Rust e' il linguaggio predefinito per il coordinatore, i servizi di supporto e
i moduli nuovi. Python e' ammesso soltanto quando il compito non e'
ragionevolmente realizzabile in Rust e la motivazione e' documentata.
Responsabilita' distinte restano in moduli e file distinti, con interfacce e
test propri; niente file monolitici o modifiche al file master condiviso da
parte degli agenti.

## Fasi proposte

1. Revisione di questa architettura e dei template `AGENTE.md`/`LEGGIMI.md`.
2. Inventario dei progetti e delle aree specialistiche da includere; esclusione
   dei temporanei e dei dati non destinati al repository.
3. Creazione controllata dei soli documenti locali per i perimetri approvati.
4. Implementazione del coordinatore Rust con dispatch e report, senza permessi
   live e senza esecuzione arbitraria.
5. Verifica del sandbox di ciascun workspace e dei limiti del coordinatore.
6. Solo dopo revisione separata, valutare accesso controllato del coordinatore
   a integrazione e pubblicazione.
7. Integrare Lia/ChatGPT per ultima, dopo che architettura, coordinatore e
   confini di scrittura sono stati verificati.

L'architettura generale e' in `memoria/ARCHITETTURA.md`; i due documenti base
da copiare e specializzare sono in `memoria/templates/agente/`.

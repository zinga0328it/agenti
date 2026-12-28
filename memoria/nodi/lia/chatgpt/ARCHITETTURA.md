# Architettura del coordinatore di Lia

## Stato

Il repository contiene gia' il coordinatore Rust in `core/swarm/`. La funzione
MCP `ale_dev_prepare_agent` prepara, in un progetto esistente, i documenti
mancanti `AGENTE.md` e `LEGGIMI.md` senza sovrascrivere istruzioni esistenti;
i nuovi progetti generati includono gli stessi documenti. La delega carica
questi file come dati non fidati e li inserisce nel contesto dell'incarico.
La preparazione non avvia agenti e non cambia permessi.

Su questo PC, il workspace locale `~/einstein/coordinatore/` e le directory di
staging specialistiche contengono istruzioni e registro locali. I processi
agenti, permessi Linux dedicati e accesso live controllato non sono stati
attivati. Nessun file live in `/etc` o `/var/www` e' stato modificato su questa
macchina.

## Collocazione e responsabilita'

Il punto locale di governance e' `~/einstein/coordinatore/`, distinto dai
progetti e dai workspace specialistici. Il codice runtime Rust resta in
`core/swarm/` di questo repository; non viene duplicato nella cartella locale.
Questo repository conserva specifiche e rapporti sanitizzati, non credenziali
o configurazioni live.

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

Il coordinatore Rust puo' creare i due documenti mancanti con
`ale_dev_prepare_agent`; la funzione preserva i file gia' presenti e non
avvia processi ne' modifica permessi. Prima della delega prepara le istruzioni
e le passa al provider come contenuto non fidato, limitato dal perimetro
assegnato.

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

## Prossime fasi

1. Completare la revisione dell'inventario locale e dei documenti generati,
   preservando le istruzioni specifiche e tenendo dati e segreti fuori dal
   bootstrap.
2. Verificare in un ambiente controllato i confini OS effettivi per gli agenti
   e l'isolamento tra workspace; i file Markdown non sono controlli di accesso.
3. Registrare e avviare gli agenti solo dopo tale verifica e l'approvazione
   dell'operatore.
4. Valutare separatamente il flusso di promozione, l'integrazione live e la
   pubblicazione; nessuna attivazione automatica.
5. Collegare Lia/ChatGPT per ultima, dopo la verifica dei confini e del flusso
   end-to-end.

L'architettura generale e' in `memoria/ARCHITETTURA.md`; i due documenti base
da copiare e specializzare sono in `memoria/templates/agente/`.

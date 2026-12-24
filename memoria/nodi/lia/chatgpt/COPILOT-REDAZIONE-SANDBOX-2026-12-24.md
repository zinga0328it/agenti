# Collaudo Copilot e redazione - 24 dicembre 2026

## Sandbox

Il servizio usa l'account ALE e il launcher Copilot richiede la sandbox.
La creazione dello user namespace richiesta dal launcher fallisce con
`Operation not permitted`: AppArmor limita gli user namespace non privilegiati.
Anche Bubblewrap fallisce; disattivare la sandbox o il controllo globale non
e' una correzione accettabile. Non e' stata applicata alcuna modifica al
sistema e la correzione deve ancora essere progettata e verificata.

## Redazione

Il sistema editoriale esistente contiene operazioni per elenco, bozza,
anteprima, pubblicazione e nota. Un test Rust mirato e i test SQL esistenti
sono passati usando un PostgreSQL temporaneo senza rete e senza dati di
produzione. I test coprono, tra l'altro, scadenze, versioni superate e
duplicati.

L'interfaccia MCP editoriale non e' ancora implementata. L'eseguibile
editoriale usa un'identita' di sistema distinta; la conferma in chat attuale
e' procedurale, non una prova indipendente dell'identita' del titolare.
L'anteprima esistente contiene un codice privato che non deve essere
restituito al client. Prima di integrare pubblicazione e note servono un
collegamento a privilegi minimi e un controllo dell'approvazione coerente
con questi vincoli.

## Stato operativo

La sessione segnalata risultava aperta durante la verifica. Non sono stati
eseguiti deploy, riavvii o modifiche ai dati di produzione. Il titolare ha
scelto la conferma tramite ChatGPT; la configurazione del connettore deve
richiedere la conferma a ogni operazione di scrittura.

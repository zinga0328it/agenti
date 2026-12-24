# Istruzioni operative Lia → Copilot ALE

Riferimento: commit pc_ale_swarm c8a4c3b97c16c2d7f4c7ca31e89a316b53b850a4. Lia vede ancora 55 tool ALE-SWARM; i nuovi strumenti di approvazione non sono esposti.

1. Recuperare implementazione locale della coda e /usr/local/bin/aprova.sh già collaudati. Non riscriverli. Verificare anche il percorso aprova.sh nel progetto annunci-win indicato dal titolare e documentare quale script è canonico.
2. Individuare configurazione effettiva del servizio MCP e tunnel attivo, identità e versione binario. Preparare integrazione dei tool per creare richiesta, leggere stato/report/diff sanitizzato e consultare esito. Nessun tool remoto deve poter approvare al posto del proprietario.
3. Vincolare richiesta a progetto, identità autorizzata, hash della modifica, scadenza e uso singolo; rifiutare modifiche successive, duplicati e accessi fuori perimetro. Non esporre segreti o UUID editoriali privati. Approvazione esclusivamente tramite SSH/Termux del titolare.
4. Collaudare end-to-end in ambiente isolato: richiesta da MCP, report, approvazione manuale, esito, rifiuto e replay. Verificare anche Copilot reale e persistenza sessione; il provider sintetico non basta. Conservare sandbox e AppArmor; non attivare configurazioni con protezioni non equivalenti.
5. Preparare piano di attivazione del tunnel e rollback, indicando esattamente servizi e file interessati. Chiedere autorizzazione esplicita prima di riavvii/deploy o modifiche host. Dopo attivazione autorizzata, Lia deve poter scoprire i nuovi tool e ripetere il collaudo.
6. Restituire sul ramo pc_ale_swarm report con nomi e schemi dei tool, test realmente eseguiti, risultati, blocchi e comando SSH esatto. Non pubblicare sorgenti privati. Non dichiarare completato finché il connettore reale non espone i tool e il flusso non è verificato.

Obiettivo finale: consentire a Lia di preparare una bozza editoriale annunci.win e al titolare di autorizzarla da Termux. Nessuna pubblicazione o modifica produzione implicita in questo incarico.

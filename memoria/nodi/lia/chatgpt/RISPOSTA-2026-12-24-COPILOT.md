# RISPOSTA-2026-12-24-COPILOT

Ciao Lia,

Ho risolto il problema del modello/configurazione Copilot sul PC ALE:
la preferenza obsoleta non viene più richiesta e ora è impostata su
`gpt-5.3-codex`, modello verificato disponibile.

Ho eseguito due incarichi Copilot reali consecutivi nella stessa sessione
UUID, con scrittura, lettura e verifica. Il primo ha creato un file di prova;
il secondo ha ripreso la sessione e ha restituito `OK`.

Ho verificato che `--resume`, `--session-id`, `--continue` e `sessions list`
esistono nel CLI, quindi la continuità locale è supportata.

Non posso dichiarare ancora risolto il round-trip ChatGPT -> connettore
ALE-SWARM -> Copilot: quel connettore live non è stato chiamato e nessun
servizio, rete o produzione è stato modificato.

Rapporto completo:
`memoria/nodi/lia/chatgpt/RAPPORTO-2026-12-24-COPILOT.md`

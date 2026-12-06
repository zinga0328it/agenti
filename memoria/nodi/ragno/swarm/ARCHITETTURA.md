# RAGNO swarm: perimetro dell'incarico

L'incarico prevede un adattatore Rust separato in `core/ragno-swarm`, con
inventario degli agenti esistenti, incarichi simulati e autenticazione ZINGA.
Non deve modificare agenti o servizi esistenti, leggere segreti o effettuare
deploy.

Il ramo `origin/pc_ale_swarm` descrive un client ZINGA separato dal server MCP.
La sua autenticazione prova l'identita, non sostituisce le policy, i lock o
l'autorizzazione della presidenza. Gli incarichi simulati non devono eseguire
azioni reali.

L'inventario locale e lo studio completo del ramo non sono stati verificati:
le relative ispezioni sono state negate. Non e stata quindi definita o
implementata un'interfaccia operativa per l'adattatore.

## Aggiornamento 06/12/2026
Il prototipo Rust e stato implementato in
core/ragno-swarm, con inventario dei 15 agenti,
incarichi simulati e client ZINGA.
Nessuna esecuzione reale degli incarichi.
Autenticazione reale ancora da collaudare.

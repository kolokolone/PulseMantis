# Phase 5 — DEMO externe et réconciliation

[Plan et état de recette](README.md) · [Référence v0.3.2, ligne 744](../PulseMantis_SPEC_v0.3.2.md#L744)


## Prérequis et périmètre

Après recette du MVP PAPER, intégrer un compte exclusivement démo avec actifs virtuels et exécution externe. L'opérateur doit disposer d'un environnement Binance Demo Mode accessible, d'identifiants dédiés et des permissions nécessaires. Leur disponibilité reste à établir. Un test local ou Spot Testnet ne valide pas à lui seul Demo Mode.

Aucune clé de production ne doit être présente dans l'environnement de recette. Une indisponibilité DEMO entraîne l'arrêt de la procédure. Aucun basculement automatique vers un autre environnement.

## Profil du connecteur et configuration

| Contrôle | Conduite attendue |
|---|---|
| Destination | Profil typé DEMO, REST prévu par la v0.3.2 sur https://demo-api.binance.com et WS vérifiés séparément avant intégration |
| Secrets | Références dans la configuration, résolution uniquement côté service autorisé, masquage dans journaux et exports |
| Compte | Vérifier identité, environnement, permissions, symboles négociables et ordres admis |
| Temps | Mesurer décalage et dérive, suspendre les décisions si la synchronisation est incertaine |
| Limites | Suivre poids des appels et limites d'ordres, réserver la capacité nécessaire au suivi et aux annulations |
| Abonnement privé | Valider le protocole authentifié applicable, l'expiration, la reconnexion et le rattrapage REST |

Settings présente connexion, test, santé, droits et dernier rapprochement sans révéler les secrets. Interdire toute URL privée fournie par le plan. Les capacités privées restent propres au connecteur et à l'environnement. Les services partagés n'interprètent pas les codes natifs Binance.

## Cycle d'un ordre

1. Vérifier mode, compte, stratégie épinglée, marché, filtres courants, soldes disponibles, exposition et fraîcheur. Refuser toute correction de quantité qui dépasse le budget.
2. En transaction, persister intention, décision, réservation et identifiant client unique dans le périmètre du compte. Atteindre PENDING_SUBMIT avant l'envoi.
3. Soumettre via l'adaptateur DEMO. Conserver identifiant externe et réponse normalisée. Un refus certain conduit à REJECTED avec libération justifiée.
4. Suivre OPEN, PARTIALLY_FILLED et FILLED par événements privés et vérifications REST. Dédupliquer les exécutions selon leur identité externe dans le contexte du compte et de l'instrument.
5. Pour une annulation, enregistrer CANCEL_PENDING et accepter les fills concurrents. Confirmer CANCELLED avant de libérer le reliquat. Conserver l'historique même si un fill terminal précède la réponse.
6. Sur réponse ambiguë, passer à UNKNOWN, maintenir les réservations et rechercher l'ordre par identifiant client puis ses fills. Interdire une seconde soumission tant que la première reste indéterminée.

Traiter chaque fill une seule fois avec quantité, prix, coût, heure et commission dans son actif réel, y compris un troisième actif. Réconcilier la somme des exécutions avec la quantité cumulée. Une conversion de commission indisponible doit être signalée.

## Rapprochement et reprise

À l'ouverture, périodiquement, après interruption du flux privé ou redémarrage, relire soldes, ordres ouverts, états ambigus et exécutions depuis le dernier point fiable. Comparer aux réservations, lots FIFO et positions locales. Traiter les recouvrements sans duplication.

En cas d'écart inexpliqué, bloquer les nouvelles entrées concernées, alerter, conserver les deux observations et leur horodatage. Ne jamais fabriquer une écriture pour mettre le PnL à l'équilibre. En l'absence d'attribution fiable, limiter à un plan par compte et instrument. L'arrêt d'urgence conserve le suivi des ordres en attente.

## Interfaces et responsabilités

Prévoir côté opérateur les connexions, leur test, le lancement confirmé, le suivi des ordres, l'annulation, la pause et l'arrêt. Afficher DEMO et l'identité du compte sur chaque confirmation. Les agents disposent uniquement des lectures autorisées par ressource, compte et mode. Bloquer les mutations même par appel direct à une route opérateur. Les travailleurs Python continuent à émettre seulement des intentions.

## Recette à préparer

| ID | Situation provoquée | Résultat requis |
|---|---|---|
| 05-A | Clé d'un autre environnement ou destination interdite dans une configuration de test | Rejet avant toute émission vers la production |
| 05-B | Réponse perdue après acceptation distante | Un identifiant client, un ordre, récupération sans nouvel envoi |
| 05-C | Fill partiel, annulation et événement dupliqué | Quantités exactes, unique commission par fill, reliquat correct |
| 05-D | Expiration WS puis crash durant le rapprochement | Relecture REST idempotente et reprise après cohérence |
| 05-E | Solde distant divergent ou ordre non attribuable | Alerte et blocage visibles, aucun PnL inventé |
| 05-F | Jeton de monitoring demandant une annulation | Refus audité sans changement local ni externe |
| 05-G | Parcours avec compte DEMO dédié et autorisé | Preuve expurgée des ordres, fills, soldes et destinations sans accès réel |

Distinguer dans le rapport les incidents injectés sur banc de test des observations du compte DEMO. Sans accès DEMO valide, conserver la recette externe ouverte.

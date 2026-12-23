# Phase 4 — PAPER temps réel et clôture du MVP

[Plan et état de recette](README.md) · [Référence v0.3.2, ligne 743](PulseMantis_SPEC_v0.3.2.md#L743)


[Guide d’exploitation et conventions 0.1.7](04-modele.md) · [Résultats de recette](../CHECKLIST.md)

## Entrée et frontières

Réutiliser le moteur, le risque, le ledger et les versions validés en BACKTEST. Remplacer l'horloge virtuelle par le temps courant et alimenter le simulateur avec les flux publics. Avant admission, livrer les familles usuelles d'indicateurs prévues par le [catalogue maître](PulseMantis_SPEC_v0.3.2.md#L593), leurs métadonnées et leurs tests batch/incrémental.

PAPER est le mode par défaut. Les actifs et ordres sont virtuels. Le chemin de soumission ne doit disposer d'aucune capacité d'ordre externe. La disponibilité d'un compte DEMO ou LIVE dans une installation ultérieure ne change pas cette règle.

## Orchestration de plusieurs plans

1. Définir le modèle dans Plans et vérifier version, stratégie, paires, périodes, allocation par actif, arrêt, limites de risque et disponibilité des séries.
2. Capturer la révision du modèle et figer un run. Vérifier le warmup et la fraîcheur sur toutes ses dépendances.
3. Réserver atomiquement l'enveloppe sur le portefeuille PAPER. Appliquer le plafond partagé entre instruments et la disponibilité globale entre plans.
4. Partager les flux et calculs strictement identiques. Isoler l'état Python, les commandes, les réservations et les événements de chaque run.
5. Pour chaque clôture, traiter une décision unique par déclenchement. Contrôler le risque et journaliser le résultat. Appliquer les fills simulés une seule fois.
6. Publier aux vues autorisées les événements confirmés et leurs identifiants. Une interface lente ne doit pas bloquer le traitement du risque.

## Automate et effets

| État ou commande | Effet attendu |
|---|---|
| DRAFT → VALIDATING → READY | Les diagnostics empêchent un départ incompatible |
| STARTING → RUNNING | Références, ressources et budgets vérifiés avant la première intention |
| PAUSING → PAUSED | Suspendre les intentions, continuer le suivi des ordres en cours selon la politique affichée |
| Reprise | Revérifier les données, réservations et limites avant RUNNING |
| STOPPING → STOPPED | Annuler les ordres ouverts quand possible, libérer les réservations justifiées, conserver les actifs |
| RECOVERING | Interdire les nouvelles décisions pendant la reconstruction et le contrôle de cohérence |
| ERROR | Garder l'historique et la cause, exiger une reprise autorisée |
| Arrêt d'urgence | Bloquer les nouvelles soumissions, tenter les annulations et présenter les reliquats |

Toutes les commandes ont une clé d'idempotence. Une transition illégale ne change ni état ni solde. Un arrêt ne liquide pas le portefeuille. Réserver COMPLETED à la fin normale d'un backtest.

## Panne et reprise

Persister les décisions, références de version, derniers événements traités, ordres, fills et écritures nécessaires à la reconstruction. Au redémarrage, repasser par RECOVERING. Rejouer les écritures confirmées sans produire un second fill. Rattraper les séries publiques et reconstituer le préchauffage. Une lacune irrésolue ou une divergence comptable bloque la réadmission. Documenter la politique de traitement des signaux manqués avant tout redémarrage automatique.

## Supervision, API et agents

- Présenter sur Dashboard, Plans et portefeuille le mode, la provenance, la connexion, la fraîcheur, les actifs disponibles et réservés, l'equity, les positions FIFO, les frais, le PnL et les alertes.
- Permettre le parcours du signal au trade via décision de risque, ordre et fills. Afficher l'actif de commission et les liens entre opérations. Exporter les rapports avec devise, période et conventions.
- Combiner lecture REST paginée et événements WS. Après déconnexion, reprendre depuis un curseur valide ou recharger un état cohérent. Revalider les droits à la reconnexion et lors d'une révocation.
- Appliquer runs:read, trades:read et wallets:read selon les comptes et modes. Les droits plans:write:paper et runs:control:paper nécessitent une délégation distincte explicite.
- Une proposition contient révision de base, diff, motif et résultats liés. L'opérateur décide. Refuser une approbation devenue obsolète. N'appliquer aucune proposition automatiquement.
- Avec data:read ou data:diagnose selon l'opération, proposer des requêtes typées et des rapports d'intégrité bornés sur trous, doublons, références et ledger. Interdire SQL libre et mutation des données examinées.

## Recette à préparer

| ID | Montage | Critère de sortie |
|---|---|---|
| 04-A | Plusieurs plans, même actif et décisions simultanées | Réservations cumulées sous le solde, aucune dépense double |
| 04-B | Même symbole sur deux fournisseurs | Flux, portefeuille et décisions attribués à la bonne instance |
| 04-C | Observer les sorties réseau sur démarrage, pause, arrêt et panne | Zéro requête d'ordre externe |
| 04-D | Couper le processus avant et après un fill | État reconstruit, aucune double écriture, solde vérifiable |
| 04-E | Déconnecter WS puis révoquer un client | Rattrapage cohérent du client autorisé, accès révoqué interrompu |
| 04-F | Lancer les diagnostics sur bases saines puis altérées en laboratoire | Écarts reproductibles, données sources inchangées |
| 04-G | Soumettre une proposition puis modifier le modèle | Aucune application implicite, approbation obsolète refusée |
| 04-H | Depuis un second client LAN protégé, suivre et commander selon les droits | Accès agent authentifié, port opérateur isolé, interdiction DEMO/LIVE prouvée |

La clôture du MVP requiert les preuves cumulées des phases 0 à 4, dont la recette Docker, le parcours REST sans LLM et l'essai réseau protégé. DEMO et LIVE n'entrent pas dans cette condition.

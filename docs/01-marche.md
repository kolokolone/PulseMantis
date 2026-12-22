# Phase 1 — Marché public et séries temporelles

[Plan et état de recette](README.md) · [Référence v0.3.2, ligne 740](../PulseMantis_SPEC_v0.3.2.md#L740)


## Objectif et prérequis

Avec le registre et les deux bases de la phase 0, rendre une paire Spot consultable depuis Settings, Data et le canal REST agent. Suivre une clôture depuis la source jusqu'au graphique et aux indicateurs. Aucun compte, clé privée, portefeuille, stratégie ou ordre n'est nécessaire.

## Responsabilités

| Composant | Entrées et sorties | Invariant |
|---|---|---|
| exchanges | Descripteur, heure serveur, catalogue, pages OHLCV, flux WS | Les formats et limites Binance restent dans l'adaptateur |
| market-data | Pages normalisées, clôtures et curseur de suivi | Mutualiser les abonnements, détecter les trous et borner le rattrapage |
| storage | Catalogue révisé, bougies, inventaire, jobs, profils et audit | Une seule clôture par série et ouverture UTC |
| server | Services de configuration, jobs et lectures bornées | Vérifier plateforme, capacité, intervalle et permission avant tout accès |
| Svelte | Sélecteur de plateforme, filtres, historique, graphe et diagnostics | Afficher la provenance, l'âge et les lacunes même en mode dégradé |

## Configuration et cycle de vie

1. Lire les descripteurs compilés. Settings présente version, capacités, état, diagnostic et périodes disponibles. Un fournisseur limité au catalogue ne propose pas de flux.
2. L'opérateur active une instance par commande idempotente et auditée. Mesurer l'écart d'horloge lorsque disponible. Synchroniser les instruments avant d'autoriser leur sélection.
3. Conserver actif de base, cotation, symbole natif, statut, précisions, pas de prix et de quantité, contraintes market, notionnel et filtres de prix relatifs applicables. Les valeurs financières restent décimales. Voir les [filtres Binance Spot](https://github.com/binance/binance-spot-api-docs/blob/master/filters.md).
4. Publier le catalogue validé avec sa révision. Une identité contradictoire empêche la publication. Une erreur sur A ne supprime pas le catalogue de B.
5. Conserver la préférence de période par plateforme. La désactivation arrête les suivis concernés et retire l'accès courant de l'agent. Préserver les données historiques.

## Contrat des séries

La clé logique comprend la plateforme, le contexte de marché Spot public, l'instrument, l'intervalle et l'ouverture UTC. Les bornes from_ms et to_ms définissent une plage alignée [début, fin[. Pour une durée fixe Δ, le nombre attendu vaut (fin − début) / Δ.

- Valider les bornes, le sens temporel, la cohérence OHLC, les volumes et l'identité de série. Ne jamais fabriquer une clôture par interpolation.
- Limiter une demande d'import à 50 000 intervalles et 100 appels paginés dans l'implémentation actuelle. Calculer les sous-plages manquantes avant lecture distante.
- Chaque page validée reste acquise. Un curseur qui ne progresse plus doit aboutir à un diagnostic. Après annulation ou panne, établir la couverture avant de reprendre.
- Insérer les clôtures et mettre à jour l'inventaire dans la même transaction marché. Rejouer une page identique ne modifie ni le compteur ni la révision.
- Distinguer les lacunes entre extrêmes observés des manques sur une plage demandée. La taille des charges utiles ne représente pas la taille physique SQLite.

## Direct, quotas et indicateurs

Un graphique éphémère et un suivi persistant peuvent partager la même souscription. La bougie provisoire est visible et révisable. Seule la clôture confirmée alimente les séries persistées. À la perte de connexion, afficher le défaut, reprendre depuis le curseur vérifié et paginer les clôtures manquantes. Au-delà du plafond automatique de 1 000, indiquer l'import nécessaire.

Partager les budgets REST et tentatives WS par instance. Respecter les fenêtres annoncées et les suspensions 418/429, y compris après redémarrage. Ne pas interrompre un autre fournisseur. Exposer le prochain essai autorisé lorsque connu.

Le noyau comprend moyenne mobile simple, moyenne du volume et bandes de Bollinger. Le profil standard initial utilise 20 observations. Distinguer préchauffage, recalcul et péremption. Rejouer les dépendances après réparation. Une modification concurrente du profil doit échouer sur révision périmée sans toucher aux bougies. Le catalogue étendu relève des jalons suivants.

## Interfaces sous /api/v1

| Opération | Contrat à exercer |
|---|---|
| GET exchanges, exchanges/{venue}, exchanges/{venue}/health | Capacités et santé selon le canal autorisé |
| POST exchanges/{venue}/commands, PATCH exchanges/{venue}/preferences | Opérateur uniquement, clé d'idempotence, période prise en charge |
| GET instruments | venue, search, limit de 1 à 500, after et revision. Repartir de la première page en cas de conflit 409 |
| POST data/imports, GET jobs/{id} | Travail asynchrone, progression, état terminal et erreur exploitable |
| POST data/watches | venue, symbol, timeframe, enabled. Retrait persistant et audité |
| GET data/catalog, data/coverage | Inventaire opérateur, couverture par plage, total des trous et détail borné |
| GET market/candles | Fenêtre de 500 intervalles au maximum, âge et fraîcheur, CSV limité à la vue |
| GET indicators/catalog, indicators, indicators/status | Définitions, séries, disponibilité et état de la dernière clôture, indépendamment de la fenêtre affichée |

Vérifier market:read et indicators:read séparément sur le canal agent. Le droit de lecture ne permet aucune activation, écriture de profil ou modification de suivi. Une donnée STALE peut rester lisible. UNAVAILABLE ne vaut jamais zéro.

## Scénarios de sortie

| ID | Manipulation | Preuve attendue |
|---|---|---|
| 01-A | Activer Binance et rechercher BTCEUR | Catalogue réel, révision stable entre pages, filtre efficace |
| 01-B | Importer du 01/01/2025 au 12/02/2025 exclu en 1h | 1 008 clôtures sur cette plage complète, CSV de 500 lignes de données par vue pleine |
| 01-C | Supprimer des observations dans une base de test, renvoyer plusieurs pages courtes puis rejouer | Seuls les manques sont demandés, aucun doublon ni nouvelle révision au second passage |
| 01-D | Ouvrir le flux 1m et arrêter le serveur pendant une clôture | Graphe et volume réels, fraîcheur visible, reprise de la clôture et retrait durable du suivi |
| 01-E | Configurer deux fournisseurs de test avec le même symbole et limiter A | Données distinctes, B reste utilisable, intervalle non annoncé refusé |
| 01-F | Recalculer manuellement les 20 premières clôtures, passer à 5 puis relancer | Valeur de référence cohérente, nouveau profil durable, historique brut inchangé |
| 01-G | Comparer les lectures agent selon les droits et la révision | Aucune fuite inter-plateformes, schémas cohérents, refus des mutations |
| 01-H | Reprendre les anciens schémas et relancer sous Linux | Inventaire reconstruit, curseurs conservés, préférences persistantes et aucune élévation de droits |

Sources de recette dans [les intégrations](../tests/integration/), [le parcours navigateur](../frontend/tests/) et [le contrat multi-plateformes](../frontend/contracts/venues.spec.js). Le fournisseur de test est réservé aux tests et ne constitue pas un second exchange de production.

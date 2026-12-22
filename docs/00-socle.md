# Phase 0 — Socle d'exploitation et contrats communs

[Plan et état de recette](README.md) · [Référence v0.3.2, ligne 739](../PulseMantis_SPEC_v0.3.2.md#L739)


## Périmètre et frontières

Partir d'un répertoire de données vide ou d'une installation compatible. Livrer un binaire Rust, une SPA compilée, la configuration Compose et les migrations versionnées. La navigation doit fonctionner avant toute activation de plateforme. Les vues des phases futures signalent leur indisponibilité sans générer de portefeuille ou de résultat fictif.

- Axum dessert les ressources statiques et le rechargement direct des routes SPA. Un chemin API inconnu produit une erreur API, jamais le document HTML.
- Le serveur construit les services et le registre des adaptateurs compilés. Le domaine reste indépendant du transport, de SQLite et des SDK fournisseurs.
- Le frontend consomme les capacités exposées. Il conserve les préférences locales d'affichage sans stocker de jeton agent.
- Les modes BACKTEST, PAPER, DEMO et LIVE restent distincts dès les types et la configuration. Aucune valeur inconnue ne donne accès à un environnement externe.

## Démarrage, exploitation et arrêt

1. Lire les paramètres d'écoute, chemins et options. Rejeter une combinaison dangereuse de ports avant de servir des requêtes.
2. Ouvrir app.sqlite3 et market.sqlite3 dans le répertoire persistant. Appliquer les migrations dans l'ordre et refuser le démarrage normal en cas d'échec.
3. Vérifier les accès, contraintes étrangères et journal WAL. Le stockage actuel sépare par base une connexion d'écriture et deux lecteurs. La file accepte au plus 32 écritures en attente.
4. Construire le contexte applicatif. Ouvrir le canal opérateur sur la boucle locale par défaut. Publier l'état des deux bases via GET /api/v1/health.
5. Sur arrêt demandé, cesser les admissions, terminer ou interrompre proprement les travaux, fermer les connexions. Après arrêt brutal, détecter les tâches inachevées à la reprise.

Le montage persistant doit survivre au remplacement du conteneur. L'image de production embarque la SPA et fonctionne sous UID 10001. La racine du conteneur est en lecture seule. La compilation seule ne vérifie ni le montage ni la publication des ports.

## Identités et interface machine

| Surface | Règle à vérifier |
|---|---|
| Opérateur | Accès local de confiance. Création, rotation et révocation des clients dans Settings |
| Agent | AGENT_API_ENABLED désactivé par défaut. Si actif, port de boucle locale distinct, aucun accès SPA |
| Découverte | version, capabilities, health et openapi.json sous /api/v1 avec system:read. Décrire seulement les opérations accessibles |
| Secret | Affichage unique, vérification côté serveur, expiration, aucune présence dans les URL, erreurs ou journaux |
| Admission | Limites actuelles de 32 traitements opérateur et 8 agent, avec quota indépendant par identité |
| Audit | Attribuer l'action et son résultat à l'identité. Conserver la corrélation sans corps sensible |

Le port opérateur local n'authentifie pas les processus locaux. Les agents doivent rester isolés de ce port. TLS, filtrage et validation depuis un second poste conditionnent toute ouverture distante.

## Recette reproductible

| ID | Manipulation | Résultat bloquant |
|---|---|---|
| 00-A | Démarrer à vide puis rouvrir les bases | Deux bases saines, migrations non répétées, préférences préservées |
| 00-B | Recharger chaque route à 375 et 1440 px | Navigation utilisable, aucun appel d'ordre, erreur API structurée |
| 00-C | Saturer un écrivain puis lire les deux bases | Refus borné, lecteurs et autre base disponibles |
| 00-D | Tester jeton absent, expiré, révoqué puis renouvelé | Accès refusé pour les anciens secrets, droits du nouveau contrôlés |
| 00-E | Comparer OpenAPI, réponses et SPA avec et sans agent | Pas d'élargissement de droits ni de changement du routage opérateur |
| 00-F | Construire puis exécuter deploy/Dockerfile.check | Santé, SPA, arrêt et relance du processus Linux validés |
| 00-G | Lancer tests/integration/compose_smoke.py | Accès local, restrictions du conteneur et restauration du volume après remplacement |

Conserver les versions des schémas, le résultat de chaque suite et la raison de tout échec. Un essai avec schéma historique construit pour le test ne certifie pas la migration d'une installation utilisateur absente. La clôture de la recette Compose exige 00-G.

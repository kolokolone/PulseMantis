# Phase 2 · Contrat livré avec le serveur 0.1.4

## Déploiement retenu

À la demande de l’opérateur, le déploiement utilise un seul conteneur Docker Linux amd64. Cette décision remplace le conteneur worker distinct de la spécification v0.3.2. Les deux fichiers Compose ne déclarent que `server`. Quand le profil distant est demandé, Rust supervise également Caddy dans ce conteneur. Le serveur reste non root, sans capacités Linux, avec racine en lecture seule et volume de données persistant. Aucun socket Docker.

Le conteneur a besoin du réseau pour le serveur et des montages de données pour SQLite. L’isolation Python repose donc sur le noyau au niveau du processus. Chaque validation démarre un processus CPython 3.13.18 jetable avec un environnement vidé et les options `-ISB`. Après chargement du SDK de confiance, avant lecture de la requête, le worker installe ses limites de ressources et son filtre seccomp. Le filtre vérifie l’architecture et autorise une liste réduite d’appels système. Il refuse notamment l’ouverture de chemins, la création de sockets, le lancement de programmes et les processus descendants. La requête et la réponse JSON utilisent une paire de sockets Unix privée sur le descripteur 3. Les descripteurs 0 et 2 pointent vers `/dev/null` ; stdout est capturé et drainé par Rust, puis déclaré `OUTPUT` au-delà de 32 Kio, sans polluer le protocole. Le worker ne reçoit aucune clé, aucun chemin de données ni identifiant agent.

Le réseau et les montages restent dans le même espace de noms que le serveur. Cette protection dépend du filtre, de l’image et du noyau hôte. Elle ne constitue pas un audit de sécurité ni une garantie contre du code tiers hostile. Le démarrage impossible du runtime ou l’absence de filtre compatible entraîne un refus `ISOLATED_RUNTIME_UNAVAILABLE`. Aucun interpréteur local de secours. Seuls les comptes techniques explicitement habilités peuvent demander une validation.

| Ressource | Limite initiale |
|---|---|
| Validations en parallèle | 1 par serveur, sans file, HTTP 429 si occupé |
| Source UTF-8 / manifeste et paramètres normalisés | 65 536 / 8 192 octets |
| Corps HTTP / requête IPC / réponse IPC | 96 / 512 / 32 Kio |
| Mémoire virtuelle Python / CPU | 96 Mio / 2 s |
| Délai de réponse après écriture / garde globale IPC | 1 500 ms / 4 s |
| État JSON / intentions | 8 Kio, format 1 avec ID du test / 16 par rappel, 64 au total |
| Processus / fichiers | 128 PID pour le conteneur, aucun descendant Python, descripteurs 0 à 3 (3 = socket IPC) |
| Espace temporaire Compose | 16 Mio pour le serveur, inaccessible au code de stratégie |

## SDK 1 et validation

Le modèle de [moyenne mobile](../strategy-runtime/examples/average.py) se charge depuis la bibliothèque. La classe `Plan(Strategy)` doit définir `on_bar(self, ctx, bar)`. Les méthodes héritées `on_start`, `on_fill` et `on_stop` sont facultatives. Imports autorisés depuis `sdk` uniquement, pour `Strategy`, `Intent` et `Context`. Les types de paramètres sont `integer`, `number`, `boolean`, `decimal` (chaîne positive) et `string`. Le nombre de paramètres est limité à 32.

```json
{
  "manifest": {
    "sdk": 1,
    "instruments": ["BTC/EUR"],
    "timeframe": "1m",
    "history": 3,
    "indicators": [{"name": "sma", "period": 3}],
    "schema": {"size": "decimal"}
  },
  "parameters": {"size": "10"}
}
```

Le manifeste accepte 1 à 4 identifiants, une unité de temps du domaine, 1 à 200 bougies et 8 dépendances maximum. Les sorties Rust disponibles sont `sma`, `volume_sma`, `lower`, `middle` et `upper` (Bollinger, deux écarts-types), périodes de 2 à 200. Le test utilise une série synthétique croissante identique pour les indicateurs des instruments déclarés. La clôture, l’historique et le fill de contrôle portent sur le premier instrument. Au démarrage, l’historique est vide et la valeur en préchauffage est nulle. L’horloge est injectée et la graine vaut 42. Aucune donnée privée, exécution de marché ou simulation de performance. Les diagnostics de manifeste et de paramètres portent un champ `field` (`timeframe`, `history`, `schema.<nom>`, `parameters.<nom>`) et un message précis ; l’éditeur y accède directement.

L’état sérialisable utilise le format `{"version":1,"run_id":"…","data":{…}}`, limité à 8 Kio. Le SDK fournit `encode_state` et `decode_state` ; le worker restaure l’état fourni dans la requête si présent et refuse un format incompatible ou une valeur non sérialisable avec la catégorie `STATE`. Le rattachement persistant aux runs (`run_checkpoints`) reste prévu en phase 3.

Retourner `None` ou une liste de `Intent`. Utiliser BUY ou SELL, MARKET ou LIMIT, une quantité ou un montant en chaîne décimale, un prix pour LIMIT seulement et un motif. Rust contrôle les intentions et la corrélation du message. Le test les écarte après contrôle. Le calcul du risque et les runs relèvent des phases suivantes.

## REST et conservation

Les droits Stratégies de Settings s’appliquent à toute la bibliothèque. Les anciens jetons conservent leurs droits. Le listener agent reste désactivé par défaut. Consulter `/api/v1/openapi.json` avec le jeton pour connaître les méthodes permises. Les commandes exigent `Idempotency-Key` au format UUID. Réutiliser la clé pour rejouer la même commande. Un autre corps ou une autre cible avec cette clé pour la même opération produit un conflit.

1. Lire `GET /api/v1/strategies/templates`, reprendre le premier élément, ajouter `name` et envoyer à `POST /api/v1/strategies`.
2. Consulter `GET /api/v1/strategies/{id}/draft`. L’objet `draft` contient `source`, `manifest` et `parameters`. Envoyer ces trois champs et `expected_revision` au PATCH de cette route. Conserver la révision et le hash renvoyés.
3. Envoyer `expected_revision` à `POST /api/v1/strategies/{id}/validate`. Ce test court est synchrone. Contrôler `valid` et `diagnostics`. Le rapport reste consultable avec le brouillon de cette révision. Une modification concurrente entraîne `STALE_REVISION`.
4. Envoyer `expected_revision`, `validation_id`, `hash` et `comment` à `POST /api/v1/strategies/{id}/versions`. La preuve est consommée une fois. Les routes de liste utilisent `next` puis `?after=...` par pages de 100. Lire le contenu vérifié sous `/versions/{version}`. La duplication accepte un `version_id` facultatif, un nom et la révision du brouillon parent.
5. Le choix de référence, les favoris, le renommage et l’archivage logique restent réservés au canal opérateur. La publication ne modifie aucune référence existante. Les mutations opérateur et les appels agent sur les stratégies sont audités avec le chemin concret (identifiant de stratégie et version) ; l’identité et le droit sont revérifiés avant tout rejeu idempotent.

La migration applicative 011 garde les brouillons dans SQLite ; la migration 012 interdit aussi la suppression des versions publiées. Chaque version publie ses dépendances (`sdk`, `runtime`, `indicator_version`) dans ses métadonnées. Le SHA-256 du contenu JSON normalisé couvre le code, le manifeste et les paramètres. Une empreinte distincte protège les octets du fichier `strategies/<id>/<version>/strategy.py`. L’écriture temporaire et le renommage précèdent le commit SQLite. Un redémarrage met les dossiers orphelins en quarantaine sous `orphan-<version>` et compte les références cassées dans les logs. Une lecture ou une sélection de version altérée échoue avec `SOURCE_INTEGRITY`. Préserver la base et le dossier strategies ensemble lors d’une sauvegarde.

Les commandes reproductibles figurent dans [la CI](../.github/workflows/ci.yml). Les scripts d’incident utilisent exclusivement des données temporaires. Ne pas les lancer sur le volume d’exploitation.

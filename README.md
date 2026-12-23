# PulseMantis

[Spécification 0.3.2](docs/PulseMantis_SPEC_v0.3.2.md) · [Suivi de livraison](CHECKLIST.md)

Socle en développement. Le catalogue, l’historique et le flux public Binance Spot sont accessibles sur demande. PAPER simule les ordres sur les clôtures publiques. BACKTEST les simule sur un historique figé. Aucun ordre réel. Ne fournir aucune clé d’exchange. Utilisation sur un poste ou un réseau privé de confiance : l’interface opérateur ne dispose pas d’authentification applicative.

## PAPER en un conteneur

Lancer `docker compose up -d --build --wait`. Le service unique `server` héberge l’interface, le moteur, SQLite, les processus Python isolés et, si activé, le proxy TLS agent. Conserver le volume `data` entre mises à jour.

Dans Settings, activer et synchroniser le fournisseur. Dans Data, importer un historique et activer le suivi persistant de chaque série. Publier une version de stratégie, créer le portefeuille virtuel dans Wallet puis vérifier et démarrer un plan dans [Live → Plans](http://127.0.0.1:8080/live). Après un redémarrage, attendre le rattrapage puis reprendre explicitement. Voir le [guide PAPER](docs/04-modele.md) pour les limites, commandes et tests.

## Démarrage local

Depuis la racine, avec Rust 1.96.0, Node 24.13.0 et npm 11.8.0 utilisés pour les essais Windows.

```powershell
npm.cmd ci --prefix frontend
npm.cmd run build --prefix frontend
cargo run --locked -p server
```

Ouvrir [le tableau de bord](http://127.0.0.1:8080/). L’adresse doit correspondre à UI_ORIGIN, y compris le port. Le serveur lit les variables du processus. Le fichier .env est destiné à Compose. Les bases locales résident dans DATA_DIR (data par défaut). Utiliser un disque local et un seul serveur par répertoire. Arrêt par Ctrl+C ou SIGTERM.

## Catalogue Spot

Dans Settings, activer la plateforme puis cliquer sur « Synchroniser le catalogue ». Le serveur lance une lecture du [catalogue public Binance](https://github.com/binance/binance-spot-api-docs/blob/master/faqs/market_data_only.md) sans clé. Data affiche les instruments, leur statut, les principaux seuils et pas décimaux et la date de capture. Les filtres complémentaires du catalogue (nombre maximal d’ordres, de listes et d’amendements, d’ordres iceberg, parties iceberg, position maximale, deltas trailing) sont conservés sous forme de règles normalisées en décimales. Une cotation publique ne garantit aucune disponibilité pour un compte donné. Les règles exposées ne suffisent pas à valider un ordre.

Le catalogue est téléchargé sur demande, au plus une fois par minute par plateforme, avec prolongation du délai en cas de réponse 418 ou 429. Les écritures passent par une transaction unique par capture. Une interruption conserve le dernier état validé. Au redémarrage, une tâche inachevée est signalée comme interrompue, même si sa capture avait déjà été validée dans la base de marché. Relancer explicitement la synchronisation en cas de doute. La désactivation conserve la capture locale, accessible à l’opérateur. La mesure d’horloge est tentée avant chaque synchronisation ; si elle échoue, le catalogue est tout de même publié et l’écart reste signalé comme non mesuré.

## Limites des lectures publiques

Le catalogue, l’horloge serveur, les imports et le rattrapage des flux utilisent le même compteur REST par instance Binance. Les poids respectifs sont 20, 1 et 2 par appel aux chandeliers. Les fenêtres REQUEST_WEIGHT et RAW_REQUESTS sont lues lors de la synchronisation du catalogue. Jusqu’à cette lecture, les plafonds locaux sont de 1 200 unités par minute et 6 000 requêtes sur cinq minutes. Les en-têtes X-MBX-USED-WEIGHT peuvent augmenter le compteur local. Les ouvertures WebSocket sont limitées à 300 tentatives sur cinq minutes glissantes. Voir les [poids REST](https://github.com/binance/binance-spot-api-docs/blob/master/rest-api.md) et les [limites WebSocket](https://github.com/binance/binance-spot-api-docs/blob/master/web-socket-streams.md).

Une réponse 418 ou 429 suspend les nouveaux appels sur la plateforme. Le délai Retry-After est lu en secondes, avec une seconde de marge et une valeur de repli de 300 secondes. Les délais enregistrés dans SQLite survivent au redémarrage. Les compteurs de fenêtre et les limites dynamiques sont en mémoire et ne sont pas coordonnés avec les autres processus partageant la même IP. Après une erreur RATE_LIMITED, attendre la fin du délai avant de relancer le suivi ou l’import. Les données locales restent consultables.

Les lectures de séries, de couverture et d’indicateurs vérifient la plateforme, la capacité et l’intervalle avant d’accéder aux données, pour l’opérateur comme pour l’agent. Une plateforme inconnue renvoie 404 UNKNOWN_VENUE et un intervalle non annoncé par le descripteur renvoie 400 UNSUPPORTED_INTERVAL. Dans Data, un conflit 409 STALE_REVISION recharge automatiquement la première page.

## Historique et direct

Dans Data, rechercher BTCEUR et ouvrir « Historique OHLCV ». Choisir deux bornes UTC alignées, vérifier la couverture, puis importer. Le début est inclus et la fin exclue. Les intervalles disponibles sont 1m, 3m, 5m, 15m, 30m, 1h, 2h, 4h, 6h, 8h, 12h et 1d. La limite est de 50 000 intervalles par demande et 100 appels de pagination. Après une interruption, relancer la demande pour récupérer les plages encore absentes. Une page déjà validée reste acquise. Les lacunes ne sont jamais interpolées. Le CSV reprend uniquement les bougies de la vue courante, au maximum 500.

« Suivre en direct » ouvre le flux 1m tant que la vue est active. Une bougie provisoire peut évoluer à l’écran. Seules les clôtures confirmées alimentent SQLite et les indicateurs. En cas de perte de connexion, la récupération automatique est limitée à 1 000 bougies manquées pendant le suivi. Utiliser l’import pour les autres lacunes. Un instrument peu actif peut rester sans mise à jour plusieurs dizaines de secondes : la connexion est conservée jusqu’à 90 secondes sans trame, l’interface signale STALE sans fermer le flux tant que les heartbeats arrivent, puis la reprise s’appuie sur le curseur vérifié.

### Suivi continu

Dans Data, rechercher le symbole, choisir l’instrument de la page et l’intervalle, puis cliquer sur « Activer le suivi continu ». Cette action est réservée à l’opérateur. Le serveur enregistre les clôtures même sans navigateur. Les suivis de toutes les plateformes sont visibles dans Data. La liste est actualisée toutes les quatre secondes. READY signale la réception d’un événement récent. Le point de reprise indique le début du prochain intervalle à confirmer. Ce point peut être antérieur au dernier événement si celui-ci est provisoire.

Un même flux dessert les vues ouvertes et le suivi continu. Le serveur accepte 20 suivis persistants et partage sa capacité de 20 flux simultanés avec les vues temporaires. En cas de saturation, FEED_LIMIT reste visible et le suivi est retenté. La fermeture d’une vue laisse le suivi continu actif. Retirer le suivi conserve les bougies. Désactiver la plateforme retire ses suivis et les réactiver nécessite une nouvelle sélection.

Après redémarrage, la première mise à jour déclenche une vérification des intervalles depuis le point de reprise. Le serveur ignore les clôtures déjà enregistrées en début de plage. Si plus de 1 000 intervalles restent à couvrir, utiliser l’import historique pour réparer la plage. Au-delà de 50 000 intervalles depuis le point de reprise, importer par lots puis retirer et recréer le suivi. En cas de DATA_GAP ou de RATE_LIMITED, le suivi reste enregistré et le serveur retente la connexion après temporisation.

Les routes GET et POST `/api/v1/data/watches` utilisent la protection de l’interface opérateur. Le POST exige un UUID Idempotency-Key, l’origine locale autorisée et le jeton CSRF. Exemple de corps pour un suivi public.

```json
{"venue":"binance","symbol":"BTCEUR","timeframe":"1m","enabled":true}
```

### Indicateurs

Dans Settings, chaque profil nommé règle indépendamment la période de la moyenne mobile simple, celle du volume moyen, la période des bandes de Bollinger et leur largeur en écarts types de population. Le profil `standard` utilise 20 observations et 2 écarts types par défaut. Chaque période accepte de 2 à 200 clôtures ; la largeur accepte de 0,1 à 5. Une lacune relance le préchauffage. Les statistiques utilisent des nombres flottants et les données de marché brutes restent décimales.

La lecture d’une plage utilise jusqu’à une période moins une bougie antérieure. Le graphique indique la révision utilisée. Après modification depuis un autre onglet, relancer « Vérifier la couverture » pour actualiser une vue historique. Le graphique en direct recharge ses données à la réception d’une clôture de la nouvelle révision. Masquer les courbes ne change aucun calcul.

Chaque modification acceptée ajoute une révision dans market.sqlite3. Les derniers résultats sont recalculés en arrière-plan, une série à la fois, avec reprise au démarrage, et un nouveau profil rattrape en arrière-plan les séries déjà présentes. Le serveur ne renvoie aucune valeur de l’ancien profil comme résultat du nouveau. Les séries historiques sont recalculées à la lecture avec un cache borné invalidé à chaque écriture de bougie. L’opérateur liste les profils avec `GET /api/v1/indicators/profiles`, lit un profil avec `GET /api/v1/indicators/profiles/{id}` et le modifie par PATCH avec origine, CSRF et clé d’idempotence UUID. Le corps contient `revision`, `sma_period`, `volume_period`, `bollinger_period` et `bollinger_deviations`. Une création utilise `revision: 0` ; une modification utilise la révision courante, sinon le serveur renvoie HTTP 409. Les lectures `indicators`, `indicators/status`, `indicators/catalog` et, pour l’opérateur, `market/candles` acceptent `profile` (défaut `standard`) ; un profil inconnu renvoie 404 UNKNOWN_PROFILE.

Dans Data, ouvrir l’historique pour consulter l’état de la dernière clôture enregistrée sur l’intervalle choisi, indépendamment de la plage affichée ; un sélecteur de profil apparaît dès qu’un second profil existe. La route `GET /api/v1/indicators/status?venue=binance&symbol=BTCEUR&timeframe=1m` distingue absence de données, préchauffage, recalcul et péremption, et expose `profile_id`, `profile` et `warmup`. STALE indique une plateforme désactivée ou une clôture datant de plus d’un intervalle et dix secondes. La dernière valeur peut être disponible tout en étant périmée. Le champ watched indique la présence d’un suivi continu enregistré, indépendamment de sa connexion.

## Stratégies Python

Démarrer avec `docker compose up -d --build --wait`. Dans Strategies, créer un modèle, modifier le code ou les paramètres, enregistrer puis valider sur données synthétiques. Une validation réussie permet de publier une version immuable. L’opérateur peut ensuite la choisir comme référence. Une nouvelle publication laisse cette référence intacte. Aucune validation ne lance de trading.

Le déploiement utilise un seul conteneur Linux amd64, y compris avec TLS. Chaque validation dispose d’un processus Python jetable filtré par seccomp. Avec le serveur natif Windows, l’édition reste possible et l’exécution renvoie `ISOLATED_RUNTIME_UNAVAILABLE`. Voir le [contrat et les limites](docs/02-runtime.md).

## Backtest

Le serveur, SQLite, l’interface, Python et le proxy TLS optionnel partagent **un seul conteneur**. Démarrer avec `docker compose up -d --build --wait`. L’exécution Python requiert l’image Linux.

1. Activer la plateforme et synchroniser son catalogue. Importer les bougies clôturées depuis Data, en incluant la période de préchauffage.
2. Valider et publier la stratégie dans Stratégies. Dans Backtest, choisir sa version, les dates UTC et le capital virtuel. Vérifier les coûts et les seuils de risque.
3. Vérifier le préflight. Si une plage manque, l’interface propose d’importer le premier trou depuis la source publique. Relancer la vérification après correction.
4. Lancer puis consulter la chronologie, les décisions de risque, les frais et la valorisation. Pour reproduire une expérience, choisir « Rejouer le snapshot ». Pour étudier un changement, modifier le plan puis sélectionner les deux runs terminés à comparer.

Le profil **Recherche BACKTEST** se crée explicitement dans Settings. Il autorise aussi la lecture, l’écriture et la validation de toutes les stratégies. Les anciennes autorisations restent inchangées. Les résultats d’un agent sont isolés de ceux des autres agents et visibles de l’opérateur. Voir le [modèle, les limites et le parcours REST](docs/03-modele.md).

## Accès machine

Par défaut, seul le serveur opérateur écoute sur 127.0.0.1:8080. Pour un essai local, définir `$env:AGENT_API_ENABLED="true"` avant le démarrage. AGENT_API_BIND accepte uniquement la boucle locale sur un port distinct (127.0.0.1:8090 par défaut). Créer un jeton dans Settings, le conserver dans le gestionnaire de secrets du client, puis appeler GET /api/v1/capabilities, /api/v1/openapi.json, /api/v1/version ou /api/v1/health avec Authorization Bearer. Le jeton est révélé une fois. Le renouveler ou le révoquer dans Settings et contrôler le journal. Ne jamais le placer dans une URL ou un prompt.

Les jetons ordinaires restent limités à system:read. « Créer un accès aux données de marché » ajoute market:read pour toutes les plateformes activées. GET /api/v1/exchanges liste celles-ci. GET /api/v1/instruments?venue=binance&limit=25 accepte search, puis after avec la valeur next et revision avec snapshot.synced_ms. Un conflit 409 impose une nouvelle première page. Aucun agent ne peut activer, synchroniser ou désactiver une plateforme. Durée de 30 jours, 20 requêtes par seconde civile par client et 100 identités non révoquées maximum. Les 50 derniers événements sont visibles. La protection de l’interface opérateur suppose que seules les personnes et applications de confiance y ont accès. Un processus local peut utiliser cette interface sans authentification. Isoler les agents de ce port. Toute exposition réseau exige TLS et filtrage (voir la section suivante). MCP et OMP restent indisponibles.

Avec market:read, lire GET /api/v1/market/candles et GET /api/v1/data/coverage. Le profil supplémentaire « Créer un accès au marché et aux indicateurs » ajoute indicators:read pour GET /api/v1/indicators/catalog, GET /api/v1/indicators/status et GET /api/v1/indicators. Un ancien jeton ne reçoit aucun droit supplémentaire. Les trois lectures de séries et de couverture acceptent la même requête, par exemple `?venue=binance&symbol=BTCEUR&timeframe=1h&from_ms=1735689600000&to_ms=1735776000000`. La couverture indique le nombre total de trous et détaille les 500 premiers. Les deux séries acceptent jusqu’à 500 intervalles.

Avec market:read, GET /api/v1/exchanges/{venue} et GET /api/v1/exchanges/{venue}/health retournent le descripteur, l’état, le diagnostic, l’horloge, la capture et les suivis d’une plateforme activée. Les préférences opérateur ne sont pas exposées et une plateforme désactivée renvoie 403 VENUE_DISABLED. Avec indicators:read, GET /api/v1/indicators, /api/v1/indicators/status et /api/v1/indicators/catalog acceptent `profile` (défaut `standard`) ; la gestion des profils reste réservée à l’opérateur.

Le listener agent accepte aussi un WebSocket authentifié sur GET /api/v1/ws avec `Authorization: Bearer` et sans en-tête Origin. Après l’upgrade, le premier message texte souscrit au marché : `{"stream":"market","venue":"binance","symbol":"BTCEUR","timeframe":"1m"}`. Les trames reprennent l’enveloppe `schema_version`, `type`, `stream_id`, `seq`, `timestamp_ms` et `payload`, avec heartbeat. Seules les plateformes activées et les intervalles annoncés sont acceptés. Le jeton est revérifié pendant le flux : une révocation ou une expiration ferme la connexion en moins de cinq secondes. La capacité de sockets agent est séparée de celle de l’interface opérateur.

### Accès distant privé (TLS)

L’exposition distante reste désactivée par défaut. Le fichier `compose.remote.yaml` est une surcouche explicite qui démarre un proxy Caddy privé sur `https://<hôte>:9443`, chiffre les échanges, ajoute HSTS et transmet vers le listener agent de boucle locale `127.0.0.1:8090`. Le port 8090 n’est jamais publié et le proxy ne sert ni la SPA ni l’interface opérateur.

Préparer un répertoire de certificats contenant `cert.pem` et `key.pem` pour le nom privé ou l’adresse IP utilisée, lisibles par l’UID 10001. Le répertoire peut rester dans `secrets/`, ignoré par Git. Ne jamais placer la clé privée dans Git ou dans l’image.

```powershell
$env:AGENT_TLS_DIR = "C:\srv\pulsemantis\agent-tls"
$env:AGENT_TLS_BIND = "127.0.0.1"
$env:AGENT_TLS_PORT = "9443"
docker compose -f compose.yaml -f compose.remote.yaml up -d --build --wait
```

`AGENT_TLS_BIND` vaut `127.0.0.1` par défaut, ce qui convient à un tunnel VPN ou à un reverse proxy local. Pour une écoute sur une interface d’administration ou VPN uniquement, renseigner son adresse IP explicite ; ne jamais utiliser `0.0.0.0` ni publier le port sur Internet. Ajouter une règle de pare-feu sur l’hôte qui n’autorise que la plage d’administration ou le tunnel VPN à joindre le port 9443 en TCP et refuse le reste. Par défaut, l’interface opérateur sur `UI_PORT` reste publiée sur la boucle locale ; pour y accéder à distance, passer par le même VPN ou un reverse proxy TLS séparé, ou suivre la configuration LAN de la section Docker Linux.

Créer un jeton dans Settings puis le conserver dans le gestionnaire de secrets du client. Depuis un second poste autorisé, vérifier le certificat et le parcours TLS sans jamais journaliser le jeton :

```powershell
$env:PULSEMANTIS_AGENT_TOKEN = "<jeton>"
python tests/integration/remote_smoke.py --url https://pulsemantis.vpn:9443/api/v1 --cafile root-ca.pem
Remove-Item Env:PULSEMANTIS_AGENT_TOKEN
```

Le script contrôle la validation TLS, l’en-tête HSTS, le refus d’un jeton absent ou invalide, `capabilities`, `openapi.json`, `version`, `health` et l’absence des routes opérateur. Il n’imprime jamais le jeton. En local, `python tests/integration/tls_smoke.py` crée un certificat éphémère, démarre cette surcouche et exécute le même contrôle ; ce test est aussi lancé en CI. Arrêt : `docker compose -f compose.yaml -f compose.remote.yaml down`.

## Docker Linux

Copier `.env.example` vers `.env` sur la machine cible et adapter les valeurs à son nom DNS ou à son adresse. `.env` est ignoré par Git ; `compose.yaml` ne contient aucune adresse propre à un poste. `docker compose up -d --build --wait` construit le serveur et la SPA. Le volume data contient les deux bases et le port agent reste interne à la boucle locale du conteneur. Le worker Python et le proxy TLS optionnel sont embarqués dans le conteneur `server`.

Par défaut, l’interface opérateur reste publiée sur `127.0.0.1:${UI_PORT:-8080}`. Pour un serveur accessible sur un réseau privé, renseigner dans `.env` l’adresse de l’hôte et l’origine exacte utilisée par le navigateur :

```dotenv
UI_HOST_BIND=0.0.0.0
UI_ORIGIN=http://pulsemantis.lan:8080
```

Remplacer `pulsemantis.lan` par le nom DNS ou l’adresse IP stable du serveur. `UI_ORIGIN` doit correspondre exactement au schéma et à l’autorité (`hôte:port`) de l’URL ouverte dans le navigateur, sans slash final ; une seule origine est acceptée. `UI_HOST_BIND=0.0.0.0` publie le port sur toutes les interfaces de l’hôte, tandis qu’une adresse IP précise le limite à une interface. Le healthcheck reprend automatiquement l’autorité de `UI_ORIGIN`.

L’interface opérateur n’a pas de login applicatif et le trafic HTTP n’est pas chiffré : n’autoriser le port que depuis le réseau ou les postes de confiance avec le pare-feu de l’hôte, ne jamais l’exposer sur Internet et préférer un VPN ou un reverse proxy TLS pour un accès étendu. La surcouche `compose.remote.yaml` n’expose que l’API agent, pas cette interface.

Le test de déploiement se lance après construction de l’image avec `python tests/integration/compose_smoke.py`. Il utilise un projet temporaire, le port 18443 et un volume éphémère.

Pour vérifier le processus Linux indépendamment du lancement Compose, exécuter `docker build --no-cache -f deploy/Dockerfile.check .` après `docker compose build`. Le test utilise l’image compilée, sans réseau externe. Il vérifie le processus non root, la santé, la navigation directe vers Settings, l’arrêt SIGTERM et la réouverture des bases dans le même système de fichiers. Le test Compose contrôle en plus le volume nommé et le remplacement du conteneur.

## Vérification

```powershell
cargo fmt --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
cargo build --locked
python tests/integration/upgrade.py
python tests/integration/market_read.py
python tests/integration/load_check.py
Set-Location frontend
npm.cmd run lint
npm.cmd run check
npm.cmd run build
npx.cmd playwright test
```

Les contrôles Docker/TLS se lancent après `docker compose build` avec `python tests/integration/compose_smoke.py` et `python tests/integration/tls_smoke.py`. `market_read.py` mesure les lectures locales répétées ; `load_check.py` vérifie 200 lectures indicateurs concurrentes, le quota agent par identité et la révocation sans accès externe.

Les tests réseau sont désactivés par défaut. Pour inclure le catalogue, l’import de 1 008 bougies BTCEUR, les indicateurs, l’export et le flux public, définir `$env:PUBLIC_CATALOG_TEST="1"` avant Playwright. Le test Rust correspondant se lance depuis la racine avec `cargo test --locked --workspace public_catalog -- --ignored --nocapture`. Pour le flux, utiliser `cargo test --locked --workspace public_stream -- --ignored`. Ces essais consultent exclusivement les données publiques.

Pour vérifier la reprise avec un vrai arrêt de processus, lancer `python tests/integration/watch_restart.py` après compilation avec PUBLIC_CATALOG_TEST=1. Ce test démarre trois fois le serveur sur le port local 18448 avec des bases temporaires et attend une clôture publique 1m pendant l’arrêt.

Edge sur Windows, Chromium Playwright sous Linux. Les tests utilisent les ports 18440 et 18441 et un répertoire neuf sous data/tests-*. Sans activation explicite des essais réseau, ils fonctionnent hors ligne.

## Extension du registre

Créer un module dans crates/exchanges/src. Implémenter les ports applicables et Factory, décrire les environnements, capacités, limites et champs de configuration. Enregistrer la fabrique à la construction du registre dans le serveur. Ajouter les fixtures et les tests de contrat, vérifier l’absence de repli entre environnements, documenter la configuration et déployer le binaire recompilé. Les connecteurs dotés de la capacité instruments peuvent être activés depuis Settings.

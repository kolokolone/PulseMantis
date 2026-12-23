# Suivi de livraison — spécification 0.3.2

## Phase 4 — PAPER 0.1.7, recette locale du 23 décembre 2026

[Guide et conventions](docs/04-modele.md) · [Critères](docs/04-paper.md) · [REST et pannes](tests/integration/paper.py) · [Navigateur](frontend/tests/paper.spec.js)

- [x] 04-A. Deux enveloppes de 200 EUR sur 500 EUR, troisième refusée. Deux décisions à la même clôture et aucune double dépense.
- [x] 04-B. Trois plans sur deux fournisseurs de test distincts, même symbole BTCEUR. Un jeton du premier portefeuille ne peut pas lire le second.
- [x] 04-C. Parcours complet dans un seul conteneur sans réseau externe. Le chemin PAPER passe par le simulateur local. Les tests d’isolation interdisent les connexions réseau au travailleur Python. Cette preuve ne comprend pas une capture de paquets sur le LAN.
- [x] Essai public facultatif [BTCUSDT 1m](tests/integration/paper_public.py) sur l’image de production. Catalogue, import, flux, EMA 10, deux clôtures puis expiration simulée GAP_BUDGET à l’ouverture suivante. Arrêt et rapprochement PASS. Aucun fill sur cette séquence publique. Les fills de 04-D proviennent des deux fournisseurs de test. Le premier lancement sans espace temporaire inscriptible a échoué à l’écriture du catalogue. Le lancement avec le montage /tmp de Compose a réussi.
- [x] 04-D. Coupures forcées du serveur avant puis après exécution. Une intention et un fill par run, état PAUSED après rattrapage, reprise explicite, conservation des actifs et rapprochement après arrêt d’urgence.
- [x] 04-E. Relecture WS après déconnexion, curseur exclusif, révocation à chaud puis refus REST.
- [x] 04-F. Requête bornée, refus de SQL libre, diagnostic PASS puis FAIL après suppression d’une écriture dans une base jetable.
- [x] 04-G. Proposition liée à un BACKTEST terminé, modèle inchangé tant que l’opérateur ne décide pas. Approbation obsolète refusée.
- [ ] 04-H. HTTPS local validé avec certificat éphémère, droits délégués, démarrage, pause, reprise, arrêt et refus de DEMO/LIVE. Reste à répéter depuis un second poste autorisé du LAN/VPN avec contrôle de l’isolation des ports. La preuve réseau du socle ne couvre pas ces nouvelles commandes.
- [x] Contrôles Rust, Clippy, SDK Python, migrations depuis 003, 007, 010, 012 et 014, lectures et quotas, Svelte, Edge, contrats OpenAPI, isolation, BACKTEST, Dockerfile.check, Compose et proxy TLS intégré.
- [x] Edge sur la cible de test, création du plan, pause, reprise, parcours lié du signal à la décision et à l’ordre après clôture, arrêt, export et contrôle à 375 px.
- [x] 22 sorties d’indicateurs supplémentaires avec métadonnées, tests de référence, redémarrage, fenêtre glissante et rupture. Le catalogue étendu reste en phase 6.

Le MVP reste en recette tant que la vérification interposte PAPER manque.

## Phase 3 — BACKTEST 0.1.5, recette locale du 23 décembre 2026

[Conventions et API](docs/03-modele.md) · [Scénarios](docs/03-backtest.md) · [Jeu REST](tests/integration/backtest.py)

### Correctifs 0.1.6 — audit du 23 décembre 2026

- [x] `POST /plans` exige l’empreinte `expected_snapshot_hash` du préflight ; `PATCH /plans/{id}` garde `expected_revision`.
- [x] Listes `/plans` et `/runs` filtrables (`actor`, `status`, `mode`, `venue`, `strategy_id`, `version_id`, `instrument`, `id`, `from_ms`, `to_ms`) et `limit` 1–500 ; contrôles dans l’UI Backtest.
- [x] Ratios annualisés émis en nombres JSON arrondis à dix décimales ; `CAGR`, Calmar, recovery factor, payoff ratio, streaks et durées affichés.
- [x] Comparaison des runs : `catalog_ms`, `strategy_id` et `version_id` signalés ; intégrité du résultat vérifiée sur toutes les lectures de résultat.
- [x] Diagnostics de replay structurés dans `runs.error_details` ; échec de validation/replay testé avec un run en erreur.
- [x] Santé étendue (`runtime`, capacité, rejets de risque, timeouts), logs structurés run/ordre/instrument/mode.
- [x] Nom de plan persistant, prévisualisation des volumes au préflight, migration `014` et test navigateur de navigation stabilisé.
- [x] Vérifications 0.1.6 : Rust, Clippy, frontend, Playwright, scénario REST complet en conteneur jetable, probes, Compose, TLS et Dockerfile.check.

- [x] 03-A. Replay après redémarrage et retrait des bougies de la base de marché jetable. Même empreinte économique et mêmes métriques. Référence SHA-256 `4610fdf99c19dfbdefa2c443214ec2fb02e3616796f8f109992591e1174826b2`.
- [x] 03-B. Dernière clôture modifiée de 105 à 105,5. Tous les événements précédents restent identiques. La comparaison signale des données différentes.
- [x] 03-C. Deux limites opposées traversées expirent avec AMBIGUOUS_LIMITS, sans mouvement comptable.
- [x] 03-D. Budget de 1 000 EUR, achat de 600 et frais de 6, second achat de 500 refusé, vente sans position refusée. Test supplémentaire avec les séries BTC/EUR et ETH/EUR du connecteur test-a reçues dans l’ordre inverse.
- [x] 03-E. Deux achats de deux unités à 100 et 120, vente de trois à 150, frais de 1 %. Frais 8,90, réalisé 122,30, latent 28,80, capital final 1 151,10 EUR. Écart nul sur ces montants.
- [x] 03-F. Pause, reprise, annulation et répétition de la commande. Aucun résultat complet sur le run annulé. Après redémarrage pendant une pause, le run est marqué ERROR avec le motif INTERRUPTED, sans métriques ni empreinte économique.
- [x] 03-G. Création, validation, publication, lancement, révision et comparaison par REST. La référence v1 reste inchangée, les PnL nets sur le jeu synthétique sont 1,796 et 3,592 EUR.
- [x] 03-H. Export confronté aux événements paginés par quatre, aux sept vues par type et aux métriques. Vérification des unités, du profil et de l’empreinte.
- [x] Edge sur Docker. Publication Python, trou de données, préflight, lancement, graphiques et fills, téléchargement, replay et comparaison. Navigation testée à 375 et 1 440 pixels. Contrat OpenAPI, révocation, isolation par client et migrations 003, 007, 010 et 012.
- [x] Tests Rust, Clippy, formatage, SDK Python, isolation, compilation et contrôles Svelte. Un seul service Docker. Tests de persistance sur volume après recréation, SIGTERM, TLS, HSTS et séparation des routes opérateur réussis. Recette sur des données synthétiques sans accès privé ni ordre externe.

Mesures d’un passage sur cinq bougies après préchauffage, neuf rappels. Lecture et contrôle 1 420 µs, démarrage Python 240 865 µs, séries 82 µs, appels Python 2 973 µs, simulation 110 µs. Ces valeurs locales ne constituent pas un engagement de performance. La recette de phase 3 ne mesure pas la charge cible multi-plans et ne sollicite pas le réseau public Binance.

## Phase 2 — serveur 0.1.4, recette locale du 23 décembre 2026

[Contrat, déploiement et limites](docs/02-runtime.md) · [Scénarios](docs/02-strategies.md)

Le choix opérateur d’un seul conteneur s’applique aussi à TLS. Le worker jetable utilise un filtre Linux par processus dans le conteneur du serveur. Aucun compte de trading ni ordre externe. Essais locaux Windows et Docker Desktop Linux amd64 sur volumes de test. Les durées ci-dessous sont celles d’un passage de recette en 0.1.4.

| Cas | Observation | Verdict |
|---|---|---|
| 02-A | `frontend/tests/strategies.spec.js` : 4 tests éditeur sur l’image (dont création sans `crypto.randomUUID`, paramètres typés et diagnostic localisé) et contrat en local ; `tests/integration/strategies.py` via REST. Syntaxe L1 C13, publication refusée, correction, validation du modèle en 249 ms puis publication | Réussi |
| 02-B | Écriture obsolète et révision modifiée pendant le test, refus STALE_REVISION. Aucun diagnostic ancien sur le nouveau brouillon | Réussi |
| 02-C | Boucle arrêtée en 1 503 ms, mémoire excessive en 249 ms, sortie excessive en 253 ms. Santé et validation suivante disponibles | Réussi |
| 02-D | `tests/integration/isolation.py` exerce le filtre dans l’image. Ouverture de la base, fichier système, écriture temporaire, socket et fork refusés. Import interdit et tentative de lecture via REST rejetés. Le protocole IPC utilise le descripteur 3 ; stdout est capturé et borné hors protocole | Réussi pour les sondes exécutées |
| 02-E | Reconstitution de l’état disque après interruption avant commit. Détection au démarrage de 1 orphelin et 1 fichier altéré. Test Rust du fichier manquant | Réussi sur états injectés, sans coupure physique |
| 02-F | Clé identique rejouée, conflit si commentaire différent, publication v2 sans modifier v1 ni la référence. Copie depuis v1 puis archivage opérateur vérifiés. Migration 012 : suppression d’une version publiée refusée. Dépendances SDK/runtime/indicateurs inscrites dans les métadonnées | Réussi |
| 02-G | Refus audité pour le jeton sans validation. Serveur Windows sans runtime isolé testé par Playwright, retour 503 ISOLATED_RUNTIME_UNAVAILABLE | Réussi |

- [x] Tests Rust du workspace (36 réussis, 3 ignorés), formatage et Clippy, tests du SDK Python (3 réussis, dont état versionné et restauration), lint et contrôle Svelte, build Vite. Migrations 003, 007 et 010 vers 012 sans élévation de droits.
- [x] Playwright local (12 réussis, 1 ignoré), OpenAPI et contrat des plateformes. Test de validation complet dans Edge sur le conteneur. Tests réseau public Binance non rejoués pour cette phase.
- [x] Construction multi-stage, Dockerfile.check, remplacement du conteneur avec persistance, TLS et HSTS en boucle locale. Accès distant depuis un second poste non rejoué sur cette version.
- [x] Audit explicite des mutations opérateur et des appels agent avec chemin concret ; identité et droit revérifiés avant rejeu idempotent.
- [x] Phase 3, répéter le test de référence immuable sur un run BACKTEST épinglé.

## Phase 0 — implémentation et recette locale validées

- [x] Workspace Rust, lockfiles, Axum, SPA de production, routes directes à 375 et 1440 px, préférences locales.
- [x] Deux bases SQLite, WAL, clés étrangères, transactions, migrations et réouverture. Par base, deux connexions en lecture seule et une en écriture, au plus 32 écritures en attente. Test de saturation et d’indépendance.
- [x] Registre et contrats initiaux, refus des modes incompatibles. Un connecteur embarqué et une fabrique réservée aux tests.
- [x] API agent locale désactivée par défaut, découverte OpenAPI filtrée, audit, expiration, rotation, révocation et quota. Limites séparées de 32 traitements HTTP opérateur et 8 agent. Test de contrats sur les réponses de l’API système et du catalogue.
- [x] Contrats d’erreur structurés : 400/404/405/413/415/422 enveloppés en JSON avec `request_id`, codes métier agent préservés dans la réponse et l’audit. Arrêt ordonné au SIGTERM des boucles de fond et des imports, avec annulation et attente des tâches en cours.
- [x] Migration des schémas historiques applicatifs 003 et 007 et marché 004 vers les versions courantes (applicatif 010, marché 007), avec conservation du délai d’import et d’un jeton système sans élévation de droits. Il ne s’agit pas d’une migration depuis une installation 0.2.0, dont aucun fichier n’a été fourni.
- [x] Docker Desktop Linux amd64, validation Compose et compilation multi-stage. Test BuildKit sans réseau externe sous UID 10001, santé des bases et accès SPA, arrêt par SIGTERM et persistance après relance du processus.
- [x] Démarrage Compose, exposition locale, racine en lecture seule et volume nommé après remplacement du conteneur. Validé le 23 décembre 2026 avec Docker Desktop 4.103.0 (Engine 29.10.2, Compose v5.8.1) sous backend WSL 2 (WSL 3.0.5.0, Ubuntu). L’échec précédent (conteneurs bloqués en Created, grpcfuse sur vsock:4099 en « réseau inactif ») correspond au défaut Docker VMM sans sockets Hyper-V (docker/desktop-feedback#907) ; le passage en WSL 2 l’a levé. tests/integration/compose_smoke.py : PASS (boucle locale, non-root, racine en lecture seule, SPA, santé, SIGTERM, volume et tâche idempotente conservés après remplacement du conteneur).
- [x] Déploiement TLS privé optionnel de l’API agent : `compose.remote.yaml` et `deploy/Caddyfile` (Caddy 2.10.2 épinglé par digest), port 9443 publié sur interface explicite (loopback par défaut), port agent 8090 non publié, HSTS, certificats en lecture seule, UID 10001 et capacités minimales. Validé localement par `python tests/integration/tls_smoke.py` : PASS TLS, HSTS, authentification, `capabilities`, `openapi.json`, routes opérateur masquées.
- [x] Accès distant privé validé depuis un second poste du LAN/VPN, confirmé par l’opérateur le 23 décembre 2026. La configuration TLS privée (`compose.remote.yaml`, `deploy/Caddyfile`), la procédure de pare-feu de l’hôte et `tests/integration/remote_smoke.py` restent la référence reproductible.

## Phase 1 — marché implémenté et recette validée

- [x] Catalogue public Binance Spot par reqwest et rustls, sans identifiants. Test réel explicite ayant retourné 3 733 instruments lors du premier passage. Les filtres de prix, quantité, quantité market et notionnel sont normalisés en décimaux. Pas de validation d’ordre.
- [x] Activation et désactivation locales depuis Settings, commandes idempotentes, journal, limitation de fréquence et respect de Retry-After sur 418/429. Synchronisation explicite asynchrone, capture atomique, conservation après désactivation.
- [x] Recherche, pagination, révision, horodatage et état dans Data. API market:read sur plateformes activées seulement. Tests d’accès, de séparation par plateforme, d’interruption de tâche et de conflit d’identité instrument.
- [x] Import OHLCV public paginé, contrôle des bornes et des doublons, annulation et réparation ciblée. Couverture et CSV sur la vue de 500 intervalles.
- [x] Flux opérateur 1m à la demande, reconnexion, contrôle des horodatages et rattrapage REST borné. Chandeliers et volume dans Data.
- [x] SMA et volume moyen 20, bandes de Bollinger, préchauffage et recalcul après réparation. Catalogue et séries avec permission indicators:read distincte.
- [x] Quotas REST publics partagés par instance Binance. Chargement des fenêtres depuis exchangeInfo, compteurs de poids, plafond de connexions WS et suspensions persistées. Tests de concurrence, refus 418/429 sur données de test, reprise après migration et indépendance des instances.
- [x] Suivi continu depuis Data, par plateforme publique, symbole et intervalle. Contrôle opérateur, idempotence, audit et retrait à la désactivation. Reprise depuis un curseur persistant, avec vérification des clôtures déjà enregistrées. Test de partage avec le graphique et arrêt du dernier abonnement sur fournisseur de test.
- [x] Profil standard configurable depuis Settings, révisions et contrôle de concurrence. Recalcul des derniers résultats après modification et redémarrage. État de chaque série disponible dans Data et en lecture agent indicators:read. Migration marché 004 vers 005 testée avec un point en préchauffage et une clôture à huit décimales.
- [x] Flux agent de marché : lecture détaillée et santé des plateformes activées, WebSocket `/api/v1/ws` sur le listener agent avec `market:read`, enveloppe commune, heartbeat, capacité de sockets séparée et révocation/expiration vérifiées pendant le flux.
- [x] Contrôle plateforme, capacité et intervalle sur les lectures opérateur comme agent ; mesure d'horloge non bloquante pour la synchronisation catalogue ; reprise automatique de la première page sur conflit 409 dans Data.
- [x] Fournisseur de test étendu au suivi continu, au flux WebSocket agent, aux lectures détaillées de plateforme et au redémarrage sur conflit 409 dans le contrat Playwright.
- [x] Paramètres indépendants par indicateur (SMA, volume moyen, bandes de Bollinger), profils nommés révisionnés avec création idempotente, sortie `middle` des bandes, cache borné des séries calculées invalidé à chaque écriture de bougie et catalogue complémentaire de filtres Binance (`MAX_NUM_ORDERS`, `MAX_NUM_ORDER_LISTS`, `MAX_NUM_ALGO_ORDERS`, `MAX_NUM_ORDER_AMENDS`, `MAX_NUM_ICEBERG_ORDERS`, `ICEBERG_PARTS`, `MAX_POSITION`, `TRAILING_DELTA`) vérifié sur le catalogue public réel (3 736 instruments).
- [x] Changements de limites sous réservations concurrentes, incidents 418/429 isolés par fabrique, lectures concurrentes, quota agent (20 lectures avant refus), révocation et reprise sous charge couverts par tests Rust et `tests/integration/load_check.py`. La campagne de charge prolongée (paliers, paires et runs multiples) relève de la recette 06-F de la phase 6.

## Mesures et contrôles

Validation locale du 23 décembre 2026 sur la base `ae71ce4` complétée par les changements de finition de la phase 0 (commit suivant), sous Windows 11 build 26300.10253, Rust 1.96.0, Node 24.13.0, npm 11.8.0, Python 3.14.7 et Docker Desktop 4.103.0 (Engine 29.10.2, Compose v5.8.1, backend WSL 2 / WSL 3.0.5.0).

| Contrôle | Commande | Résultat |
|---|---|---|
| Formatage Rust | `cargo fmt --check` | Réussi |
| Analyse Rust | `cargo clippy --locked --workspace --all-targets -- -D warnings` | Réussi, aucune erreur |
| Tests Rust | `cargo test --locked --workspace` | 23 réussis, 0 échec, 3 ignorés (réseau public et harnais de contrat) |
| Compilation Rust | `cargo build --locked` | Réussie |
| Migration de schéma | `python tests/integration/upgrade.py` | Réussie : schémas historiques applicatif 003/007 et marché 004 vers 010/006, droits, rejeu d’indicateur et délai d’import vérifiés |
| Frontend | `npm ci`, `npm run lint`, `npm run check`, `npm run build` | Réussis : Prettier, svelte-check 0 erreur et 0 avertissement, build Vite |
| Playwright | `npx playwright test` | 7 réussis, 1 ignoré (test public conditionné par `PUBLIC_CATALOG_TEST=1`) |
| Contrat Playwright | `PM_CONTRACT_TEST=1 npx playwright test` | 1 réussi |
| Image de production | `docker compose build` | Réussie, image Linux amd64 `pulsemantis:0.1.0` |
| Processus Linux | `docker build --no-cache -f deploy/Dockerfile.check .` | Réussi : UID 10001, réseau désactivé, santé, SPA, API, préférences et SIGTERM |
| Recette Compose | `python tests/integration/compose_smoke.py` | PASS : boucle locale, non-root, lecture seule, volume, redémarrage, tâche ; `capabilities` absente sans agent |
| Recette TLS privée | `python tests/integration/tls_smoke.py` | PASS : TLS, HSTS, authentification, `capabilities`, OpenAPI, port agent non publié, routes opérateur masquées |

La recette 00-A à 00-E inclut désormais le comptage inchangé des migrations après réouverture, la persistance des préférences locales, la navigation sans appel d’ordre, les erreurs 404/413/422 structurées, la préservation des codes agent (`INVALID_PAGE`, `UNSUPPORTED_INTERVAL`) et l’absence de découverte agent sur le port opérateur.

Mesure exploratoire Windows en debug : p95 de 3,26 ms sur 100 GET `/api/v1/health` séquentiels via Playwright. Aucune conclusion de tenue sous charge.

Les essais réseau public Binance (catalogue, import BTCEUR, flux 1m, `tests/integration/watch_restart.py`) n’ont pas été rejoués pendant cette validation locale ; le scénario Playwright correspondant est ignoré sans `PUBLIC_CATALOG_TEST=1`. Le test depuis un second poste physique reste à effectuer avec `remote_smoke.py` après application de la règle de pare-feu. Cargo signale uniquement un repli vers la copie de fichiers pour son cache incrémental Windows, sans avertissement de code.

### Reprise phase 1 — validation locale du 23 décembre 2026

Contrôles exécutés après l’ajout du flux agent, des lectures détaillées de plateforme, du contrôle des capacités sur les lectures opérateur, de la reprise de pagination et du passage en version 0.1.1. L’image 0.1.1 a été reconstruite et vérifiée sous Docker ; aucun essai réseau public n’a été relancé.

| Contrôle | Commande | Résultat |
|---|---|---|
| Formatage Rust | `cargo fmt --check` | Réussi |
| Analyse Rust | `cargo clippy --locked --workspace --all-targets -- -D warnings` | Réussie, aucune erreur |
| Tests Rust | `cargo test --locked --workspace` | 24 réussis, 0 échec, 3 ignorés (réseau public et harnais de contrat) |
| Compilation Rust | `cargo build --locked` | Réussie |
| Migration de schéma | `python tests/integration/upgrade.py` | Réussie : schémas 003/007 vers courant, jeton sans droits ajoutés, délai d’import et rejeu d’indicateur vérifiés |
| Frontend | `npm run lint`, `npm run check`, `npm run build` | Réussis : Prettier, svelte-check 0 erreur et 0 avertissement, build Vite ; marque `PulseMantis` et version `v0.1.1` dans la barre latérale, mention au-dessus des titres retirée |
| Playwright hors réseau | `npx playwright test` | 7 réussis, 1 ignoré (test public conditionné par `PUBLIC_CATALOG_TEST=1`) |
| Contrat Playwright | `PM_CONTRACT_TEST=1 npx playwright test` | 1 réussi : détail/santé agent, refus plateforme désactivée et scope, WebSocket agent avec révocation, suivi continu sur fournisseur de test, reprise après 409 |
| Image de production 0.1.1 | `docker compose build` | Réussie, image Linux amd64 `pulsemantis:0.1.1`, SPA avec version déplacée |
| Processus Linux 0.1.1 | `docker build --no-cache -f deploy/Dockerfile.check .` | Réussi : UID 10001, réseau désactivé, santé, SPA, API, préférences, SIGTERM |
| Recette Compose 0.1.1 | `python tests/integration/compose_smoke.py` | PASS : boucle locale, non-root, lecture seule, volume, redémarrage, tâche |
| Recette TLS privée 0.1.1 | `python tests/integration/tls_smoke.py` | PASS : TLS, HSTS, authentification, `capabilities`, OpenAPI, routes opérateur masquées |
| Limites | Réseau Binance public, second poste LAN/VPN, charge prolongée | Non rejoués dans cette passe |

### Clôture phase 1 — validation du 23 décembre 2026 en version 0.1.2

Contrôles exécutés après l’ajout des paramètres indépendants par indicateur, des profils nommés, du cache borné, du catalogue complémentaire de filtres, de la correction des flux peu actifs (silence toléré jusqu’à 90 s, STALE sans fermeture de l’interface), de l’isolation des smoke tests Compose/TLS vis-à-vis du fichier `.env` local et du passage en 0.1.2.

| Contrôle | Commande | Résultat |
|---|---|---|
| Formatage Rust | `cargo fmt --check` | Réussi |
| Analyse Rust | `cargo clippy --locked --workspace --all-targets -- -D warnings` | Réussie, aucune erreur |
| Tests Rust | `cargo test --locked --workspace` | 32 réussis, 0 échec, 3 ignorés (réseau public et harnais de contrat) |
| Compilation Rust | `cargo build --locked` | Réussie |
| Migration de schéma | `python tests/integration/upgrade.py` | PASS : schémas 003/007 vers courant, profil standard migré (périodes 20, écart 2), checkpoint enrichi de `middle`, jeton sans droits, délai d’import |
| Catalogue public | `cargo test --locked -p exchanges public_catalog -- --ignored --nocapture` | PASS : 3 736 instruments, filtres complémentaires réels parsés |
| Flux public | `cargo test --locked -p exchanges public_stream -- --ignored --nocapture` | PASS sur 3 passages (latence réseau variable de 2,6 à 15,5 s) |
| Frontend | `npm run lint`, `npm run check`, `npm run build` | Réussis : Prettier, svelte-check 0 erreur et 0 avertissement, build Vite |
| Playwright hors réseau | `npx playwright test` | 7 réussis, 1 ignoré (test public conditionné par `PUBLIC_CATALOG_TEST=1`) |
| Contrat Playwright | `PM_CONTRACT_TEST=1 npx playwright test` | 1 réussi, inclut les profils nommés lus par l’agent (`profile=short`, 404 `UNKNOWN_PROFILE`) |
| Parcours public | `PUBLIC_CATALOG_TEST=1 npx playwright test tests/market.spec.js -g "Synchronisation publique"` | 1 réussi (52,5 s) : catalogue Binance réel, import de 1 008 clôtures 1h, CSV 500 lignes, indicateurs, bandes, profils, flux 1m BTCEUR et suivi continu |
| Reprise suivi public | `PUBLIC_CATALOG_TEST=1 python tests/integration/watch_restart.py` | PASS : clôture manquée récupérée, retrait durable, persistance après redémarrage et profil r2 |
| Charge bornée | `python tests/integration/load_check.py` | PASS : 200 lectures indicateurs concurrentes en 1,35–1,36 s, quota agent de 20 lectures puis `QUOTA_EXCEEDED`, seconde identité disponible, révocation et refus 401 |
| Benchmark lectures | `python tests/integration/market_read.py` | Médianes avant cache : candles 41,70 ms, coverage 10,62 ms, indicators 29,45 ms (p95 60,91 / 25,84 / 49,09). Après cache : 38–50 / 9–16 / 30–44 ms selon les passages, écart non significatif dominé par la connexion HTTP du client Python sous Windows debug. Comportement du cache couvert par tests unitaires (borne 32, génération, invalidation). |
| Image de production 0.1.2 | `docker compose build` | Réussie, image Linux amd64 `pulsemantis:0.1.2` |
| Processus Linux 0.1.2 | `docker build --no-cache -f deploy/Dockerfile.check .` | Réussi : UID 10001, réseau désactivé, santé, SPA, API, préférences, profil et SIGTERM |
| Recette Compose 0.1.2 | `python tests/integration/compose_smoke.py` | PASS : boucle locale, non-root, lecture seule, volume, redémarrage, tâche ; variables UI surchargées pour rester indépendant du `.env` local |
| Recette TLS privée 0.1.2 | `python tests/integration/tls_smoke.py` | PASS : TLS, HSTS, authentification, `capabilities`, OpenAPI, port agent non publié, routes opérateur masquées |
| Limites | Campagne de charge prolongée (paliers, 20 paires, runs) | Non exécutée ; prévue par la recette 06-F. Les médianes HTTP locales restent bruitées sur cet hôte Windows debug. |

## Phases suivantes non réalisées

- [x] 2 — SDK et worker isolé, versionnage, diagnostics, édition UI et agent.
- [x] 3 — Moteur, risque, ledger, simulation, snapshots et BACKTEST.
- [x] 4 — PAPER, orchestration, portefeuille, supervision et contrôle des données.
- [ ] 4 — Essai 04-H interposte et clôture du MVP.
- [ ] 5 — DEMO, exécutions externes, reprise et réconciliation.
- [ ] 6 — Durcissement, sauvegardes, incidents, charge et catalogue étendu.
- [ ] 7 — LIVE optionnel, sous réserve de revue et d’autorisation explicite. Aucun ordre réel en test.

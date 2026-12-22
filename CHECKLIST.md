# Suivi de livraison — spécification 0.3.2

## Phase 0 — validation locale avancée, recette Compose ouverte

- [x] Workspace Rust, lockfiles, Axum, SPA de production, routes directes à 375 et 1440 px, préférences locales.
- [x] Deux bases SQLite, WAL, clés étrangères, transactions, migrations et réouverture. Par base, deux connexions en lecture seule et une en écriture, au plus 32 écritures en attente. Test de saturation et d’indépendance.
- [x] Registre et contrats initiaux, refus des modes incompatibles. Un connecteur embarqué et une fabrique réservée aux tests.
- [x] API agent locale désactivée par défaut, découverte OpenAPI filtrée, audit, expiration, rotation, révocation et quota. Limites séparées de 32 traitements HTTP opérateur et 8 agent. Test de contrats sur les réponses de l’API système et du catalogue.
- [x] Migration du schéma applicatif 003 et 007 vers 009 avec conservation du délai d’import du schéma 007 et d’un jeton système sans élévation de droits. Il ne s’agit pas d’une migration depuis une installation 0.2.0, dont aucun fichier n’a été fourni.
- [x] Docker Desktop Linux amd64, validation Compose et compilation multi-stage. Test BuildKit sans réseau externe sous UID 10001, santé des bases et accès SPA, arrêt par SIGTERM et persistance après relance du processus.
- [ ] Démarrage Compose, exposition locale, racine en lecture seule et volume nommé après remplacement du conteneur. Sur ce poste, les conteneurs restent à l’état Created, même avec la commande id sans réseau ni volume. Même résultat pour Compose après redémarrage de Docker Desktop et avec l’image intégrant le profil v1. Le dernier conteneur de test est resté sans PID et sans heure de démarrage. Journal local du backend : échec d’écoute grpcfuse sur vsock:4099, réseau inactif. Cause à confirmer. Test reproductible dans tests/integration/compose_smoke.py.
- [ ] Déploiement TLS et filtrage réseau à valider avant accès distant. CI configurée, aucune exécution distante effectuée.

## Phase 1 — marché en cours

- [x] Catalogue public Binance Spot par reqwest et rustls, sans identifiants. Test réel explicite ayant retourné 3 733 instruments lors du premier passage. Les filtres de prix, quantité, quantité market et notionnel sont normalisés en décimaux. Pas de validation d’ordre.
- [x] Activation et désactivation locales depuis Settings, commandes idempotentes, journal, limitation de fréquence et respect de Retry-After sur 418/429. Synchronisation explicite asynchrone, capture atomique, conservation après désactivation.
- [x] Recherche, pagination, révision, horodatage et état dans Data. API market:read sur plateformes activées seulement. Tests d’accès, de séparation par plateforme, d’interruption de tâche et de conflit d’identité instrument.
- [x] Import OHLCV public paginé, contrôle des bornes et des doublons, annulation et réparation ciblée. Couverture et CSV sur la vue de 500 intervalles.
- [x] Flux opérateur 1m à la demande, reconnexion, contrôle des horodatages et rattrapage REST borné. Chandeliers et volume dans Data.
- [x] SMA et volume moyen 20, bandes de Bollinger, préchauffage et recalcul après réparation. Catalogue et séries avec permission indicators:read distincte.
- [x] Quotas REST publics partagés par instance Binance. Chargement des fenêtres depuis exchangeInfo, compteurs de poids, plafond de connexions WS et suspensions persistées. Tests de concurrence, refus 418/429 sur données de test, reprise après migration et indépendance des instances.
- [x] Suivi continu depuis Data, par plateforme publique, symbole et intervalle. Contrôle opérateur, idempotence, audit et retrait à la désactivation. Reprise depuis un curseur persistant, avec vérification des clôtures déjà enregistrées. Test de partage avec le graphique et arrêt du dernier abonnement sur fournisseur de test.
- [x] Profil standard configurable depuis Settings, révisions et contrôle de concurrence. Recalcul des derniers résultats après modification et redémarrage. État de chaque série disponible dans Data et en lecture agent indicators:read. Migration marché 004 vers 005 testée avec un point en préchauffage et une clôture à huit décimales.
- [ ] Flux agent, paramètres indépendants par indicateur, profils supplémentaires, mesures de charge et cache, catalogue complémentaire et essais prolongés.
- [ ] Étendre le fournisseur de test au parcours complet de configuration, flux et isolations. Vérifier les changements de limites sous charge, les filtres complémentaires et les incidents sous charge.

## Mesures et contrôles

Vingt tests Rust hors réseau et deux tests publics lancés séparément. Huit scénarios Playwright passés sous Edge avec synchronisation publique. Rustfmt, Clippy, Prettier, svelte-check et build Vite réussis. Le scénario public BTCEUR importe 1 008 bougies 1h du 1er janvier au 12 février 2025 exclu. Il vérifie la couverture sans trou, 500 lignes de données CSV, le refus d’accès aux indicateurs sans permission, la moyenne des 20 premières clôtures, le changement de période de 20 à 5 et la conservation des données brutes, puis l’arrivée de données 1m en direct. Le test public tests/integration/watch_restart.py a confirmé la reprise d’une clôture BTCEUR 1m manquée pendant un arrêt du processus, puis la persistance du nouveau profil, du retrait du suivi et de la bougie après un second redémarrage. Un premier essai Edge a montré un état DISCONNECTED. Le scénario final vérifie READY pour un flux partagé avant et après rechargement, puis pour un démarrage sans graphique ouvert, sans garantie de disponibilité continue. Cargo a signalé un repli vers la copie de fichiers pour son cache incrémental Windows.

Mesure exploratoire sous Windows en debug, 100 GET /api/v1/health séquentiels via Playwright. Avant évolution du stockage, p95 de 3,44 puis 8,35 ms. Après évolution, 3,83 ms avec bases de marché vides, puis 4,80 et 3,34 ms dans les suites avec catalogue public. Dernier passage avec historique et indicateurs, p95 de 2,97 puis 3,77 ms avec quotas partagés. Avec la vue de suivi continu, p95 de 3,12 puis 3,49 ms. Avec la configuration des indicateurs, p95 de 3,82 ms. Aucune conclusion de gain ou de tenue sous charge.

## Phases suivantes non réalisées

- [ ] 2 — SDK et worker isolé, versionnage, diagnostics, édition UI et agent.
- [ ] 3 — Moteur, risque, ledger, simulation, snapshots et BACKTEST.
- [ ] 4 — PAPER, orchestration, portefeuille, supervision, contrôle des données et essai LAN.
- [ ] 5 — DEMO, exécutions externes, reprise et réconciliation.
- [ ] 6 — Durcissement, sauvegardes, incidents, charge et catalogue étendu.
- [ ] 7 — LIVE optionnel, sous réserve de revue et d’autorisation explicite. Aucun ordre réel en test.

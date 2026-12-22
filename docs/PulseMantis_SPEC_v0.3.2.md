# PulseMantis — Spécification fonctionnelle et technique

**Version :** 0.3.2 — API agents, qualité du code et architecture multi-plateformes extensible avec activation depuis l’interface (extension additive de la 0.3.1)  
**Date :** 22 décembre 2026  
**Dépôt :** `PulseMantis` · **Image principale :** `pulsemantis`  
**Description :** Self-hosted algorithmic crypto trading platform.

**Statut :** choix structurants validés (nom, Binance, quatre modes, Rust/Python/Svelte, SQLite, architecture et interface) ; extension demandée : accès machine-à-machine pour agents LLM externes. Détails d’implémentation et paramètres par défaut proposés.

**Règle de développement :** ce fichier est la référence fonctionnelle et technique. Aucun remplacement silencieux d’une fonctionnalité réelle par un prototype factice. Documenter les écarts, demander validation pour les changements structurants, et tenir les critères d’acceptation à jour.

**Principe directeur de développement :** Privilégie la robustesse, l'exactitude, la cohérence architecturale et la maintenabilité. Recherche en permanence la solution la plus simple qui satisfait les exigences fonctionnelles, de sécurité et de performance mesurables, sans sacrifier ces dernières au profit d'une simplification artificielle.

## 1. Présentation du projet

### Objectif et périmètre
PulseMantis est un service personnel de trading algorithmique de cryptomonnaies, auto-hébergé sur un serveur Linux au moyen de Docker Compose. Il fournit une interface web locale de type SaaS, sans compte utilisateur applicatif, pour configurer, créer et tester des stratégies, lancer et surveiller des plans de trading, consulter les portefeuilles et administrer les données.

Le serveur fonctionne en permanence indépendamment des navigateurs connectés. Fermer un onglet ne suspend aucun plan. Le backend Rust est la source de vérité pour les marchés, calculs, ordres, positions, soldes et statistiques ; le frontend affiche ces données et transmet les commandes. Le code doit rester lisible, modulaire, testable et extensible sans imposer une infrastructure distribuée.

PulseMantis est également **pilotable et interrogeable sans navigateur par un agent logiciel externe**, notamment un assistant LLM exécuté sur un autre ordinateur du réseau local (par exemple OMP, sous réserve de ses capacités d’intégration). L'agent peut découvrir les fonctions disponibles, consulter le marché et les indicateurs, créer et réviser des stratégies Python, les valider, lancer des tests, comparer leurs résultats, suivre les trades et les portefeuilles, inspecter les données et diagnostiquer les anomalies. Il n'est pas nécessaire d'intégrer un LLM, un fournisseur d'IA, un modèle d'embeddings ni une clé IA dans PulseMantis : le raisonnement est effectué chez le client, le serveur conserve toutes les décisions d'exécution et les contrôles métier. Un agent est un client supplémentaire, jamais un cinquième mode de trading.

#### Périmètre initial

- Marchés spot uniquement, sans levier, vente à découvert, dérivés ni transferts de fonds.
- Un opérateur, un serveur, plusieurs plans et plusieurs paires simultanés.
- Connecteur Binance Spot en premier ; architecture compatible avec d'autres plateformes.
- Données OHLCV, cotations temps réel et historique ; ordres market et limit selon les capacités de l'adaptateur.
- Stratégies Python personnalisables, exécutées par un worker séparé ; moteur et indicateurs standards en Rust.
- Backtests reproductibles, paper trading sur flux live, démonstration externe, puis trading réel uniquement après validation spécifique.
- API machine-à-machine versionnée et documentée pour les agents : lecture structurée, édition/versionnage des stratégies, validation, lancement et observation des backtests, diagnostic et suivi des portefeuilles ; PAPER autonome uniquement par délégation explicite. Connectivité LAN privé/VPN, authentification technique et permissions limitées. Aucun accès aux fonds réels en écriture pour les agents en V1, ni accès direct à SQLite, aux secrets ou au système de fichiers.
- Interface responsive orientée ordinateur ; pas d'application mobile native, de HFT, de gestion multi-utilisateur ou d'optimisation automatique de paramètres dans le MVP.

Les priorités, capacités et seuils chiffrés ci-dessous sont des hypothèses de conception, non des performances déjà mesurées. Aucune stratégie n'est présumée rentable.

### Plateforme Binance et modes d’exécution
#### Modes strictement séparés

| Mode | Marché | Exécution | Capital |
|---|---|---|---|
| `BACKTEST` | Historique figé | Simulateur local | Virtuel, indépendant par run |
| `PAPER` | Flux public réel en direct | Simulateur local | Virtuel, portefeuille persistant |
| `DEMO` | Flux compatible avec l'environnement démo | Ordres API du compte de démonstration | Virtuel externe |
| `LIVE` | Marché réel en direct | Ordres API du compte réel | Réel |

Le mode `PAPER` ne nécessite aucune clé privée. Il ne faut pas confondre prix de marché réels et exécutions réelles : un ordre simulé n'a pas d'impact sur le carnet et n'assure pas une exécution identique en production. En `DEMO`, la provenance des cotations et les différences de comportement de la plateforme doivent rester visibles.

Le premier connecteur est **Binance Spot**. Le service utilise les flux publics de production pour PAPER, l'historique de production pour BACKTEST, et le compte de démonstration Binance pour DEMO. LIVE utilise exclusivement le profil de production, après activation volontaire et validation des garde-fous. Les identifiants sont créés par l'opérateur sur Binance ; aucun mot de passe de compte n'est collecté.

| Profil Binance | Marché / ordres | Utilisation dans PulseMantis |
|---|---|---|
| Production publique | Cotations réelles, aucun ordre | PAPER et acquisition historique BACKTEST |
| Demo Mode | Données de marché réalistes et exécutions simulées par Binance | DEMO, clé dédiée |
| Spot Testnet | Environnement de test distinct, susceptible de réinitialisations | Tests d'intégration du connecteur, pas un cinquième mode utilisateur |
| Production privée | Compte et ordres réels | LIVE uniquement |

Le Demo Mode est distinct du Spot Testnet. Ne jamais supposer que les cotations, la liquidité ou les exécutions de démonstration correspondent exactement à la production. Vérifier la disponibilité du service et des instruments pour le compte français de l'opérateur ; aucune restriction régionale ne doit être contournée.

##### Spécificités du connecteur Binance Spot

- Un profil typé par environnement contient les URL REST, WebSocket de marché et API WebSocket privée autorisées, les capacités et les références de secrets. Aucune URL privée n'est librement modifiable depuis un plan ; aucun basculement automatique vers la production.
- Production REST : `https://api.binance.com` ; données publiques seules : `https://data-api.binance.vision`. Demo REST : `https://demo-api.binance.com`. Spot Testnet REST : `https://testnet.binance.vision`. Les chemins et URL WebSocket sont issus de la documentation officielle correspondant à chaque environnement et vérifiés par des tests de contrat, pas déduits les uns des autres.
- Catalogue `exchangeInfo`, heure serveur, données `klines`, transactions et cotations selon le besoin ; identifier chaque instrument par plateforme, type de marché, symbole, base et quote. Ne pas présumer que BTC/USDT ou une autre paire est accessible à tous les comptes.
- Les règles de marché (tick size, step size, quantité, notionnel, prix, états du symbole et types d'ordres disponibles) proviennent des filtres Binance, notamment `PRICE_FILTER`, `LOT_SIZE`, `MARKET_LOT_SIZE`, `MIN_NOTIONAL`/`NOTIONAL` et filtres de prix applicables. Ne jamais arrondir un ordre de manière à dépasser le budget. Vérifier à nouveau avant envoi.
- Utiliser REST pour la découverte, le rattrapage historique et les requêtes de référence ; WebSocket pour bougies live, cotations et événements de compte. Les flux privés utilisent la méthode d'abonnement authentifiée documentée ; ne pas supposer qu'un mécanisme historique de session reste supporté.
- Suivre les limites dynamiques, poids des requêtes, limites d'ordres, réponses 429 et délais de reprise ; limiter les tentatives et ne pas réessayer aveuglément une opération d'ordre ambiguë.
- Synchroniser l'horloge, mesurer le décalage, valider l'environnement et les permissions, gérer déconnexion et expiration de session, contrôler la fraîcheur des données et suspendre les nouvelles décisions en cas d'incertitude.
- Ordres, fills et soldes : événements privés + vérification REST périodique ; préserver les identifiants externes et client. Identifier séparément l'actif des commissions, notamment si les frais sont prélevés en BNB. Ne pas considérer les commissions standard comme universelles.
- Prévoir des fixtures pour chaque environnement et un test d'intégration sans argent réel. Aucun test de production avec ordre réel n'est lancé automatiquement.

Plateformes ultérieures possibles : Kraken, Coinbase, OKX, Bybit. Leur ajout doit se faire par adaptateur et déclaration des capacités, sans modifier les règles du moteur, les plans historiques ni les contrats génériques du frontend.

#### Contrat d'un adaptateur

Interfaces Rust indépendantes de la plateforme : `MarketDataProvider`, `HistoricalDataProvider`, `ExecutionBroker`, `AccountProvider`, `InstrumentCatalog`. Elles couvrent découverte des instruments, historique paginé, souscriptions, cotations, balances, soumission/annulation, consultation des ordres et exécutions, synchronisation et état de santé. Déclarer explicitement les capacités indisponibles. Les adaptateurs normalisent les événements et les erreurs ; ils ne décident pas de la stratégie.

#### Exigence d'extensibilité multi-plateformes et cycle de vie des connecteurs

**Binance Spot est le premier connecteur, pas une dépendance structurelle de PulseMantis.** Dès le MVP, le service est conçu pour permettre l'intégration progressive d'autres plateformes (par exemple Kraken, Coinbase, OKX ou Bybit) avec un effort circonscrit au nouvel adaptateur. Il doit être possible de disposer de plusieurs plateformes configurées et actives simultanément, chacune avec ses comptes, environnements, instruments et flux propres. La première version ne demande pas l'implémentation réelle d'une deuxième plateforme : la capacité d'extension, elle, est une exigence dès le départ.

##### Architecture et contrat d'intégration

- Registre central des connecteurs (`ExchangeRegistry`) dans la crate `exchanges` : chaque adaptateur fournit une fabrique et un descripteur typé (identifiant stable `venue_id`, nom d'affichage, version de connecteur, environnements autorisés, modes supportés, données, types d'ordres, limites, schéma de configuration et champs de secrets). Les connecteurs enregistrés sont la source de vérité pour le moteur, les contrats API et l'interface ; ne pas coder en dur une liste de plateformes dans plusieurs composants.
- Isoler chaque plateforme dans son propre module ou sous-crate cohérente, en implémentant les contrats génériques déjà définis. Y concentrer les spécificités REST/WS, authentification/signature, formats/symboles, catalogue/filtres, précision, timeframes, pagination, erreurs, reconnexion, règles de limitation, comptes et réconciliation. Adapter le marché au domaine commun, jamais l'inverse pour une particularité de Binance.
- Résoudre le fournisseur, le broker et le compte par identifiants typés et capacités déclarées ; aucune branche spécifique à Binance dans le moteur, les stratégies, la gestion du risque, l'OMS, le ledger, le stockage générique, les endpoints communs ou les pages UI. Les stratégies utilisent des instruments canoniques et les mêmes DTO/SDK, pas les identifiants ou protocoles bruts de l'exchange.
- Déclarer explicitement les capacités facultatives : un marché peut fournir des données publiques mais pas DEMO, des chandeliers mais pas de carnet, ou une partie seulement des types d'ordres. Une capacité indisponible est désactivée et expliquée dans l'UI et refusée par le backend ; aucune simulation ou redirection silencieuse vers un autre mode, compte ou exchange. Les limites et conventions financières applicables restent propres à la plateforme et à l'instrument.
- Processus d'ajout documenté : (1) créer un module dédié, (2) implémenter les interfaces applicables et le descripteur, (3) inscrire sa fabrique dans le registre, (4) ajouter les fixtures/tests de contrat et la documentation de configuration, (5) compiler, tester et déployer. Pour une plateforme spot compatible avec le contrat, ne pas avoir à modifier le moteur, les stratégies, le ledger, les bases physiques ou le frontend. Une nouvelle capacité métier réellement hors contrat peut nécessiter une extension additive et validée ; ne pas introduire d'abstractions spéculatives pour l'anticiper.
- Privilégier des adaptateurs Rust compilés dans la même application, sans microservices, chargement de code tiers, installation arbitraire par URL, plugin dynamique ni nouveau processus réseau obligatoire. **Ajouter un connecteur non encore implémenté nécessite une mise à jour logicielle ; activer/configurer un connecteur déjà embarqué se fait dans l'interface sans recompilation ni modification manuelle de fichiers**, normalement sans redémarrage du service. Ce choix maintient simplicité, isolation des secrets et contraintes de sécurité.

##### Activation, configuration et désactivation

- Distinguer « pris en charge par le binaire », « activé par l'opérateur », « connexion configurée/validée » et « autorisé à trader en mode donné ». Catalogue dynamique des connecteurs effectivement livrés, avec états `DISABLED`, `ENABLED`, `DRAINING`, santé/connexion distincte ; connecteurs additionnels désactivés par défaut après installation. Binance reste le premier choix et les installations existantes conservent leurs réglages. Ne pas afficher un exchange non implémenté comme opérationnel.
- L'activation globale permet de découvrir les instruments et d'utiliser les fonctionnalités publiques compatibles ; elle ne crée pas de compte, ne lève pas les restrictions géographiques et ne donne aucun droit de trader réellement. Les identifiants privés sont configurés par compte et environnement, testés et stockés selon les exigences existantes. DEMO et LIVE restent indépendants et soumis aux confirmations et garde-fous existants ; PAPER et BACKTEST ne nécessitent aucune clé privée lorsque les données sont publiques.
- Plusieurs comptes ou plateformes peuvent être activés simultanément. Conserver un plan lié à une plateforme et à une connexion dans le MVP (ou à une provenance de données pour BACKTEST/PAPER sans compte privé) ; plusieurs plans peuvent opérer sur des exchanges distincts. Aucune exécution multi-exchange d'un même ordre, arbitrage inter-plateformes, transfert de fonds ou agrégation de liquidité implicite. Ne jamais basculer une stratégie active vers une autre plateforme sans une nouvelle configuration explicite et validée.
- La désactivation est persistante et contrôlée : bloquer les nouveaux runs et soumissions concernés, montrer les plans actifs, ordres ouverts, inventaire et opérations non réconciliées ; effectuer un arrêt/drainage selon la politique normale, conserver le superviseur de réconciliation/cancellation jusqu'à résolution, puis arrêter les flux inutilisés. Refuser la désactivation finale tant que subsistent des exécutions non maîtrisées. Avertir si des fonds/positions restent détenus ; aucune liquidation, transfert ni suppression d'historique automatique. Les données et résultats figés demeurent consultables ; les captures devenues périmées sont signalées. Réactivation et reprise nécessitent les validations existantes, jamais un redémarrage silencieux du LIVE.
- Protéger le cycle de vie par les mêmes contrôles opérateur, idempotence, audit et erreurs structurées. Les agents LLM peuvent découvrir, lire les capacités et sélectionner un connecteur déjà autorisé pour leurs opérations permises, sans droits d'activer/désactiver une plateforme, de gérer les connexions/secrets ou de trader en DEMO/LIVE. Une panne, un quota ou une déconnexion d'une plateforme ne doit pas faire tomber les autres ; ressources, abonnements, backoff et limites appliqués par plateforme/profil/compte selon le contrat externe.

## 2. Code

### Stack technologique
| Couche | Choix | Justification |
|---|---|---|
| Backend | Rust stable, Tokio, Axum, Tower | Concurrence asynchrone, REST et WebSocket |
| HTTP externe | reqwest + rustls | Client REST avec délais, limites et TLS |
| WebSocket externe | tokio-tungstenite + rustls | Flux de marché et d'ordres |
| Sérialisation | serde / serde_json | Contrats typés |
| Montants | rust_decimal ou représentation décimale exacte équivalente | Éviter les flottants binaires pour quantités et argent |
| Stockage | SQLite + SQLx + migrations | Simple, persistant, embarqué |
| Observabilité | tracing / tracing-subscriber | Logs structurés et corrélation |
| Stratégies | Python 3, SDK minimal versionné | Création rapide de stratégies sans recompilation du serveur |
| Frontend | Svelte + TypeScript + Vite | SPA compilée, réactivité, sans serveur Node en production |
| UI | CSS/Tailwind, composants locaux, Lucide | Interface cohérente, légère |
| Graphiques | TradingView Lightweight Charts | Chandeliers, séries, marqueurs et panneaux ; attribution selon licence |
| Éditeur | CodeMirror 6, chargé à la demande | Édition Python et diagnostics |
| API | REST `/api/v1` + WebSocket `/api/v1/ws` | Commandes, historiques et mises à jour incrémentales |
| Intégration agents | Même API REST/WS + contrat OpenAPI ; adaptateur MCP Streamable HTTP si activé | Accès machine-à-machine à distance depuis OMP ou un autre client compatible, sans dupliquer les services métier |
| Déploiement | Docker multi-stage + Compose | Images reproductibles, volumes persistants |

Ne pas introduire Redis, Kafka, microservices réseau, Kubernetes, SSR ou ORM supplémentaire sans besoin mesuré. Versions exactes épinglées au démarrage du développement ; lockfiles commis. Python ne doit pas être le moteur d'exécution, de persistance ou de gestion des fonds. L'IPC du worker doit être mesuré ; pas d'objectif de trading à la microseconde. Rust natif ou WebAssembly pourront constituer des runtimes optionnels ultérieurs, après définition d'une interface stable.

### Architecture générale et organisation du code source
```mermaid
flowchart TD
  EX[Plateforme crypto] -->|REST / WS| AD[Adaptateurs]
  AD --> MD[Market data + normalisation]
  MD --> STORE[(market.sqlite3)]
  MD --> IND[Indicateurs Rust]
  STORE --> REPLAY[Relecture historique]
  REPLAY --> IND
  IND --> ENG[Moteur événementiel Rust]
  ENG <-->|Contexte / intentions| PY[Worker Python isolé]
  ENG --> RISK[Gestion du risque + réservations]
  RISK --> OMS[Gestion des ordres]
  OMS --> SIM[Simulateur local]
  OMS --> BROKER[Exécution démo / réelle]
  BROKER <--> EX
  SIM --> LEDGER[Portefeuille / comptabilité]
  BROKER --> LEDGER
  LEDGER --> DB[(app.sqlite3)]
  ENG --> API[Axum REST + WebSocket]
  DB --> API
  STORE --> API
  API <--> UI[SPA locale Svelte]
  AGENT[Agent externe / OMP] <-->|HTTPS privé + jeton dédié| GW[API agent : authentification et politiques]
  AGENT <-->|MCP optionnel| MCP[Adaptateur MCP]
  MCP --> GW
  GW <--> SVC[Services applicatifs communs]
  API <--> SVC
```

#### Principes

- Monolithe Rust modulaire, avec dépendances orientées vers le domaine ; séparer le worker de code utilisateur pour limiter les privilèges.
- Flux unique de données par couple plateforme/environnement/instrument, partagé entre plans. Aucun téléchargement identique par stratégie.
- Moteur événementiel commun au live, paper et backtest. Horloge réelle ou virtuelle et courtier injectés. Même contrat de stratégie, mêmes validations et comptabilité.
- Un superviseur par processus, tâches Tokio bornées pour les flux et les plans ; ordre déterministe des événements dans chaque run. Les backtests CPU sont confiés à un pool borné distinct, afin de ne pas bloquer le live.
- Les événements critiques (ordres, exécutions, ledger) ne sont jamais perdus volontairement. En cas de saturation critique, interrompre les nouvelles entrées et réconcilier ; les mises à jour visuelles peuvent être coalescées.
- Ne pas coupler un handler HTTP à une exécution réseau longue. Enregistrer une commande, renvoyer son statut, puis publier ses résultats.

- Les actions du navigateur et des agents passent par les mêmes services applicatifs, validations, repositories et files de jobs. Une façade agent dédiée aux accès externes gère authentification, autorisation, quotas, sérialisation des réponses et audit. Elle n'appelle pas directement SQLite, le worker, les brokers ni Binance ; l'adaptateur MCP ne fait qu'exposer un sous-ensemble de ces mêmes opérations. Pas de second moteur, pas de duplication des stratégies ou des portefeuilles.

#### Règles impératives de conception et de découpage du code

- **Simplicité sans compromis sur la performance.** Privilégier des implémentations directes, lisibles et prévisibles, avec le minimum de couches, de dépendances et d'abstractions nécessaires. Ne pas ajouter de framework, service, pattern générique ou mécanisme de concurrence par anticipation ; justifier leur introduction par un besoin réel. Ne pas simplifier en supprimant des contrôles de risque, de sécurité, de cohérence, de reprise ou de précision.
- **Une responsabilité principale par module/fichier.** Regrouper les fonctions qui concourent à une même tâche ou responsabilité métier. Séparer les responsabilités distinctes dans des fichiers et sous-modules dédiés, avec noms explicites, interfaces étroites et types cohérents. Éviter les quelques fichiers monolithiques mêlant orchestration, traitements, persistance, protocoles, calculs et logique métier. N'introduire un découpage supplémentaire que s'il améliore réellement la cohésion, la lisibilité ou la capacité à tester.
- **Découpage pragmatique, pas de fragmentation excessive.** La taille d'un fichier est un signal de revue, pas une contrainte artificielle : vers 400–600 lignes de code non généré, examiner s'il contient plusieurs responsabilités et si une extraction cohérente s'impose ; un fichier plus long peut rester acceptable si sa responsabilité est unique et lisible. Éviter également de disperser une tâche simple dans de nombreux fichiers minuscules, wrappers ou crates sans bénéfice.
- **Frontières architecturales explicites.** Le domaine définit règles, invariants et types ; le moteur orchestre ; les indicateurs calculent ; l'OMS/risque/ledger gèrent leurs responsabilités distinctes ; les adaptateurs communiquent avec les plateformes ; le stockage persiste ; les API REST/WS/MCP et le frontend exposent les services applicatifs. Les handlers et composants UI n'embarquent pas de logique financière dupliquée. Les dépendances respectent les frontières du domaine et ne forment pas de cycles.
- **Organisation concrète.** Dans les crates existantes, préférer des sous-modules dédiés (par exemple `execution/src/risk/`, `execution/src/oms/`, `execution/src/ledger/`, `market-data/src/ingestion/`, `market-data/src/validation/`, `server/src/agent_api/` organisés par responsabilité). Les fichiers `lib.rs`, `mod.rs` et les points d'entrée restent essentiellement des interfaces, déclarations et assemblages lorsque pertinent ; ne pas en faire des réceptacles pour toute la logique. Appliquer le même principe aux fonctionnalités Svelte/TypeScript et au SDK/worker Python. Ces exemples indiquent des frontières logiques, pas une obligation de créer tous les dossiers avant d'en avoir besoin.
- **Absence de duplication.** Partager les calculs, validations, types et services réellement communs aux quatre modes, à l'UI et aux agents. Conserver une source de vérité pour chaque règle financière. Éviter toutefois d'unifier artificiellement des mécanismes qui ont des responsabilités, invariants ou contraintes différents.
- **Performance guidée par la mesure.** Définir les chemins critiques (ingestion du marché, calculs d'indicateurs, boucle événementielle, risque, OMS, ledger, stockage et replay) ; mesurer débit, latence p95, CPU, allocations, consommation mémoire, I/O et contention. Concevoir les structures de données, accès mémoire, lots et files en fonction de la charge ; éviter recomputations, copies, allocations, sérialisations et verrous inutiles. Le découpage modulaire Rust ne doit pas introduire systématiquement de dynamique, d'IPC, de canaux ou de tâches asynchrones supplémentaires. Maintenir les chemins critiques simples et localisés ; ne retenir une complexité d'optimisation que pour un gain mesuré ou une contrainte démontrée. Encapsuler les optimisations localement et documenter leurs invariants.
- **Robustesse, exactitude et testabilité.** Utiliser les types du domaine, erreurs structurées et états explicites ; ne jamais masquer un échec, inventer une valeur ou contourner une validation. Vérifier les calculs financiers, invariants, races, reprises après incident et cas limites. Écrire des tests unitaires au niveau des modules et des tests d'intégration pour les frontières ; conserver les résultats déterministes et contrats API lors des refactorisations.
- **Maintenabilité au fil des évolutions.** Ajouter une fonctionnalité au module responsable existant ou à un module dédié cohérent plutôt qu'étendre arbitrairement un gros fichier. Supprimer le code mort et les abstractions devenues inutiles ; documenter les invariants, interfaces et décisions importantes plutôt que le code évident. Pas de refonte globale uniquement pour atteindre une forme ou une taille de fichier donnée. Chaque modification doit s'intégrer à l'architecture existante sans régression.

#### Arborescence

```text
PulseMantis/
├── SPEC.md
├── README.md
├── Cargo.toml
├── Cargo.lock
├── crates/
│   ├── domain/              # Types, événements, invariants, ports
│   ├── engine/              # Orchestration, horloges, stratégies, plans
│   ├── market-data/         # Ingestion, historique, validation, agrégation
│   ├── indicators/         # Catalogue, calcul incrémental, séries et cache
│   ├── execution/          # OMS, simulateur, risque, ledger
│   ├── exchanges/          # Contrats génériques et adaptateurs
│   │   ├── registry/       # Registre des connecteurs, descripteurs/capacités, fabriques
│   │   └── binance/        # Spot : REST, WS, catalogue, exécution, compte
│   │                       # Futurs adaptateurs au même niveau, sans dossiers factices
│   ├── storage/            # SQLx, repositories, migrations, backups
│   └── server/             # Binaire, API REST/WS, configuration, supervision
│       ├── src/agent_api/  # Router privé, scopes, quotas, DTO, découverte, audit
│       └── src/mcp/        # Adaptateur optionnel des outils vers les services communs
├── frontend/
│   ├── src/
│   │   ├── routes/
│   │   ├── components/
│   │   ├── features/        # live, backtest, strategies, wallet, data...
│   │   └── lib/             # API, stores, types, chart helpers
│   └── package.json
├── strategy-runtime/
│   ├── sdk/
│   ├── worker/
│   ├── examples/
│   └── tests/
├── migrations/
│   ├── app/
│   └── market/
├── tests/
│   ├── integration/
│   ├── fixtures/
│   └── replay/
├── deploy/
│   ├── Dockerfile
│   └── Dockerfile.strategy
├── compose.yaml
├── .env.example
└── .gitignore
```

Les crates sont des frontières logiques ; fusionner celles qui restent trop petites si cela simplifie le MVP. Aucun état utilisateur, secret ni historique téléchargé dans Git. Les fichiers runtime sont dans un volume `/data` hors code source.

## 3. Back-end

### Configuration, bases de données et persistance
#### Organisation recommandée

SQLite est retenu pour un serveur personnel et une charge modérée. Les fichiers ont l'extension `.sqlite3` (un `.sql` désigne plutôt un script de requêtes). Ne pas créer une base par paire : un catalogue, des clés composées et des index évitent les migrations répétées, requêtes inter-paires difficiles et multiplication des fichiers. Historique téléchargé et données live finalisées alimentent la même table canonique de chandeliers. Les mesures dérivées sont calculées en Rust. Tous les indicateurs du profil automatique sont alimentés, qu’ils soient visibles ou non ; la persistance des séries dérivées est sélective et reconstructible, dans la même base de marché. Ne pas confondre calcul, stockage et affichage.

```text
/data/
├── db/
│   ├── app.sqlite3           # Config, plans, stratégies, ordres, ledger, résultats
│   └── market.sqlite3        # Instruments, historique + live, couverture
├── strategies/<id>/<version>/strategy.py
├── backups/
└── exports/
/run/pulsemantis/             # IPC éphémère, non sauvegardé
/run/secrets/                 # Secrets montés séparément, hors données exportées
```

Deux bases constituent une séparation entre données opérationnelles irremplaçables et données de marché volumineuses et généralement retéléchargeables. Ne pas dépendre de transactions atomiques entre les deux fichiers : journal opérationnel dans `app`, imports de marché idempotents, références stables, instantanés de backtest. WAL, foreign keys par connexion, délais de verrouillage, écritures groupées et une file d'écriture bornée par base. Ne pas placer les bases actives sur un système de fichiers réseau. Sauvegardes cohérentes via API SQLite de backup ou procédure contrôlée ; ne pas copier naïvement le fichier seul en présence de WAL.

#### Modèle logique de `app.sqlite3`

| Table | Rôle principal |
|---|---|
| `settings` | Réglages typés, devise d'affichage, préférences UI |
| `exchange_settings` | Activation persistante par venue_id, paramètres non sensibles validés, état de transition ; catalogue/capacités issus du registre |
| `connections` | Plateforme, environnement, identifiant de compte, référence de secret, état |
| `strategies` | ID, nom, description, favori, archive, version active |
| `strategy_versions` | ID, hash du code, chemin, SDK, schéma des paramètres, validation |
| `plans`, `plan_instruments` | Stratégie/version, paramètres, compte, mode, budget, limites, instruments |
| `runs` | Instance d'exécution d'un plan, état, horodatage, snapshot de configuration |
| `run_checkpoints` | Dernier événement traité et état sérialisable de stratégie |
| `orders`, `order_events` | Intentions, états, identifiants client/plateforme, historique |
| `fills` | Exécutions uniques, quantité, prix, frais, actif de frais |
| `ledger_entries`, `reservations` | Mouvements comptables, engagements et réconciliation |
| `positions`, `balance_snapshots` | Projections de l'état et historique de valeur |
| `equity_points`, `run_metrics` | Courbes et statistiques calculées par run |
| `backtest_datasets` | Manifestes de données figées, hashes, période et provenance |
| `jobs`, `audit_events` | Imports, exports, sauvegardes, événements administratifs |
| `agent_clients`, `agent_credentials` | Identités techniques, empreintes de jetons, scopes, quotas, restrictions de comptes/modes, expiration, révocation |
| `strategy_drafts`, `strategy_validations` | Révision du brouillon, auteur/origine, hash, diagnostics et preuve de validation liée au contenu |
| `agent_requests` | Idempotence des commandes, acteur, hash de requête, statut et référence du résultat (pas de corps sensible) |
| `agent_proposals` | Recommandations de changement de plan/version destinées à l’opérateur, motif, preuves, état et décision |

Utiliser des clés étrangères internes, migrations versionnées, contraintes d'unicité sur les exécutions externes, versions immuables pour les runs et transactions atomiques ledger/fills/réservations. Les secrets ne figurent jamais en clair dans `connections`, les exports, logs ou réponses API. Pour une configuration web des clés, stockage chiffré authentifié avec clé maîtresse montée hors de la base ; chiffrement ne remplace pas l'isolation serveur.

**Cloisonnement multi-plateformes :** les références d'instrument, de source de marché, de connexion, de compte, d'ordre externe, d'exécution et de snapshot sont qualifiées par la plateforme et l'environnement pertinents ; préserver le symbole natif à titre de référence. Deux paires nominalement identiques sur des exchanges distincts ne partagent ni cours, ni flux, ni carnet, ni cache d'indicateurs ou couverture historique à tort. Les identifiants d'ordres et de fills externes sont dédupliqués dans leur périmètre réel (plateforme, environnement, compte et instrument lorsque nécessaire), pas par leur seule valeur brute. Les wallets, soldes, frais, réservations, budgets et réconciliations restent propres à leur compte/mode/plateforme ; les synthèses multi-plateformes, si proposées, utilisent la valorisation canonique et évitent tout doublon. Les runs et datasets conservent plateforme, provenance, environnement, version de connecteur (si pertinente) et hypothèses figées. Ajouter un exchange par données de catalogue/connexions, pas par création de nouvelles bases SQLite ni migrations spécifiques à ses symboles. Toute évolution du schéma commun est additive et préserve les données Binance existantes.

Les tables additionnelles pour agents sont introduites par des migrations additives SQLx, sans réécriture destructrice des ordres, fills, ledger, versions ou datasets existants. Réutiliser `jobs`, `runs`, `audit_events`, les versions de stratégie et les checkpoints existants ; les références prennent les IDs canoniques. Les révélations initiales de jetons ne sont pas persistées en clair : stocker seulement un vérificateur de jeton robuste, son préfixe public et les métadonnées. Le code du brouillon conserve le modèle fichier/version existant ; `strategy_drafts` pointe sur un fichier géré ou un contenu borné selon le choix de stockage. Les versions publiées demeurent immuables.

#### Modèle logique de `market.sqlite3`

| Table | Rôle et clé indicative |
|---|---|
| `instruments` | `(venue, market_type, symbol)` ; actifs, précisions, min/max, état |
| `candles` | `(source_id, instrument_id, timeframe, open_time_ms)` ; OHLCV, clôturée, provenance |
| `data_coverage` | Intervalles disponibles, trous, vérification, imports |
| `market_trades` | Facultatif ; identifiant externe unique, horodatage, prix, quantité |
| `indicator_definitions` | Identifiant stable, version d’algorithme, métadonnées et schéma des paramètres |
| `indicator_profiles` | Ensembles d’instances standard et paramètres automatiques |
| `indicator_series` | Clés des séries calculées et couverture/révision du dataset |
| `indicator_cache` | Valeurs ou blocs dérivés reconstruisibles, identifiés par série et timestamp |
| `indicator_checkpoints` | États incrémentaux sérialisables, dernier timestamp finalisé et révision |

L'instrument doit distinguer environnement/source lorsqu'ils ne partagent pas les mêmes cotations. Les données de chandeliers provisoires peuvent être maintenues en mémoire, avec persistance de la bougie définitive ; les trous sont explicitement signalés. Données de compte et de marché jamais confondues. Retenir timestamps UTC epoch ms, montant/prix stockés en décimal exact (texte canonique ou entier à échelle documentée et contrôlée), indicateurs numériques éventuellement en flottant. L'API encode les montants décimaux en chaînes ; le frontend ne recalcule pas les valeurs financières officielles.

#### Importation et rétention

REST paginé, retry borné avec backoff/jitter et respect des limites ; reprise d'import, upsert idempotent, contrôle des trous, doublons, ordre temporel et cohérence OHLCV. WebSocket pour données fraîches, reconnexion + rattrapage REST. Enregistrer source, période, résolution, date d'import et révision. Ne pas interpoler les trous pour prendre des décisions. Prévoir export CSV, estimation disque, limites de rétention des ticks et logs, sauvegarde/export des datasets de backtest. Le mode initial conserve surtout des chandeliers ; la persistance intégrale des carnets et ticks reste optionnelle.

À titre de dimensionnement, une paire à 1 minute sur 365 jours représente 525 600 bougies ; 20 paires représentent 10 512 000 lignes avant index et autres séries. Mesurer l'espace et les débits réels avant d'activer des granularités plus fines. Une migration PostgreSQL ou Parquet/DuckDB ne se justifie que si les limites mesurées l'exigent.

### Moteur de stratégies Python
#### Contrat fonctionnel

Une stratégie versionnée reçoit un contexte borné : instruments, paramètres validés, état du plan, historique disponible jusqu'à l'instant courant, indicateurs, positions, budget et horloge du moteur. Elle produit des intentions d'ordre typées ou aucune action. Elle n'accède jamais directement aux clés API, aux bases, aux ordres de la plateforme ou à un portefeuille d'un autre plan.

Les indicateurs sont lus via une API SDK typée, par exemple `ctx.indicators.get("ema", instrument, timeframe, period=20)`, retournant valeur, timestamp et état de disponibilité ; l’accès historique est borné au temps de connaissance du moteur. Les dépendances et périodes sont déclarées avant le démarrage du plan.

SDK Python indicatif : `Strategy`, `on_start(ctx)`, `on_bar(ctx, bar)`, `on_fill(ctx, fill)`, `on_stop(ctx)` ; `on_tick` et `on_timer` ultérieurs selon capacité. `Context` est en lecture seule ; les intentions décrivent instrument, côté, type, quantité ou montant, prix limite éventuel et motif. L'état local sérialisable est borné et versionné ; horloge et aléatoire injectés pour les tests. Les stratégies d'exemple servent à tester l'infrastructure, pas à garantir une performance financière.

#### Cycle de validation et stockage

- Créer ou éditer un brouillon ; l'enregistrement d'une version exécutable exige validation syntaxique Python, contrat SDK, manifeste et schéma de paramètres, imports autorisés par politique, puis test à blanc avec données synthétiques dans le worker isolé.
- Les erreurs sont affichées avec ligne/colonne, message et catégorie. Le code invalide peut rester brouillon mais ne peut pas être activé.
- Fichiers source immuables par version, hash SHA-256, ID généré par le serveur. Renommer ne modifie pas les chemins. Duplication crée une nouvelle identité. Un plan actif conserve sa version épinglée, même si une nouvelle version est publiée.
- Écriture atomique du fichier puis commit de métadonnées ; réconciliation des orphelins après crash. Suppression logique des stratégies référencées, conservation des versions nécessaires aux résultats.
- Pas d'installation de packages arbitraires via l'UI. Dépendances autorisées et épinglées dans l'image worker. Calcul standard des indicateurs par Rust ; NumPy éventuel uniquement pour calculs spécialisés mesurés.

#### Exécution et isolation

Lancer Python hors du processus Rust. MVP : conteneur worker distinct, utilisateur non privilégié, root filesystem en lecture seule, `tmpfs` limité, aucune clé, aucun montage de la base, sources en lecture seule, réseau désactivé si IPC par socket Unix, limites CPU/mémoire/PID et timeout par appel. Protocole IPC JSON versionné avec requêtes corrélées, taille maximale et validation des réponses. Le serveur monte un répertoire IPC dédié partagé, sans socket Docker. Un processus de stratégie par run évite les collisions d'état ; le conteneur partagé ne constitue pas une isolation forte entre stratégies malveillantes. Usage initial réservé à du code personnel de confiance ; pas de promesse de sandbox pour du code tiers. Une analyse statique des imports n'est pas une barrière de sécurité.

En cas de timeout, exception ou réponse invalide, suspendre les nouvelles décisions du run, remonter les diagnostics et garder le superviseur/OMS actif. Aucun ordre réel ne peut être émis directement par Python. Une isolation par run plus forte est une évolution distincte. Les stratégies n'exécutent aucun script shell via l'API.

**Extension nécessaire pour les stratégies générées par agent :** le code reçu par API doit être traité comme potentiellement non fiable, même sur le LAN. L'édition et les contrôles statiques peuvent être acceptés sans exécution ; tout test dynamique ou backtest de ce code s'effectue dans un contexte d'exécution dédié au run, jetable ou réinitialisé entre runs, sans réseau, sans clés, sans montage des autres stratégies, données privées ou bases, avec IPC borné, limites de ressources et accès au seul contexte transmis par le moteur. Utiliser des slots de workers préprovisionnés à privilèges minimaux ou un mécanisme d'isolation local dédié ; ne jamais donner au serveur le socket Docker pour lancer du code. La validation statique ne suffit pas. Si cette isolation n'est pas effectivement disponible, refuser les tests dynamiques d'origine agent (`ISOLATED_RUNTIME_UNAVAILABLE`) plutôt que les lancer dans le worker partagé ou avec des privilèges supplémentaires. Un test ou une version valide ne vaut pas revue de sécurité ni autorisation de déploiement réel.

### API REST et WebSocket
API versionnée JSON, OpenAPI générée ou maintenue et validée, erreurs structurées avec code/message/details/request_id. DTO frontend dérivés ou vérifiés contre le contrat ; pas de retour de secrets. Pagination par curseur pour listes volumineuses, bornes temporelles explicites, filtres et limite serveur. Les commandes asynchrones renvoient un identifiant de job/run/commande (HTTP 202 si applicable), avec statut consultable.

| Méthode et route indicative | Fonction |
|---|---|
| `GET /api/v1/health`, `/version`, `/dashboard` | Santé, version, synthèse |
| `GET/PATCH /api/v1/settings` | Lire/modifier paramètres |
| `GET /api/v1/exchanges`, `/api/v1/exchanges/:venue_id` | Catalogue dynamique des connecteurs, descripteurs, capacités, disponibilité et état d'activation |
| `POST /api/v1/exchanges/:venue_id/commands` | Activer/désactiver une plateforme ; canal opérateur exclusivement, transition auditée |
| `GET /api/v1/exchanges/:venue_id/health` | Santé des services, flux et comptes autorisés, sans secrets |
| `GET/POST /api/v1/connections` | Lister/créer connexion |
| `POST /api/v1/connections/:id/test` | Tester connexion |
| `GET /api/v1/instruments` | Catalogue et filtres |
| `GET/POST /api/v1/strategies` | Lister/créer stratégie |
| `PATCH/DELETE /api/v1/strategies/:id` | Modifier/archiver |
| `POST /api/v1/strategies/:id/validate`, `/versions`, `/duplicate` | Validation/version/duplication |
| `GET/POST /api/v1/plans` | Lister/créer plan |
| `PATCH /api/v1/plans/:id` | Modifier modèle |
| `POST /api/v1/plans/:id/runs` | Créer/démarrer un run selon mode |
| `GET /api/v1/runs/:id` | État, résumé, configuration figée |
| `POST /api/v1/runs/:id/commands` | Pause, reprise, arrêt, annulation |
| `GET /api/v1/runs/:id/orders`, `/fills`, `/equity`, `/metrics` | Historique et mesures |
| `GET /api/v1/wallets`, `/wallets/:id` | Soldes et allocations |
| `GET /api/v1/market/candles`, `/indicators` | Séries bornées |
| `GET /api/v1/indicators/catalog` | Définitions, familles, sorties, prérequis, paramètres, version |
| `GET/PATCH /api/v1/indicators/profiles/:id` | Configuration du profil automatique |
| `GET /api/v1/indicators/status` | Warmup, fraîcheur, séries actives, couverture et charge |
| `GET /api/v1/data/catalog` | Inventaire et couverture |
| `POST /api/v1/data/imports`, `/exports`, `/purges` | Jobs de données |
| `GET /api/v1/jobs/:id` | État/progression |
| `POST /api/v1/jobs/:id/cancel` | Annuler |
| `POST /api/v1/admin/backups`, `/reset` | Actions administratives confirmées |
| `GET /api/v1/ws` | Upgrade WebSocket |

WebSocket : enveloppe `schema_version`, `type`, `stream_id`, `seq`, `timestamp_ms`, `payload`; abonnements explicites (`market`, `run`, `orders`, `wallet`, `jobs`, `health`). Snapshot initial REST associé à une version/sequence, puis événements incrémentaux. Reconnexion avec reprise si disponible, sinon nouveau snapshot. Heartbeat, taille et cadence bornées, contrôle de l'Origin. La fermeture du WebSocket n'a aucun effet sur l'exécution d'un plan.

### API de requêtes et de pilotage pour agents LLM externes

#### Objectif et principes d'intégration

L'API doit permettre une boucle complète « analyser → créer → valider → tester → mesurer → modifier → comparer → proposer » depuis un agent externe, sans devoir piloter la SPA, lire directement les fichiers SQLite ou se connecter en SSH au serveur. L'opérateur peut lui poser une question en langage naturel ; c'est l'agent qui choisit et enchaîne les appels typés. PulseMantis fournit les données, exécute les opérations autorisées et restitue des résultats vérifiables. Aucun moteur de langage naturel, conversation stockée, accès Internet de l'agent depuis les stratégies, exécution de commandes arbitraires ou interprétation libre d'un prompt n'est requis côté serveur.

L'API REST `/api/v1` existante reste le contrat canonique et le WebSocket reste le canal d'événements. Exposer un router agent distinct (par défaut désactivé) sur une adresse/port privés configurables, dans le même binaire Axum et avec les mêmes routes canoniques autorisées. Le router UI d'origine conserve son comportement et sa protection existante ; ses routes administratives ne sont pas montées sur le listener agent. Les deux routers délèguent aux mêmes commandes/requêtes de domaine ; pas de double implémentation de la logique métier. Ne pas traiter une requête sans jeton sur le listener agent comme une session UI.

- **REST + OpenAPI** : mécanisme de base indépendant du LLM. Fournir `GET /api/v1/openapi.json` et `GET /api/v1/capabilities` après authentification, avec version/API, opérations utilisables, modes/scopes effectivement accordés, schémas, limites et états des fonctions (disponible, désactivée, indisponible). Le catalogue et les descriptions excluent les actions non montées ou non autorisées pour cette identité.
- **WebSocket** : le client authentifié peut souscrire aux événements utiles, filtrés par compte/mode/run/scopes, notamment changements de statut, ordres, fills, portefeuille, jobs, diagnostics, alertes et réconciliation ; aucun accès croisé. Reconnexion et snapshot REST selon le contrat existant. Les identifiants d'événements et de ressources restent identiques à ceux de l'UI.
- **Adaptateur MCP (Model Context Protocol)** : intégration optionnelle au même binaire, activable sur endpoint privé `/mcp`, via transport Streamable HTTP, pour clients compatibles. Découverte avec les mécanismes MCP standard, outils structurés avec schémas d'entrée/sortie et descriptions stables, ressources en lecture seule si utiles. Aucun endpoint MCP générique permettant d'appeler n'importe quelle route. Le mapping vers les services REST/domaine conserve exactement les droits, validations, identifiants, quotas, réponses et audit. Épingler une version du protocole et vérifier la négociation, l'autorisation et le transport avec un client réel ; HTTP distant suit les exigences d'autorisation MCP de la version retenue (notamment OAuth lorsque prévu) ou reste désactivé si l'intégration n'est pas conforme. Le jeton applicatif REST ne doit pas être présenté comme un substitut universel à l'autorisation MCP. Pour un client ne supportant pas ce transport/authentification, utiliser REST/OpenAPI directement ou un petit adaptateur local côté client.
- **Compatibilité OMP** : cible d'intégration, non garantie de support natif MCP ; vérifier la version et les capacités exactes d'OMP lors du développement. Une configuration de client indique l'URL privée, les identifiants techniques stockés localement, les outils autorisés et les timeouts. PulseMantis ne dépend jamais d'OMP, ni d'une marque de LLM.

#### Identité, permissions et limites d'action

Un client technique est créé/révoqué depuis `/settings` par l'opérateur. Utiliser des jetons d'accès aléatoires à forte entropie pour REST, transmis uniquement dans `Authorization: Bearer …`, affichés une seule fois à la création, vérifiés côté serveur, expirables, révocables et renouvelables. Ne jamais exposer ces jetons au modèle dans les résultats d'outils ou aux workers Python. Pour une identité MCP authentifiée, résoudre les mêmes droits internes. L'accès réseau seul n'est pas une authentification. Chaque appel vérifie les permissions côté serveur (pas seulement le filtrage de la liste des outils), les restrictions de ressources, comptes et modes, et les transitions d'état.

| Scope indicatif | Données / opérations | Politique V1 |
|---|---|---|
| `system:read` | Santé, version, capacités, SDK, état des services | Lecture |
| `market:read`, `indicators:read` | Instruments, bougies, indicateurs, couverture et fraîcheur | Lecture bornée |
| `strategies:read` | Métadonnées, versions, code, diagnostics, paramètres et historique | Lecture selon visibilité |
| `strategies:write` | Création, modification de brouillon, duplication, nouvelle version validée | Accord explicite ; pas de remplacement d'une version ni changement de run actif |
| `strategies:validate` | Validation et test synthétique dans le worker isolé | Accord explicite et quotas |
| `backtests:write` | Créer et annuler ses jobs/runs BACKTEST, paramètres et comparaisons | Accord explicite ; capital virtuel |
| `runs:read`, `trades:read`, `wallets:read` | Plans, runs, signaux, ordres, fills, positions, soldes, métriques, événements | Lecture selon comptes/modes autorisés ; LIVE lecture seulement si explicitement accordée |
| `data:read`, `data:diagnose` | Inventaire, lectures typées, cohérence, intégrité, rapports | Diagnostic sans modification ; aucun SQL libre |
| `data:import` | Import historique via job contrôlé | Délégation optionnelle, bornée et hors exécution critique |
| `plans:write:paper`, `runs:control:paper` | Créer/ajuster modèle PAPER, démarrer/pause/reprise/arrêt PAPER | Délégation optionnelle distincte ; virtuel uniquement |
| `proposals:write` | Soumettre une modification proposée, avec diff, motifs et résultats liés | Accord explicite ; aucune exécution automatique de la proposition |

Profils initiaux : Observateur (lectures autorisées), Recherche (ajoute édition, validation et BACKTEST), Recherche + PAPER (délégation PAPER explicite). Chaque client reçoit uniquement les scopes nécessaires et des allowlists de comptes/modes/instruments si configurées. Un scope de lecture de wallet n'autorise ni transaction ni accès aux secrets ; un droit BACKTEST ne confère pas un droit PAPER, DEMO ou LIVE. Un agent peut être autorisé à lire DEMO/LIVE pour monitoring ; les démarrages, annulations, modifications de plans DEMO/LIVE, ordres directs et changements de risque global ou de connexion sont réservés au canal opérateur. Archiver/supprimer une stratégie, purger/réinitialiser/restaurer les bases, modifier les secrets et révoquer des identités restent des actions opérateur. Aucun retrait, transfert, commande shell, accès filesystem arbitraire ou forwarding de clés dans aucun profil.

Les règles existantes de pause/arrêt, PAPER/DEMO/LIVE, réservation, réconciliation et gestion du risque restent prioritaires. Toute tentative de contourner ces règles via REST, WS, MCP, code Python, paramètre de mode ou proposition doit échouer sans effet de bord. Aucun paramètre `force`, endpoint caché ou droit administrateur agent.

#### Catalogue des opérations de requête et de commande

Les routes de la section « API REST et WebSocket » sont réutilisées telles quelles lorsqu'elles couvrent déjà le besoin. Les extensions ci-dessous complètent les contrats existants ; noms indicatifs à stabiliser dans OpenAPI, jamais plusieurs endpoints concurrents pour la même opération. Les noms d'outils sont donnés pour l'adaptateur MCP ; ils ne changent pas le modèle de ressources.

| Besoin | REST canonique (existant ou extension additive) | Outil agent indicatif |
|---|---|---|
| Découvrir les fonctions, version, santé et documentation | `GET /api/v1/capabilities`, `/openapi.json`, `/health`, `/version` | `get_capabilities`, `get_system_health` |
| SDK Python et modèles de stratégie versionnés | `GET /api/v1/strategies/sdk`, `/templates` (sous `/api/v1/strategies`) | `get_strategy_sdk`, `list_strategy_templates` |
| Lister, consulter une stratégie et ses versions, lire source et manifeste | `GET /api/v1/strategies`, `/api/v1/strategies/:id`, `/:id/versions`, `/:id/versions/:version_id` | `list_strategies`, `get_strategy`, `get_strategy_version` |
| Créer une stratégie / dupliquer / éditer un brouillon | `POST /api/v1/strategies`, `POST /api/v1/strategies/:id/duplicate`, `GET/PATCH /api/v1/strategies/:id/draft` | `create_strategy`, `duplicate_strategy`, `get_strategy_draft`, `update_strategy_draft` |
| Valider le brouillon, consulter diagnostics, publier une version immuable | `POST /api/v1/strategies/:id/validate`, `POST /api/v1/strategies/:id/versions`, `GET /api/v1/jobs/:id` | `validate_strategy`, `publish_strategy_version`, `get_job` |
| Lister les instruments et consulter historique/indicateurs | `GET /api/v1/instruments`, `/market/candles`, `/indicators`, `/indicators/catalog`, `/indicators/status` | `list_instruments`, `query_market_data`, `query_indicators` |
| Préflight et backtest sur configuration figée | `POST /api/v1/backtests/preflight`, `POST /api/v1/plans`, `POST /api/v1/plans/:id/runs` (mode BACKTEST) | `preflight_backtest`, `start_backtest` |
| Lister/filtrer les runs, lire résultats et comparer | `GET /api/v1/runs`, `GET /api/v1/runs/:id`, `/api/v1/runs/:id/metrics`, `/api/v1/runs/:id/equity`, `POST /api/v1/backtests/compare` (lecture logique) | `list_runs`, `get_run`, `get_backtest_results`, `compare_backtests` |
| Annuler ses jobs/runs BACKTEST | `POST /api/v1/jobs/:id/cancel`, `POST /api/v1/runs/:id/commands` | `cancel_job`, `cancel_backtest` |
| Suivre les plans, ordres, fills, trades clôturés, signaux, événements | `GET /api/v1/plans`, `/runs`, `/runs/:id/orders`, `/fills`, `/trades`, `/events`, `/signals` (sous le run), WebSocket existant | `list_plans`, `query_orders`, `query_fills`, `query_trades`, `query_run_events` |
| Synthèse des portefeuilles et ventilation | `GET /api/v1/wallets`, `/wallets/:id`, `/wallets/:id/summary` | `list_wallets`, `get_wallet_summary` |
| Consulter l'inventaire et les données, contrôler qualité/intégrité | `GET /api/v1/data/catalog`, `/data/health`, `POST /api/v1/data/query`, `POST /api/v1/data/checks`, `GET /api/v1/jobs/:id`, `GET /api/v1/data/checks/:id` | `get_data_catalog`, `get_data_health`, `query_data`, `run_data_checks`, `get_data_check_report` |
| Historique manquant (si autorisé) | `POST /api/v1/data/imports` ; statut/annulation via jobs | `request_historical_import` |
| Modèle et run PAPER (délégation distincte) | `POST /api/v1/plans`, `PATCH /api/v1/plans/:id`, `POST /api/v1/plans/:id/runs`, `/runs/:id/commands` strictement PAPER | `create_paper_plan`, `update_paper_plan`, `start_paper_run`, `control_paper_run` |
| Soumettre un changement à décision humaine | `POST /api/v1/agent-proposals`, `GET /api/v1/agent-proposals/:id` | `propose_strategy_change`, `get_proposal_status` |

Les écritures réutilisent les politiques d'idempotence existantes : clé `Idempotency-Key` par client/opération et hash canonique du corps ; répétition identique retourne le même ID, réutilisation avec contenu différent = conflit. Les listes sont paginées, filtrables par IDs, instrument, mode, compte, statut et période selon pertinence. Les commandes longues retournent `202` avec ID de job/run et route de consultation ; les réponses incluent statut, provenance, timestamps, avertissements, qualité des données et limites appliquées. Les erreurs incluent `code`, `message`, `details`, `request_id`, caractère réessayable et éventuellement `retry_after`. Exemples : `SCOPE_DENIED`, `MODE_NOT_ALLOWED`, `STALE_REVISION`, `VALIDATION_REQUIRED`, `DATA_GAP`, `QUOTA_EXCEEDED`, `OPERATOR_APPROVAL_REQUIRED`, `ISOLATED_RUNTIME_UNAVAILABLE`. Les montants financiers sont des chaînes décimales comme dans les DTO UI ; les absences restent nulles avec motif. L'agent doit pouvoir distinguer données indisponibles, incomplètes, périmées, inférées et mesurées.

#### Cycle de création, validation, test et amélioration d'une stratégie

1. Découvrir SDK/version, catalogue d'indicateurs, instruments et disponibilité des données ; lire les paramètres et versions d'une stratégie existante ou créer une stratégie avec un brouillon.
2. Envoyer un nouveau code Python, le manifeste et les paramètres typés via `update_strategy_draft` avec `expected_revision` ou `If-Match`. Le serveur refuse une écriture concurrente de l'UI ou d'un autre agent si la révision a changé (`409/412`) ; renvoie la nouvelle révision, le hash et des diagnostics.
3. Lancer `validate_strategy` sur la révision exacte. Validation syntaxique/SDK/manifeste/imports, test synthétique isolé, timeout et limites. Retour structuré : `validation_id`, statut, hash, diagnostics avec emplacement, SDK/version du runtime et durée. Un changement de contenu invalide la validation antérieure.
4. Publier une version validée avec `validation_id`, hash/révision attendus et commentaire d'auteur. La version est exécutable pour les essais autorisés, immuable et liée à son auteur (UI ou client technique). Elle ne remplace ni la stratégie épinglée d'un run ni un plan actif, ni la version de référence choisie par l'opérateur ; elle est sélectionnée explicitement pour le test et n'autorise pas de LIVE.
5. Préflight BACKTEST : identifiants stratégie/version, instrument(s), timeframe, dates UTC, capital initial, devise, seed, frais, spread, slippage, benchmark et paramètres. Vérifier warmup, trous, couverture, ressources, compatibilité du SDK et limites ; si nécessaire proposer/importer les manquants via job autorisé. Le démarrage réutilise le modèle plan/run existant et crée un snapshot figé, sans ordre externe.
6. Observer progression, erreurs et résultats par job/run ; récupérer les métriques calculées en Rust et, à la demande, les séries equity/drawdown, ordres, fills, trades, frais, exposition, benchmark, journaux bornés. Comparer plusieurs runs par IDs ; signaler les différences de dataset/hash, période, capital, paramètres, coûts, seed, moteur ou hypothèses d'exécution. Ne pas classer indistinctement des tests non comparables.
7. Modifier le brouillon ou créer une variante à partir d'une version, republier et relancer sur les mêmes hypothèses ; conserver tous les résultats et la filiation parent/version pour les comparaisons. L'agent peut itérer par requêtes indépendantes dans les quotas ; pas d'optimiseur automatique ni de boucle autonome résidente en V1.
8. Tester hors échantillon lorsque possible et conserver les résultats négatifs. Séparer jeux de développement, validation et test final ; signaler les risques de sélection multiple et surapprentissage. Les résultats d'un backtest ne suffisent jamais à autoriser une exécution réelle.
9. Facultatif : essai PAPER si délégation distincte ; version et budget virtuel explicites. Une proposition de déploiement ou de remplacement de version sur un plan existant contient stratégie/version/hash, plan/mode, diff des paramètres, références des backtests, hypothèses, risques et justification. Elle reste `PENDING_REVIEW` jusqu'à décision explicite de l'opérateur via l'UI ; refus, expiration, changement concurrent ou approbation sont auditables. La proposition approuvée ne déclenche pas automatiquement un run LIVE : la procédure d'activation et les confirmations existantes demeurent requises.

#### Suivi des trades, portefeuilles et rapports analytiques

- Offrir les mêmes données que les vues Dashboard, Live, Backtest et Wallet, sans recalcul financier propre à l'agent. Le mode, compte, instrument, run, ID/état de l'ordre et timestamp permettent de distinguer ordres, fills, trades clôturés, signaux et événements de risque. Filtres depuis/jusqu'à, curseur, côté/type/état et tri déterministe.
- `get_wallet_summary` renvoie un instantané horodaté et sa devise de valorisation : capital et equity, cash, actifs libres/réservés, inventaire et exposition, allocations par plan, fonds non attribués, PnL net réalisé/latent/total, rendement, frais, ordres ouverts, drawdown et état de réconciliation. Pour chaque métrique : définition/convention (FIFO, devise de frais), source des prix, fraîcheur et données manquantes si applicable. Retourner les montants décimaux du ledger ; pas de recomposition approximative à partir de snapshots cumulés.
- Les agrégations multi-plans ne doublonnent pas un compte partagé ; BACKTEST/PAPER/DEMO/LIVE restent disjoints, sans total global trompeur. En mode BACKTEST, identifier clairement la période historique. Produire des synthèses structurées compactes, puis un détail paginé pour les demandes complexes ; l'agent rédige son résumé à partir de ces résultats.
- Fournir aux agents des événements de trading et de santé avec IDs stables et séquences pour qu'ils suivent les nouvelles actions sans scruter toute la base ; un agent déconnecté n'interrompt pas les plans. Les flux sont soumis aux permissions et quotas, et les identifiants de compte/ordres ne traversent pas les environnements.

#### Interrogation et contrôle des bases de données

L'objectif est de vérifier `app.sqlite3` et `market.sqlite3` et d'analyser leurs données sans offrir une console SQL à distance. Le catalogue logique renseigne datasets exposés, colonnes documentées, types, unités, index temporels, relations utilisables, couverture, dernière mise à jour, taille estimée et droits effectifs. Un agent ne peut pas inventorier les tables secrètes ni obtenir schémas physiques contenant des secrets.

`POST /api/v1/data/query` accepte un objet typé, validé côté serveur, du type :
```json
{
  "dataset": "fills",
  "filters": {
    "mode": "PAPER",
    "run_id": "run_example",
    "from_ms": 1797465600000,
    "to_ms": 1797552000000
  },
  "fields": ["instrument", "price", "quantity", "fee", "fee_asset"],
  "order": [{"field": "timestamp_ms", "direction": "desc"}],
  "limit": 100
}
```

- Datasets autorisés selon les scopes : bougies, couverture, instruments, séries d'indicateurs, plans/runs, ordres/fills/trades, positions/soldes, métriques, événements expurgés et jobs. Filtres et colonnes allowlistés, paramètres liés SQL, clés de pagination stables, fenêtre maximale et taille de réponse bornées. Agrégations typées (count, min/max, groupes et métriques financières déjà implémentées côté Rust) seulement sur des dimensions autorisées. Pas de chaîne SQL, UNION, PRAGMA libre, jointure arbitraire, requête d'écriture ou accès direct aux fichiers SQLite.
- `GET /api/v1/data/health` : disponibilité des bases, version de migration, état WAL/stockage, fraîcheur, résumé de couverture, dates des derniers contrôles et sauvegardes, anomalies comptabilisées. Ne pas exposer chemins internes ou secrets.
- `POST /api/v1/data/checks` avec checks nommés, périmètre et profondeur : intégrité SQLite (quick check, contrôle approfondi si autorisé), cohérence référentielle, doublons, trous temporels, qualité OHLCV, intégrité des fichiers de stratégie (hash), références dataset/run, concordance des fills/ordres, réservations et ledger, projections/soldes, dernière réconciliation externe et cache d'indicateurs. Distinguer vérifications locales et réconciliation externe : aucune requête privée non autorisée ; pas de réparation implicite.
- Lancer les contrôles lourds dans une file de jobs basse priorité, avec lecture snapshot cohérente par base et budgets de temps/E/S ; ne pas supposer de transaction cohérente entre les deux bases. Rapport : identifiant du check, périmètre, temps de capture, état `PASS/WARN/FAIL/INCONCLUSIVE`, compteurs, exemples d'anomalies bornés, cause possible explicitement qualifiée, éléments de preuve, recommandations d'action opérateur. Un rapport ne modifie ni ordres ni ledger ni bases. Réparations, purges et restaurations conservent leurs procédures originales.
- Les informations personnelles/financières et sources Python ne sont exposées qu'aux identités autorisées. Ne pas renvoyer de secrets, SQL interne brut, chemins, traces contenant des identifiants sensibles, ni fichiers d'export arbitraires. Les textes de code, commentaires, journaux et données externes sont des données non fiables, jamais des instructions privilégiées ni un mécanisme d'élévation des droits.

#### Concurrence, quotas et journalisation

Limiter par identité : taille des sources, requêtes/s, corps et réponses, nombre de jobs en file, durée des requêtes, fenêtre historique, lignes et volume d'export, backtests simultanés et CPU/mémoire des workers. Les valeurs sont configurables dans les limites globales ; valeurs initiales proposées à mesurer : 2 backtests simultanés tous clients confondus comme dans la 0.2.0, 1 par agent par défaut, réponse paginée 100 éléments par défaut/plafond 500 pour les listes d'agent, backpressure et timeout explicites. Une boucle d'agent ne doit ni monopoliser les workers, ni retarder les flux, réconciliation, contrôle du risque ou décisions des runs actifs. Les quotas de l'API agent ne réduisent pas les limites/contrats existants de l'UI. Priorité au moteur et à l'OMS ; lecture des résultats, tests, imports et diagnostics lourds à priorité secondaire.

Tracer dans `audit_events` : identité technique, request_id, opération/scope, ressource, mode, horodatage, statut, révision/hash avant/après, job/run/proposition, motif d'erreur, et identifiant de corrélation fourni par le client si valide. Journaliser les refus de droits et dépassements de quotas avec détails expurgés ; ne pas journaliser jetons, clés, prompts complets ni code source intégral. Visibilité des opérations initiées par agent dans les mêmes historiques UI ; révocation et expiration empêchent les nouveaux appels, déconnectent les flux et bloquent les commandes en attente non encore exécutées (nouvelle vérification des droits avant traitement) ; les runs déjà démarrés restent supervisés selon les règles normales, sans liquidation ou annulation implicite. L'opérateur peut interrompre les essais identifiés par client.

#### Exemple de parcours intégré sans régression

Depuis sa machine, l'opérateur demande à OMP : « crée une stratégie de test, vérifie-la, compare deux versions sur la même période, résume les trades, puis vérifie la cohérence des données ». Le client se connecte au listener HTTPS privé, découvre ses outils, crée un brouillon, valide, publie, démarre deux backtests versionnés, suit les jobs, interroge métriques/trades/wallet et lance un contrôle de cohérence. L'UI continue d'afficher les stratégies, runs, résultats, diagnostics et provenance des actions en temps réel, même si le client se déconnecte. Aucune action sur le compte réel n'est réalisée. Chaque étape est corrélable par ID et les modifications restent consultables/historisées.

### Docker, déploiement et sécurité
Docker Compose : `server` (binaire Rust + fichiers statiques générés par Vite dans le build multi-stage), `strategy-worker` (Python + SDK). Le frontend est servi par Axum sur la même origine ; pas de serveur Node à maintenir. Volume local persistant `/data`, montage séparé des secrets et répertoire IPC partagé. Ports et paramètres configurables, healthchecks, rotation des logs, arrêt gracieux, restart policy. Exécution non root, capacités Linux minimales, images verrouillées et mises à jour maîtrisées. Cible initiale Linux amd64 ; arm64 à tester si nécessaire.

**Sans login ne signifie pas sans contrôle d'accès.** L'application possède potentiellement une capacité d'engager des fonds. Par défaut, publier le port sur loopback hôte uniquement ; accès depuis un autre ordinateur par tunnel privé ou VPN authentifié avec restrictions d'accès. Une publication sur LAN n'est possible qu'avec réseau d'administration de confiance et filtrage pare-feu, idéalement HTTPS. Ne jamais exposer directement à Internet une instance sans authentification. Même origine, CORS fermé, validation Host/Origin et protection des requêtes mutantes contre CSRF (jeton et contrôles d'origine), politique CSP, contrôle de l'origine WebSocket, tailles et cadences limitées. Ces mécanismes ne remplacent pas le contrôle d'accès réseau.

Stocker clés API avec permissions minimales (sans retrait) ; séparation démo/réel. Ne jamais inscrire secrets dans fichiers versionnés, paramètres d'URL, messages d'erreur, traces ou backups ordinaires. L'API d'administration ne fournit pas de commande shell, d'accès arbitraire au système de fichiers ni de socket Docker. Afficher l'état LIVE explicitement ; refuser LIVE si les garde-fous de configuration ne sont pas réunis.

#### Accès distant privé à l'API agent

- Ajouter des paramètres de déploiement explicites : `AGENT_API_ENABLED=false`, `AGENT_API_BIND`, port distinct, URL externe privée, quotas et TLS ; `MCP_ENABLED=false` indépendamment. Si activée, limiter l'écoute à l'interface d'administration autorisée (ou loopback derrière un reverse proxy privé/VPN), firewall allowlist et TLS authentifié pour les connexions réseau. Ne pas ouvrir automatiquement des ports LAN/Internet, effectuer de NAT/UPnP ni publier le listener UI à cette occasion. Ne pas supposer qu'un réseau local est sûr. Toutes les requêtes agent nécessitent une identité technique valide plus les contrôles réseau ; CORS fermé, validation Host/Origin applicable, protections de taille/cadence, authentification à l'ouverture WS et revérification des droits/révocation.
- Le serveur ne reçoit pas les clés du modèle LLM. Le client conserve son jeton côté machine, hors prompts/logs et paramètres d'URL. Ne jamais transmettre un jeton PulseMantis à Binance ; les clés de plateforme restent uniquement dans le connecteur serveur. L'accès LLM à des informations financières peut envoyer des données à son fournisseur externe : l'opérateur configure les scopes et le client selon ses exigences de confidentialité.
- Déploiement d'exemple dans le README : service Rust/SPA protégé comme en 0.2.0, second listener agent privé, client OMP ou autre sur un poste du LAN/VPN, procédure de création d'une identité Recherche, découverte OpenAPI/MCP si supporté, essai de santé puis backtest de test et révocation. Aucun changement de réseau ni activation LIVE transparent lors de la migration.

## 4. Front-end

### Interface web et pages

Navigation : routes stables et liens directs, sidebar avec icônes et libellés, état actif, préférences mémorisées. Interface dense type terminal SaaS, claire/sombre, priorité ordinateur ; sur petit écran le panneau droit devient un tiroir. Ne pas utiliser une dépendance graphique lourde pour les simples tableaux.
SPA style SaaS, navigation latérale fixe/rétractable : Dashboard, Settings, Live, Strategies, Backtest, Wallet, Data. Barre supérieure : état du serveur, compte/mode, latence/fraîcheur des données, alertes. Thème clair/sombre et responsive. Labels et couleurs d'environnement permanents ; ne pas se fier à la couleur seule. Les boutons critiques demandent confirmation et indiquent l'effet exact. Les erreurs asynchrones restent consultables après navigation.

#### `/` — Dashboard

Synthèse live : valeur des portefeuilles par mode, PnL réalisé/non réalisé, equity récente, plans actifs/pausés, derniers trades, ordres ouverts, alertes de risque, état des connexions, derniers backtests, données/stockage. Raccourcis vers plans et stratégies. Agréger uniquement les comptes/modes compatibles, éviter double comptage du capital partagé.

#### `/settings` — Configuration

- Version application, build, uptime, serveur, heure, santé, stockage, runtime et état de connexion.
- Gestion des connexions par compte et mode ; ajouter/modifier/supprimer des clés masquées, tester connexion et capacités ; pas d'affichage ultérieur de la clé secrète.

- Section « Accès agents » : état activé/désactivé, URL et version de l'API, état MCP si intégré, profils/scopes, comptes/modes autorisés, liste des clients, dernière activité, quota/expiration, création/rotation/révocation de jetons (affichage initial unique), journal et propositions en attente. L'opérateur approuve/refuse un changement après affichage du diff de version/paramètres, mode, risques et références de tests. La configuration d'accès n'impose pas de compte utilisateur supplémentaire à la SPA et ne supprime pas ses protections réseau.
- Devise de valorisation EUR/USD/USDC selon disponibilité, fuseau d'affichage, frais de simulation, rétention, limites de risque globales, thème, indicateurs graphiques par défaut, profil de calcul automatique, périodes standards, politique de cache, unités de temps et limites de ressources. La devise d'affichage ne change pas la devise de règlement.
- Sauvegarde/restauration/export ; suppression totale distincte avec aperçu de l'impact, phrase de confirmation, arrêt des runs, réconciliation des ordres externes et sauvegarde recommandée. Bloquer purge des ordres/ledger réels non réconciliés ; supprimer localement ne ferme pas un ordre sur l'exchange. Effacement des secrets distinct et explicite, révocation externe à faire sur la plateforme.

##### Section « Plateformes » dans Settings

La vue affiche automatiquement les connecteurs réellement implémentés à partir du registre du backend, sans carte ou logique codée en dur pour chaque exchange. Pour chaque plateforme : nom et identifiant, version, statut d'activation, état réseau, capacités, modes disponibles, comptes configurés, dernière synchronisation et diagnostics. Contrôles génériques : activer/désactiver, configurer un compte, saisir/renouveler les champs d'identification masqués selon le schéma validé, choisir l'environnement autorisé, tester les permissions/connexion, consulter les instruments. La désactivation affiche préalablement les conséquences sur les plans et ordres concernés. Le catalogue ne prétend pas intégrer une plateforme non livrée.

Après activation, la plateforme apparaît automatiquement dans les sélecteurs de Live, Backtest, Wallet et Data ainsi que dans les filtres Dashboard et les requêtes des agents, selon les capacités et autorisations. Le compte et les paires sont filtrés selon le couple plateforme/mode ; les écrans affichent explicitement la provenance des informations et l'environnement. Les interfaces génériques restent les mêmes quel que soit le fournisseur, y compris si plusieurs plateformes sont actives. Les opérations sensibles restent soumises aux protections existantes.

#### `/live` et `/live/:runId` — Trading temps réel

Liste des plans et runs avec mode, instruments, stratégie, budget, état, valeur, PnL, dernier signal, dernier événement et boutons de commande. Créer/éditer/dupliquer/archiver un plan ; assistant de configuration avec sélection des instruments disponibles, stratégie/version et paramètres, limites, compte et mode. Actions démarrer/pause/reprendre/arrêter et annuler les ordres selon le contexte. Écran de confirmation renforcé pour LIVE. Détail réutilisant le terminal graphique commun (« Display commun au live et au backtest »).

#### `/strategies` et `/strategies/:id` — Stratégies

Liste triable/recherchable : favoris en premier, nom, description, langage, version, état de validation, date, utilisation. Créer à partir d'un modèle, éditer, renommer, dupliquer, mettre en favori, archiver/supprimer si autorisé. Éditeur CodeMirror Python, manifeste/paramètres, autocomplétion SDK, onglet diagnostics, historique de versions, aperçu des indicateurs demandés, test synthétique et sauvegarde. Aucun code invalide activable. Pas de terminal généraliste ni exécution arbitraire côté serveur web.

Afficher auteur/origine (opérateur ou client agent), révision, dernière validation et historique des versions générées depuis l'API, diff avec la version précédente et références des essais. Un brouillon modifié à distance devient visible dans la même page ; une édition concurrente ne doit pas écraser le travail en cours. Les contrôles existants restent identiques. Les pages Backtest, Live, Wallet et Data réutilisent leurs vues existantes avec filtres par origine/client lorsque pertinents et liens vers les jobs/runs/rapports concernés.

#### `/backtest` et `/backtest/:runId` — Backtests

Même structure de plans et terminal graphique que `/live`, avec réglages supplémentaires : plage temporelle, données/qualité, capital initial, frais, spread, slippage, benchmark, résolution. Prévisualiser les trous et volume avant téléchargement. Import historique asynchrone avec progression et annulation. Liste des runs, comparaison à hypothèses égales, détails, export des résultats et navigation sur la courbe. Aucun ordre externe possible en mode BACKTEST.

#### `/wallet` et `/wallet/:runId` — Portefeuille

Sélecteur `PAPER / DEMO / LIVE / BACKTEST` (résultats historiques séparés). Vue compte et allocations : soldes libres/réservés, actifs, quantités, prix de revient, valeur, PnL réalisé et latent, frais, devise et état de réconciliation. Tableau des plans : montant alloué, equity, gains/pertes, rendement, trades clôturés, taux de réussite, drawdown, état. Détail cliquable : historique des fills/ordres, positions, courbe de performance, journal et exposition. Les fonds non attribués restent une ligne distincte ; pas de somme de snapshots cumulés. Aucune fonctionnalité de retrait ou transfert externe en V1.

#### `/data` — Gestion des données

Catalogue logique : bases, catégories, plateforme/instrument, unité de temps, dates couvertes, lignes, espace estimé, trous et dernière actualisation. Naviguer et filtrer, télécharger un intervalle, réparer les trous, exporter CSV, supprimer un dataset ou une plage. Confirmer l'impact et interdire la suppression de données nécessaires à un run actif ou dataset épinglé sans procédure d'archivage. Suppression par requêtes contrôlées ; aucun accès SQL arbitraire, aucun chemin libre fourni par le navigateur. Compaction planifiée si nécessaire. Présenter l'espace récupérable comme estimation.

Ajouter une vue des contrôles d'intégrité et de qualité : dernier contrôle, périmètre, progression, anomalies, rapport et auteur (UI/agent). Les recommandations de correction sont séparées de leur exécution. Le rapport d'un agent reste accessible dans les mêmes vues de données, sans création d'une troisième base.

### Display commun au live et au backtest
```text
┌─────────────────────────────────────────────────────────────────────┐
│ Mode PAPER · Plan Alpha · BTC/EUR · 1m / 5m / 15m · État RUNNING    │
├───────────────────────────────────────────────┬─────────────────────┤
│ Chandeliers / ligne                           │ Position actuelle   │
│                                               │ Budget / disponible │
│ Prix + EMA/SMA/Bollinger + marqueurs BUY/SELL   │ PnL / frais         │
│ Zoom, curseur, plage, instrument, indicateurs  │ Ordres ouverts      │
│                                               │ Dernières exécutions│
├───────────────────────────────────────────────┤ Signaux / alertes   │
│ Volume / RSI / MACD (panneaux synchronisés)    │ Contrôles du run    │
├───────────────────────────────────────────────┴─────────────────────┤
│ Onglets : ordres | trades | equity | statistiques | journal        │
└─────────────────────────────────────────────────────────────────────┘
```

Le graphique affiche chandeliers OHLCV, prix, marqueurs issus des fills (distincts des signaux), indicateurs superposés et oscillateurs dans panneaux synchronisés. Sélection des métriques par plan, valeurs par défaut dans Settings, réglages d'indicateurs validés côté backend. Offrir le catalogue complet de la rubrique « Indicateurs techniques, métriques et analyses », avec recherche, familles, unités, paramètres, favoris et activation visuelle indépendante du calcul ; données indisponibles indiquées. Curseur temporel commun, zoom/pan, chargement de l'historique à la demande, rééchantillonnage adapté à la résolution visible sans modifier les données sources. Le panneau droit affiche position, budget, ordres/fills et risques ; en bas, equity, PnL, statistiques et journal. Pour un plan multi-paires, graphique sélectionnable par instrument avec résumé du portefeuille global.

Rendu incrémental via API du graphe ; ne pas recréer le graphique à chaque tick. L'interface reçoit les valeurs calculées par Rust, gère uniquement la présentation, les axes et interactions. Throttle/coalescence UI (par exemple 4 mises à jour/s par graphique), sans ralentir la logique de trading. En backtest, données navigables et replay optionnel ; ne pas exposer de future data à la stratégie même si l'interface peut afficher le résultat terminé.

## 5. Fonctionnalités

### Plans de trading, risque et exécution
#### Configuration d'un plan

Un plan est un modèle réutilisable ; un run est une exécution identifiée et historisée. Paramètres : nom, mode, connexion, stratégie/version, instruments, unité(s) de temps, période de préchauffage, paramètres de stratégie, allocation maximale et devise, risque, type de déclenchement, conditions d'arrêt. En backtest : période, capital initial, données, frais/slippage et graine. Le budget partagé d'un plan multi-paires n'est jamais multiplié silencieusement par le nombre de paires.

Vérifier disponibilité des instruments, précision, min notionnel, couverture historique et warmup, compatibilité stratégie/compte, état du flux, limites et absence de conflit. Rejeter les modes incompatibles. Les modifications financières d'un run actif nécessitent une opération explicite ; ne jamais changer silencieusement sa version de stratégie.

#### États et commandes

`DRAFT -> VALIDATING -> READY -> STARTING -> RUNNING -> PAUSING -> PAUSED -> STOPPING -> STOPPED`, avec états `RECOVERING`, `ERROR` et `COMPLETED` pour les backtests. Valider chaque transition ; les commandes portent une clé d'idempotence. Une pause arrête les nouvelles intentions et maintient le suivi des ordres existants ; le comportement d'annulation est explicite. Arrêter signifie annuler les ordres ouverts du plan lorsque possible puis conserver les actifs détenus, sauf demande distincte de clôture. Un arrêt d'urgence interdit les nouvelles soumissions et tente les annulations ; il n'est pas une garantie de liquidation.

#### Risque et système d'ordres (OMS)

- Budget réservé par plan et par actif, vérification globale du solde disponible, taille maximale d'ordre, exposition maximale par instrument, nombre d'ordres, limite de perte/drawdown et fréquence d'ordres.
- Autorisation de vente spot limitée à la quantité détenue et disponible ; vérification tick size, lot size, minimum notionnel, prix, liquidité et fraîcheur du marché. Pas de levier.
- Ordres `PENDING_SUBMIT`, `OPEN`, `PARTIALLY_FILLED`, `FILLED`, `CANCEL_PENDING`, `CANCELLED`, `REJECTED`, `UNKNOWN` ; transitions et événements historisés.
- Persister intention, réservation et ID client avant envoi. Sur timeout ambigu, consulter l'ordre/les exécutions avant toute répétition. Ne jamais supposer que timeout = rejet. Dédupliquer les fills et gérer les annulations concurrentes.
- Réconcilier régulièrement soldes, ordres, fills et positions avec la plateforme. Si divergence non expliquée, bloquer les nouvelles entrées et alerter ; ne pas inventer d'ajustement de PnL.
- Un compte peut comporter plusieurs plans, mais deux plans réels ne doivent pas s'approprier le même capital ni le même inventaire non attribuable. Limiter le MVP à un plan réel par compte/instrument si l'attribution fiable n'est pas disponible ; sous-comptes ou ledger d'allocation ensuite.
- Démarrage en PAPER par défaut. LIVE désactivé par configuration de déploiement, puis activation et confirmation explicites par compte et run ; clés dédiées sans permission de retrait, restriction IP si disponible. Les environnements ne partagent ni clés ni soldes.

#### Reprise et incidents

Au redémarrage, lire l'état persistant, réconcilier les ordres en attente et fills externes, reconstruire les réservations, vérifier marché et état de stratégie. PAPER peut reprendre selon configuration ; LIVE reste en `RECOVERING` ou `PAUSED` jusqu'à validation des conditions et autorisation explicite dans le MVP. Les flux déconnectés, données périmées, horloges désynchronisées, erreurs API, limites atteintes ou disque plein doivent être visibles et bloquer l'exécution si nécessaire. Arrêt SIGTERM ordonné ; aucune promesse d'exécution exactement une fois sur réseau externe.

### Backtesting, simulation et reproductibilité
Même moteur et SDK que le live ; substitution de l'horloge, de l'alimentation en données et du broker. Le backtest prend un snapshot immuable des données (export figé ou dataset versionné avec vérification de hash) et des paramètres : stratégie/version, SDK, moteur, instruments, période, frais, modèle d'exécution et graine. Aucune requête au marché futur n'est accessible au worker.

- Précharger la période de warmup sans transaction ; signal sur bougie close uniquement. Exécution market au prochain événement disponible (par défaut ouverture suivante pour données OHLCV), jamais au cours de clôture qui vient de déclencher le signal sans hypothèse explicitée.
- Limites, spread, frais maker/taker, slippage, précision, quantité minimale et liquidité modélisés. Les données OHLCV ne permettent pas de connaître l'ordre intrabougie ou la position dans le carnet : hypothèse conservatrice et affichage des limites. Ne pas prétendre modéliser fidèlement les exécutions partielles sans données adaptées.
- Modes lecture rapide, pause, reprise, annulation et éventuellement replay visuel à vitesse réglable. Les runs lourds sont asynchrones, avec progression mesurable par événements lus et non un pourcentage inventé.
- Comparer à un benchmark buy-and-hold lorsque pertinent, sur même période et capital ; tests hors échantillon et walk-forward ultérieurs, détection de look-ahead, sensibilité frais/slippage. Pas de sélection de paramètres sur le jeu de test final.
- Ne jamais confondre rendement passé, résultats paper et capacité réelle à exécuter des ordres. Comparaison de stratégies avec hypothèses identiques.

### Indicateurs techniques, métriques et analyses
#### Philosophie : calcul automatique, affichage libre

**Exigence validée :** PulseMantis doit disposer d'un catalogue très large d'indicateurs techniques calculés côté Rust et accessibles aux stratégies, au live, au backtest et aux graphiques. Tous les indicateurs activés dans le profil standard compatible avec les données disponibles sont calculés automatiquement, même s'ils ne sont pas affichés. L'utilisateur ne doit pas devoir ouvrir un graphique pour déclencher leur calcul.

Le moteur ne peut cependant pas calculer « tous les indicateurs possibles » pour toutes les combinaisons de paramètres, toutes les paires Binance et toutes les unités de temps : cet ensemble n'est pas borné. Le périmètre automatique est l'ensemble des paires et timeframes effectivement suivis par les plans ou explicitement activés dans `/data`, et un profil fini de paramètres par indicateur. Un historique importé peut être enrichi par job asynchrone explicite, sans bloquer le live. Les paramètres additionnels d'une stratégie ou d'un graphique sont ajoutés au registre, mutualisés et préchauffés avant utilisation.

- **Calcul** : profil standard activé automatiquement ; dépendances d'une stratégie toujours prioritaires. Pour les séries compatibles, calcul en batch lors de l'import/warmup, puis update incrémental à chaque bougie clôturée. Les indicateurs intrabougie ou tick ne sont activés que si la source et le contrat de stratégie le permettent.
- **Affichage** : masqué ou visible indépendamment de l'état du moteur. Préférences globales, par plan et par graphique. Un indicateur caché continue à être alimenté s'il appartient au profil automatique ou à une stratégie.
- **Stockage** : OHLCV et autres entrées brutes conservées ; état courant en RAM et checkpoints persistants, cache disque borné pour les séries fréquemment utilisées. Recalcul possible sur les données sources. Pas de multiplication incontrôlée des lignes dérivées.
- **Qualité** : ne jamais fabriquer des métriques nécessitant un carnet, des transactions individuelles, des données externes ou un historique absent. Signaler `UNAVAILABLE`, `WARMING_UP`, `READY`, `STALE`, `ERROR` selon la situation.
- **Catalogue extensible** : toute nouvelle famille suit le même contrat (métadonnées, paramètres, entrées, sorties, warmup, algorithme, version, tests batch/stream et règles d'affichage). Aucune nouvelle route frontend spécifique n'est nécessaire pour un indicateur simple.

#### Catalogue cible — indicateurs standards OHLCV

Le catalogue ci-dessous constitue un objectif fonctionnel étendu, pas l'affirmation que toutes ces fonctions sont déjà codées. Les familles et conventions sont notamment inspirées du catalogue TA-Lib (https://ta-lib.org/functions/). Implémentations Rust natives testées contre des références reconnues lorsque disponibles. Les variantes d'un même indicateur doivent être distinguées lorsque leurs conventions divergent.

| Famille | Indicateurs à intégrer | Paramètres initiaux proposés |
|---|---|---|
| Moyennes classiques | SMA, EMA, WMA, RMA/SMMA (Wilder), DEMA, TEMA, TRIMA, T3, HMA, VWMA, ZLEMA, LSMA | SMA/EMA 5, 9, 10, 12, 20, 21, 26, 50, 100, 200 ; autres 20 et 50, T3 facteur 0,7 |
| Moyennes adaptatives | KAMA, ALMA, VIDYA, FRAMA, MAMA/FAMA, McGinley Dynamic | KAMA 10/2/30 ; ALMA 9/0,85/6 ; FRAMA 16 ; paramètres documentés pour les autres |
| Tendance directionnelle | ADX, ADXR, +DI, -DI, DX, +DM, -DM, Aroon Up/Down, Aroon Oscillator, Vortex, TRIX, DPO | 14 ; Aroon 25 ; TRIX 15 ; DPO 20 causal |
| Superpositions tendance | Supertrend, Parabolic SAR/SAREXT, Ichimoku (Tenkan/Kijun/Senkou/Chikou), Alligator, Gator Oscillator, Chandelier Exit, Chande Kroll Stop, HalfTrend | Supertrend ATR 10 ×3 ; SAR 0,02/0,2 ; Ichimoku 9/26/52 ; Chandelier 22 ×3 |
| Canaux et bandes | Bollinger Bands, %B, Bandwidth, Keltner Channels, Donchian Channels, Envelopes, Acceleration Bands, Price Channel, STARC Bands, régression linéaire et bandes | BB 20 ×2 ; KC 20 / ATR 10 ×2 ; Donchian 20 et 55 ; autres 20 |
| Momentum | RSI, Stochastic RSI, Stochastic Fast/Slow, Williams %R, ROC/ROCP/ROCR, MOM, CCI, CMO, MFI, Ultimate Oscillator, Awesome Oscillator, Accelerator Oscillator, RVI, TSI, Coppock Curve, KST, Fisher Transform, Connors RSI, Schaff Trend Cycle, Elder Bull/Bear Power, DeMarker, Relative Momentum Index, Psychological Line | RSI 7/14/21 ; Stoch 14/3/3 ; StochRSI 14/14/3/3 ; ROC 5/10/20 ; CCI 20 ; autres conventions versionnées |
| Oscillateurs de moyennes | MACD, MACD signal/histogramme, MACDEXT, MACDFIX, PPO, APO, Percentage Volume Oscillator, moving-average oscillator | MACD 12/26/9 ; PPO 12/26/9 ; variantes de MA explicites |
| Volatilité | TR, ATR, NATR, écart-type, variance, volatilité historique annualisée, Parkinson, Garman-Klass, Rogers-Satchell, Yang-Zhang, Ulcer Index, Chaikin Volatility, Mass Index, choppiness, squeeze momentum | ATR 7/14/21 ; volatilités 20/30/60 ; Choppiness 14 ; Mass Index 9/25 |
| Volume | Volume et moyennes, OBV, AD/ADL, ADOSC, CMF, MFI, PVT/VPT, NVI, PVI, Klinger, Ease of Movement, Force Index, VWAP de session, VWAP roulant, Anchored VWAP, Relative Volume, Volume Oscillator, Balance of Power, Elder Force, Market Facilitation Index | CMF/MFI 20/14 ; volume 20/50 ; VWAP session UTC et fenêtre 20 ; ancre explicite |
| Supports et résistances | Pivot points classiques, Fibonacci, Woodie, Camarilla, DeMark, CPR, plus hauts/bas roulants, breakout levels, fractales de Williams, swings, ZigZag confirmé, retracements Fibonacci fondés sur swings confirmés | Pivots journaliers UTC sur session précédente ; fractales 2+2 ; fenêtres 20/55 ; ZigZag seuil explicite |
| Transformations de prix | AVGPRICE, MEDPRICE/HL2, TYPPRICE/HLC3, WCLPRICE, OHLC4, Heikin-Ashi, logarithme du prix, rendements simples/logarithmiques, variations absolues, gap, taille du corps et des mèches | Source et convention de session documentées |
| Statistiques et régression | MIN, MAX, MINMAX, indices des extrêmes, SUM, moyenne, médiane, quantiles, écart-type, variance, z-score, MAD, covariance, CORREL, BETA, LINEARREG, LINEARREG_SLOPE, LINEARREG_ANGLE, LINEARREG_INTERCEPT, TSF, R², skewness, kurtosis, autocorrélation, entropie empirique, Hurst estimé | Fenêtres 20/50/100 ; corrélation/bêta avec série de référence synchronisée, sinon indisponibles |
| Cycles et filtres | Hilbert dominant cycle period/phase, HT_PHASOR, HT_SINE, HT_TRENDMODE, HT_TRENDLINE, Ehlers Super Smoother, roofing filter, Laguerre RSI | Conventions et warmup dédiés ; calcul causal uniquement |
| Régime de marché | Choppiness, Kaufman Efficiency Ratio, ADX regime, percentiles de volatilité, compression/expansion des bandes, distance au plus haut/bas, ratios de tendance | Fenêtres 14/20/100 selon métrique ; classification documentée, pas de signal universel |
| Risque de marché | Drawdown du sous-jacent, volatilité baissière, VaR/CVaR historiques, downside deviation, corrélations entre actifs, relative strength ratio contre benchmark | Fenêtres 20/60/252 ou configurées ; niveau de confiance explicite, minimum d'observations |

#### Figures de chandeliers

Intégrer les figures classiques reconnues par TA-Lib, avec sortie typée (détection, orientation et éventuellement intensité selon la définition, jamais une probabilité de réussite). Catalogue cible : doji, long-legged doji, dragonfly doji, gravestone doji, spinning top, high wave, marubozu, closing marubozu, hammer, inverted hammer, hanging man, shooting star, engulfing, harami, harami cross, piercing, dark cloud cover, morning star, evening star, morning/evening doji star, three white soldiers, three black crows, three inside/outside, three-line strike, rising/falling three methods, abandoned baby, belt hold, breakaway, counterattack, concealing baby swallow, advance block, deliberation, separating lines, matching low, hikkake/modified hikkake, homing pigeon, identical three crows, in-neck, on-neck, thrusting, kicking, ladder bottom, long line, short line, mat hold, rickshaw man, stalled pattern, stick sandwich, takuri, tasuki gap, tristar, unique three river, upside gap two crows, x-side gap three methods et two crows. Le catalogue doit permettre d'ajouter les autres motifs canoniques sans refonte. Les motifs de plusieurs bougies ne sont confirmés qu'à la clôture de la dernière bougie nécessaire.

#### Indicateurs dépendants de données supplémentaires

Ils sont également disponibles dans le catalogue, mais calculés automatiquement uniquement lorsque leurs entrées sont activées, collectées et valides. Une bougie OHLCV ne permet pas de reconstruire exactement le carnet ni la répartition des transactions par prix.

| Entrées nécessaires | Indicateurs supplémentaires |
|---|---|
| Transactions / volumes acheteurs-vendeurs | Buy/Sell Volume, Volume Delta, Cumulative Volume Delta, agressions acheteur/vendeur, nombre de trades, taille moyenne, VWAP exact basé sur transactions, volume profile (POC, VAH, VAL), volume at price, imbalance de flux |
| Carnet synchronisé et best bid/ask | Spread absolu/relatif, mid-price, microprice, profondeur par niveau et bandes en points de base, order book imbalance, order flow imbalance, liquidité disponible, impact estimé selon taille, variation du spread |
| Séries de plusieurs instruments | Corrélation, covariance, bêta, relative strength, ratios de prix, spread et z-score, largeur du marché sur univers explicite, rendement relatif au benchmark |
| Marchés dérivés (extension, hors spot initial) | Funding rate, open interest, basis, liquidations, long/short ratio, mark/index price ; ne pas les déduire du spot |
| Sources externes (extension) | Indices sentiment, on-chain, données macro, dominance BTC ; provenance, horodatage de publication et licence obligatoires |

Les champs supplémentaires présents dans les klines Binance (quote volume, trade count, taker buy base/quote volume selon source) doivent être conservés quand disponibles et documentés. Les métriques qui en dérivent doivent porter le nom et la définition correspondant réellement à cette granularité, pas être présentées comme des mesures exactes du carnet.

#### Contrat Rust du moteur d'indicateurs

- Registre de définitions : `indicator_id`, version, label, famille, description, sources requises, schéma des paramètres, valeurs par défaut, sorties nommées, unité, échelle, placement overlay/panel, lookback, warmup et comportement face aux données manquantes.
- Clé de calcul canonique : `(source, instrument, timeframe, indicator_id, algorithm_version, normalized_parameters, input_revision)`. Le mode d'exécution ou l'ID du plan ne doit pas empêcher le partage d'une série identique. Pour BACKTEST, respecter le snapshot, la causalité et l'état initial ; pas de contamination par un cache calculé sur un dataset différent.
- Interface batch/stream cohérente : création d'état, préchauffage, mise à jour sur bougie close, lecture des sorties, checkpoint/restauration, invalidation après correction d'une entrée. Types de sorties scalaires, multiples, booléennes, motifs et séries temporelles.
- Maintenir un graphe de dépendances pour partager les EMA, ATR, sommes, extrêmes et autres primitives. Ne pas refaire une EMA identique pour MACD, PPO et affichage. Complexité amortie constante lorsque la formule le permet ; méthodes plus coûteuses bornées et profilées.
- Valeurs provisoires optionnelles pour l'UI, calculées sur un état temporaire ; aucun avancement double de l'état définitif lors de la clôture. Les signaux V1 se déclenchent sur les bougies finales sauf capacité expressément prévue.
- Unités de temps standard : 1m, 3m, 5m, 15m, 30m, 1h, 2h, 4h, 6h, 8h, 12h, 1d, 3d, 1w, 1M lorsque disponibles. Les timeframes non natifs sont agrégés avec bornes temporelles documentées, et jamais activés sans besoin. Les bougies mensuelles suivent le calendrier, pas une durée fixe de 30 jours.
- Causalité : Ichimoku avec déplacements distingués du timestamp de connaissance, ZigZag et pivots confirmés uniquement, pas de filtre centré ni de valeur future. Les sorties purement visuelles déplacées ne deviennent jamais des signaux anticipés.
- Warmup basé sur la convention et la stabilité numérique (peut dépasser la période nominale) ; les valeurs absentes sont nulles, jamais zéro arbitraire. Division par zéro, séries plates, volume nul, NaN/inf et trous sont explicitement testés.
- Précision : f64 acceptable pour indicateurs statistiques, avec tolérances de référence ; prix et montants exécutables restent décimaux exacts. Les comparaisons par stratégie ne doivent pas reposer sur un arrondi d'affichage.
- Priorité : ingestion, exécution, réconciliation et indicateurs requis par les stratégies avant le cache visuel et les calculs historiques. En cas de manque de ressources, les tâches secondaires sont ralenties et signalées ; aucune métrique nécessaire à un signal n'est remplacée silencieusement par une ancienne valeur.

#### Persistance, volumétrie et configuration

Exemple de dimensionnement : 20 paires sur un an en 1m = 10 512 000 bougies. 100 sorties numériques par bougie représenteraient 1 051 200 000 valeurs, soit environ 8,41 Go pour les seuls nombres f64 (hors timestamps, métadonnées, index et overhead SQLite). Une table avec une ligne par valeur pourrait être nettement plus volumineuse. Ce calcul est illustratif, pas un benchmark.

Pour concilier calcul exhaustif du profil standard et SQLite :

- Calculer en mémoire par défaut toutes les séries automatiques sur les flux actifs ; persister les checkpoints d'état et conserver les résultats récents dans un cache borné.
- Calculer en batch l'historique des séries requises par un backtest ; conserver le dataset brut figé, les paramètres, la version de moteur et les métriques du run, plutôt que dupliquer toutes les séries pour chaque run.
- Permettre une matérialisation optionnelle du catalogue complet sur une période sélectionnée, via un job dans `/data`, avec estimation du volume et de la durée, progression et quotas. Séries dérivées supprimables/reconstructibles sans supprimer les bougies.
- Étudier le stockage en blocs de séries (par période, valeurs compactes avec bitmap de validité) ou tables relationnelles pour les petits volumes ; mesurer avant de figer le schéma physique. Éviter les centaines de colonnes dédiées à des paramètres arbitraires.
- Dans `/settings`, distinguer profil de calcul standard, calcul supplémentaire à la demande, rétention du cache, préférences d'affichage et gestion des ressources. Dans `/data`, montrer les séries calculées, couverture, version, dernière mise à jour, taille et état.

#### Critères d'acceptation du catalogue

- Catalogue consultable dès que le backend démarre ; statut exact de chaque fonction (implémentée, non disponible, en attente de données). Ne jamais afficher une implémentation factice.
- Sur un instrument actif, les indicateurs standards compatibles sont calculés sans intervention du navigateur ; cacher/réafficher un panneau ne change ni les valeurs ni les signaux.
- Deux plans demandant la même EMA sur les mêmes données partagent le même état logique. Un changement de paramètre crée une série distincte et ne modifie pas un run existant.
- Tests avec vecteurs de référence, comparaison batch/incrémental, redémarrage/replay et trous historiques. Pour les indicateurs de comparaison, synchronisation des séries et interdiction d'utiliser une donnée future.
- Tous les indicateurs livrés sont accessibles via le SDK Python et l'API REST/WS selon leur contrat ; affichage via composants génériques et métadonnées.
- Déploiement progressif : noyau OHLCV en phase marché, familles usuelles avant PAPER, catalogue OHLCV étendu avant clôture de la phase de durcissement. Indicateurs à données enrichies livrés avec les collecteurs correspondants. Documenter les fonctions non encore implémentées et les conditions de leur activation.

#### Mesures de portefeuille et de performance

| Mesure | Définition |
|---|---|
| Equity | Cash + valeur de marché des actifs selon prix de valorisation documenté |
| PnL réalisé net | Produits de cession moins coût des unités cédées et frais attribuables |
| PnL latent | Valeur des positions restantes moins coût résiduel, avec convention de frais explicite |
| PnL total | Variation d'equity ajustée des apports/retraits, réconciliée avec réalisé et latent |
| Rendement | PnL / capital initial pour run sans flux externes ; rendement pondéré dans le temps si flux |
| Win rate | Trades clôturés bénéficiaires / trades clôturés ; afficher N et règles des trades nuls |
| Profit factor | Gains nets des trades gagnants / valeur absolue des pertes nettes des perdants |
| Max drawdown | Maximum de `(pic - equity) / pic`, calculé sur la série d'equity |
| Autres | Frais, turnover, temps exposé, durée moyenne, expectancy, Sharpe/Sortino si série suffisante |

Fixer une méthode de coût interne (FIFO pour le MVP, lots explicites), distincte d'un calcul fiscal réglementaire. Les frais payés dans un actif tiers sont valorisés au taux disponible à l'événement ; signaler les conversions manquantes ou estimées. Définir un trade comme une séquence de lots clôturés selon la convention retenue, pas chaque fill. Compléter avec CAGR si horizon pertinent, Calmar, recovery factor, payoff ratio, expectancy, séries de gains/pertes, excursions favorables/défavorables (si données suffisantes), durée de drawdown, temps de récupération, expositions par actif, rendement par paire et benchmark buy-and-hold sous hypothèses identiques. Ratio sans dénominateur, données trop courtes ou taux de conversion absent : `null`/indisponible plutôt que zéro. Annualisation explicitement documentée (marché crypto 24/7, fréquence et taux sans risque). Toutes les statistiques sont calculées côté Rust à partir du ledger et des séries d'equity. Les gains sont affichés après frais et avec signe.

### Qualité, performances, tests et observabilité
Objectifs de validation initiaux, à mesurer sur machine réelle (référence proposée : 4 vCPU, 8 Gio de RAM, SSD local) : 20 paires spot, 10 runs sur bougies, 2 backtests concurrents maximum configurables, interface interactive sans blocage du moteur, mémoire et files bornées. Tester latence interne p95 du traitement de bougie clôturée et des appels API hors réseau externe, débits de replay, CPU/RAM/disque, latence et pertes WS, contention SQLite, temps de réponse Python. Les budgets finaux dépendront des stratégies et des volumes réels ; ne pas annoncer un SLA avant benchmark. Exemple d'objectif UI : p95 inférieur à 250 ms pour les vues courantes locales sur dataset de référence, hors import/export. Garder les requêtes graphiques bornées et les calculs lourds hors des handlers.

Logs structurés avec run_id, ordre, instrument et mode ; niveau configurable et redaction des secrets. Health distinct liveness/readiness et états détaillés par flux, base, runtime, réconciliation et capacité d'exécution. Compteurs de reconnexions, événements en retard, trous, timeouts, ordres inconnus, rejets de risque, durée de jobs et saturation. Alertes locales persistantes ; notifications externes optionnelles après MVP.

Tests obligatoires : unités du domaine et des indicateurs sur vecteurs connus ; ledger et réservations ; invariants de solde, déduplication et transitions ; fixtures REST/WS sans compte réel ; intégration SQLite/migrations/restauration ; reconnexion et trous ; crash après soumission avant réponse ; exécutions partielles ; concurrence de plans ; backtest déterministe ; absence de look-ahead ; isolement du worker et timeout ; absence de secrets dans exports ; tests de routes UI et responsive ; scénario bout-en-bout PAPER ; test DEMO explicite avant LIVE. CI : rustfmt, clippy, cargo test, lint/typecheck frontend, tests SDK Python et build images. Aucun test CI n'utilise d'argent réel.

#### Critères d'acceptation de simplicité, modularité et maintenabilité

Pour toute phase et toute contribution (humaine ou générée par un agent), vérifier lors de la revue :

- Chaque nouvelle fonctionnalité se trouve dans le module responsable ; les fichiers devenus hétérogènes sont scindés selon des responsabilités métier identifiables, sans fragmentation décorative.
- Les interfaces exposent uniquement les contrats utiles, les dépendances restent cohérentes et aucune règle métier ou calcul critique n'est dupliqué entre modes, UI et agents.
- Les tests existants restent opérationnels et les nouveaux invariants/cas limites sont couverts. Les principes de sécurité, d'isolation, de cohérence et de reprise sont inchangés.
- Pour toute modification touchant un chemin critique, mesurer avant/après sur un scénario et un dataset comparables. Documenter les performances et les éventuels arbitrages ; corriger ou justifier explicitement toute régression significative avant validation. Ne pas présenter un objectif de performance comme un gain mesuré.
- Toute complexité substantielle ajoutée est justifiée ; toute simplification conserve les fonctionnalités, les résultats attendus et les garanties de l'architecture. Les contrôles CI existants restent obligatoires.

#### Tests et critères d'acceptation de l'extensibilité multi-plateformes

- Implémenter la frontière de connecteur/registre dès les phases 0–1, Binance comme premier adaptateur. Vérifier avec un second adaptateur de test uniquement en CI, distinct de Binance, produisant les mêmes types normalisés avec des capacités/identifiants différents. Il ne doit jamais être présenté comme une plateforme réelle dans une installation utilisateur.
- Enregistrer ce connecteur de test et vérifier sa découverte par les objets/DTO génériques, la configuration et l'activation par Settings/API, le filtrage par capacités, les flux et l'exécution simulée, sans modifier la logique métier ni le frontend par plateforme. Au premier échange supplémentaire réel, appliquer la même suite de tests de contrat, puis intégration sans argent réel.
- Vérifier les modes indisponibles, état déconnecté, clés invalides, conflits de symboles/identifiants externes, chevauchement de comptes, séparation de marchés et de portefeuilles, limites indépendantes, panne isolée et absence de basculement automatique.
- Vérifier persistance de la configuration, activation/désactivation contrôlée, réconciliation des ordres et maintien de l'historique ; réactivation sans LIVE implicite, absence de fuite de secrets/API agent, conservation de toutes les exigences et résultats Binance.
- Documenter un guide court d'ajout d'adaptateur (contrat, emplacement du code, enregistrement et tests) ; mesurer l'effort au premier connecteur supplémentaire et préférer corriger le contrat générique si une nouvelle plateforme révèle un couplage artificiel à Binance.

#### Tests et critères d'acceptation spécifiques à l'accès agent

- Depuis un second poste autorisé du LAN/VPN, un client REST de test découvre les capacités, crée un brouillon Python, le modifie, valide et publie deux versions, déclenche des runs BACKTEST sur un dataset figé, consulte leurs résultats, effectue une comparaison et vérifie wallet/trades et données sans utiliser l'UI ; l'UI affiche les mêmes IDs, états et résultats.
- Vérifier les contrats OpenAPI et, si livré, les schémas/tools MCP : chaque outil correspond à une opération existante, erreurs et droits identiques, négociation et authentification conformes, aucun appel réseau direct au broker depuis l'adaptateur.
- Tests de contrat de chaque route : jeton absent/expiré/révoqué, mauvais scope, compte/mode interdit, référence hors périmètre d'accès, tentative de mutation LIVE/DEMO/secret/SQL, requête malformée, contrôle Origin/Host et limites d'export. Refus explicites et audit sans fuite. Tester aussi qu'un client agent ne peut se faire passer pour le navigateur, et que toute protection demeure effective même en appelant directement une route non listée dans le catalogue.
- Tests de validité : brouillons concurrents UI/agent, idempotence après timeout/retry, validation d'un contenu puis modification du draft, tentative de remplacement d'une version immuable ou de changement implicite de run. Test de proposition : aucun changement sans décision opérateur, approbation obsolète refusée, pas de démarrage réel automatique.
- Tests de sécurité du runtime agent : source invalide/hostile, accès fichiers/réseau/processus, dépassement mémoire/CPU/temps et IPC malformé ; aucun accès à la DB, aux clés ou aux sources d'autres runs. Refuser les essais dynamiques si isolation indisponible.
- Contrôles de cohérence sur fixtures contenant trous, doublons, références invalides et défauts de ledger, plus un dataset sain ; rapports déterministes là où possible et aucun changement des bases provoqué par leur diagnostic. Ressources et pagination bornées ; pas de lecture SQL libre.
- Tests sous charge : backtests, requêtes, jobs d'intégrité et clients répétitifs pendant des runs PAPER ; mesurer p95 du moteur, latence, contention et files, vérifier priorité OMS/market-data/risque et non-dégradation des critères précédents sur machine de référence. Annulation/reprise après crash, flux avec reconnexion et révocation ; aucune conservation de secret en logs/exports.
- Migration depuis la 0.2.0 avec données existantes : vérifier la persistance des stratégies, versions épinglées, plans, historiques, ordre/fills, ledger, indicateurs, réglages et résultats de backtest ; même API/UI quand l'accès agent est désactivé. Les fonctions agent non disponibles doivent être annoncées comme telles, sans mock ou substitution silencieuse.

## 6. Ordre de développement

### Phases et critères d’acceptation

Pour chaque phase : implémentation réelle, tests automatisés, vérification Docker, documentation des écarts et mise à jour de la checklist de livraison. Les indicateurs sont développés au fil des phases selon les critères définis ci-dessus.
| Phase | Livrable et critère de sortie |
|---|---|
| 0 — Socle | Workspace, SPA, Axum, Compose, migrations, configuration ; démarrage propre, santé et navigation de toutes les pages |
| 1 — Marché | Binance Spot public, catalogue, import OHLCV, WS, réparation des trous ; redémarrage sans doublons, graphique réel, fraîcheur visible |
| 2 — Stratégies | SDK Python, worker isolé, éditeur, validation et versions ; erreur détectée, timeout contenu, stratégie active immuable |
| 3 — Moteur/Backtest | Horloge virtuelle, événements, simulateur, risque/ledger, mesures ; run reproductible avec même snapshot et hash, export, absence de look-ahead |
| 4 — Paper live | Plans simultanés, WS UI, portefeuille, pause/arrêt/reprise ; aucune requête d'ordre externe, budgets non dépassés, crash recovery testé |
| 5 — Demo externe | Connexion compte démo, OMS, ordres/fills et réconciliation ; aucun accès au compte réel, erreurs ambiguës résolues sans doublon |
| 6 — Durcissement | Sauvegarde/restauration, purge protégée, contrôles réseau, tests de charge et incidents ; critères de sécurité et performance documentés |
| 7 — Live réel (optionnel) | Activation explicitement approuvée après revue ; compte distinct, garde-fous, reprise sûre, tests démo passés ; jamais activé par défaut |

MVP fonctionnel = phases 0 à 4 ; DEMO = première extension externe ; LIVE n'est pas nécessaire pour déclarer le MVP abouti. Ne pas implémenter de fonctionnalités factices : des écrans non opérationnels portent une indication explicite et ne présentent pas de données simulées comme réelles.

#### Intégration de l'extensibilité multi-plateformes

Les critères multi-plateformes complètent les phases existantes : phase 0, contrats/registre et catalogue de configuration ; phase 1, premier adaptateur Binance, activation/UI et validation du contrat avec un fournisseur de test ; phase 3–4, interopérabilité du moteur/backtest/PAPER et cloisonnement des comptes/flux ; phase 5–7, capacités privées, tests de réconciliation et garde-fous indépendants par connecteur. La livraison d'un deuxième exchange réel reste une évolution future, indépendante de la validation de Binance. Elle ne doit pas imposer de refonte du socle.

#### Intégration incrémentale de l'API agent dans les phases existantes

Les phases 0 à 7 et leurs critères de sortie d'origine sont conservés sans renumérotation ni dépendance envers un LLM. Compléter le MVP (phases 0–4) avec les fonctions REST agent correspondantes ; une fonctionnalité est annoncée seulement après validation réelle. L'adaptateur MCP est un lot d'intégration facultatif qui ne retarde pas les fonctions REST. L'intégration native avec OMP est validée séparément selon sa compatibilité.

| Phase existante | Extension API agent et critère de sortie additionnel |
|---|---|
| 0 — Socle | Contrat OpenAPI, router agent privé désactivé par défaut, identité/scopes/audit, version/capabilities, erreurs ; tests de refus et aucune modification des routes/politiques SPA |
| 1 — Marché | Lecture machine des instruments, chandeliers, indicateurs disponibles, couverture ; filtres, pagination, fraîcheur et restrictions testés |
| 2 — Stratégies | CRUD de brouillons/versionnage, validation et diagnostics via mêmes services ; contrôle de révision, isolation dédiée et tests de code externe ; version active inchangée |
| 3 — Moteur/Backtest | Préflight, lancement asynchrone, annulation et comparaison de runs BACKTEST, snapshots, résultats/metrics ; scénario de création puis ajustement de stratégie entièrement automatisé depuis REST |
| 4 — Paper live | Suivi ordres/fills/trades/wallet/événements ; délégation PAPER distincte facultative ; proposition de changement sans application automatique ; contrôle d'intégrité et catalogue de requêtes en lecture ; test LAN de bout en bout |
| 5 — Demo externe | Monitoring DEMO autorisé en lecture, aucune commande DEMO accessible aux agents ; séparation des identités/environnements |
| 6 — Durcissement | Quotas sous charge, tests d'autorisation, révocation, migration et reprise ; adaptateur MCP optionnel, contrat/négociation/authentification et test d'intégration client (dont OMP si compatible) |
| 7 — Live réel (optionnel) | Lecture LIVE uniquement par scope explicite ; test de non-contournement des garde-fous et impossibilité d'exécuter un ordre réel via une identité agent |

Évolutions possibles : comparateur de backtests, walk-forward, export Parquet, notifications, autres plateformes, WebAssembly, tableaux de bord personnalisables, mode replay tick, optimisation de paramètres contrôlée, PostgreSQL selon charge. Aucune de ces évolutions ne doit compliquer prématurément le socle.

## 7. Arbitrages et points de validation

Les choix confirmés sont les quatre modes, Binance, la stack, l’architecture, SQLite, l’organisation du code, les pages et le calcul automatique étendu des indicateurs. Les points ci-dessous distinguent ces décisions des paramètres et capacités encore à éprouver.

- Nom PulseMantis : validé par l’opérateur ; disponibilité de marque et registres non garantie.
- Binance Spot : choix validé. Disponibilité effective de Demo Mode, des paires et permissions pour le compte de l’opérateur à tester ; aucun compte n’a été connecté.
- Extensibilité multi-plateformes validée : registre de connecteurs modulaires dès le MVP, activation/configuration/désactivation des connecteurs embarqués depuis Settings, plusieurs plateformes simultanées et séparation des environnements/comptes. Le choix du prochain exchange réel et son éligibilité restent à valider ; aucune intégration autre que Binance n'est présumée réalisée.
- Scope spot sans levier et MVP PAPER avant DEMO/LIVE ; cadence sur clôture de bougies au départ, pas de HFT.
- Svelte/TypeScript, stratégie Python isolée et indicateurs Rust ; nombre de plans et ressources serveur à ajuster aux mesures.
- Deux bases SQLite partagées (pas une par paire), convention FIFO interne, stratégie de sauvegarde/rétention, devises et paramètres de risque initiaux.
- Accès par VPN/tunnel ou LAN administré ; pas de login applicatif seulement dans ce périmètre réseau protégé.

- Accès externe LLM/agent : API REST/WS canonique et documentée, router dédié authentifié, scopes et audit ; accès sur LAN/VPN privé et édition/test BACKTEST autorisables, PAPER par accord explicite, DEMO/LIVE lecture seule pour agents avec scope dédié. L'adaptateur MCP est une proposition optionnelle compatible avec les mêmes services et droits ; support précis du client OMP et protocole/authentification à vérifier. Les quotas, formats des jetons et mécanisme d'isolation renforcée doivent être validés en phase de développement. Aucun moteur IA embarqué ni accès SQL arbitraire.
- Aucun seuil financier de production ou stratégie rentable n'est validé par cette spécification. Les paramètres financiers doivent être choisis et testés explicitement par l'opérateur.

## 8. Références techniques

Références de conception ; documentation Binance et catalogue TA-Lib consultés le 17 décembre 2026. Les conditions des plateformes et versions logicielles peuvent évoluer.

- Binance Developer Docs : https://developers.binance.com/en/docs/introduction ; https://developers.binance.com/en/docs/products/spot/rest-api
- Binance Spot API officielle : https://github.com/binance/binance-spot-api-docs
- Binance Spot Testnet : https://github.com/binance/binance-spot-api-docs/blob/master/testnet/general-info.md
- TA-Lib, catalogue de référence : https://ta-lib.org/functions/
- Binance Spot Demo : https://github.com/binance/binance-spot-api-docs/blob/master/demo-mode/general-info.md
- Bybit Demo : https://www.bybit.com/en/help-center/article/Demo-Trading
- NautilusTrader (moteur événementiel Rust/Python) : https://github.com/nautechsystems/nautilus_trader
- Freqtrade (backtest et dry-run) : https://github.com/freqtrade/freqtrade ; https://www.freqtrade.io/en/stable/backtesting/
- Hummingbot (connecteurs) : https://github.com/hummingbot/hummingbot
- Axum WebSocket : https://docs.rs/axum/latest/axum/extract/ws/index.html
- SQLx : https://docs.rs/sqlx/latest/sqlx/
- SQLite WAL : https://www.sqlite.org/wal.html
- Svelte : https://svelte.dev/docs/svelte/overview
- Lightweight Charts : https://tradingview.github.io/lightweight-charts/docs

- Model Context Protocol, spécifications et transport/autorisation : https://modelcontextprotocol.io/specification ; https://modelcontextprotocol.io/specification/2026-07-28/basic/authorization (référence consultée le 22 décembre 2026 pour l'extension agent).
- MCP, documentation SDK et transports (référence de conception, n'implique pas l'ajout d'un serveur Node) : https://ts.sdk.modelcontextprotocol.io/

Ce fichier est un cahier des charges, pas une implémentation ni un audit de sécurité. Les routes, tables et types sont des contrats de conception à affiner lors du développement sans modifier silencieusement les exigences.

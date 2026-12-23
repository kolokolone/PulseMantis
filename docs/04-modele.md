# PAPER 0.1.7 — exploitation et limites

[Critères de recette](04-paper.md) · [Conventions d’exécution communes](03-modele.md) · [Recette REST exécutable](../tests/integration/paper.py)

## Démarrer

1. Utiliser `docker compose up -d --build --wait` avec le volume existant. Le seul service est `server`. Les travailleurs Python sont des processus isolés dans ce conteneur. Aucun identifiant d’exchange n’est nécessaire. Le port opérateur doit rester privé.
2. Dans Settings, activer Binance Spot puis synchroniser le catalogue public. Dans Data, importer les bougies jusqu’à la dernière clôture, puis activer le suivi persistant de chaque symbole et période. Vérifier la continuité et l’état READY. Prévoir au minimum le préchauffage demandé plus une clôture. L’ouverture ponctuelle d’un graphique ne suffit pas.
3. Dans Stratégies, valider et publier une version. Le modèle fourni utilise BTC/EUR en 1m. La série correspondante s’appelle BTCEUR chez Binance. Les instruments, l’historique, la période et les dépendances proviennent du manifeste publié.
4. Dans Wallet, créer un portefeuille virtuel par instance et devise de cotation. Le capital initial est une chaîne décimale. Dans Live, créer un plan PAPER, sélectionner la version, régler paramètres, préchauffage, enveloppe, frais et limites. Vérifier, enregistrer puis démarrer. Les contrôles sont rejoués au départ. Le brouillon reste local jusqu’à la validation. Le modèle enregistré est révisionné. Une édition ultérieure laisse les runs existants inchangés.
5. Contrôler l’état des flux, les clôtures et alertes dans Dashboard ou Live. Ouvrir le run pour suivre le journal ou exporter le rapport JSON. Wallet présente les soldes, lots FIFO et la date de valorisation. Les diagnostics sont consultables dans Data, les propositions dans Settings.

## Indicateurs et conventions

Le [catalogue Rust](../crates/indicators/src/common.rs) ajoute 22 sorties au profil existant. Les identifiants, unités, période, placement et conventions sont accessibles via GET `/api/v1/indicators/catalog`. Le profil standard utilise la période de la SMA pour ces nouvelles sorties. Le manifeste peut imposer une période propre à chaque dépendance, de 2 à 200. Une rupture de série réinitialise la fenêtre. Un dénominateur nul donne une valeur indisponible. Une dépendance indisponible empêche la décision.

| Sorties | Convention sur les n dernières bougies clôturées |
|---|---|
| ema, wma, vwma, vwap | EMA de fenêtre finie amorcée sur le premier cours, pondération linéaire, pondération par volume, ou VWAP roulant du prix typique HLC3 |
| rsi, roc, stochastic, williams_r | RSI de Cutler sur n−1 variations, variation entre les bornes, %K rapide et %R en pourcentage |
| atr, stddev, donchian_high, donchian_low | Moyenne des n−1 true ranges, écart type population, plus haut et plus bas |
| macd, macd_signal, macd_hist | Lente n et rapide arrondie à 12n/26 sur la même fenêtre. Signal EMA 9 amorcé à zéro et différence MACD moins signal |
| obv, cmf | OBV relatif au début de la fenêtre et Chaikin Money Flow. Une bougie sans amplitude apporte un flux nul |
| efficiency, zscore, drawdown, slope, log_return | Efficacité de Kaufman, score standardisé, repli positif depuis la clôture maximale, pente des moindres carrés et log-rendement de la dernière barre |

Ces variantes bornées permettent un recalcul après reprise. Elles peuvent différer des lissages récursifs amorcés sur un historique plus long. Le [catalogue étendu](PulseMantis_SPEC_v0.3.2.md#L606) reste un objectif de phase 6. Les fonctions absentes des métadonnées et les sources carnet, tick et dérivés restent indisponibles.

## Argent et exécution

Le moteur accepte jusqu’à dix runs actifs et un par plan. Une stratégie utilise une période commune et jusqu’à quatre instruments Spot dans la même devise. Les montants, frais et limites suivent les conventions du [simulateur BACKTEST](03-modele.md). Une seule enveloppe de cotation couvre tous les instruments du run. Le capital libre du portefeuille est réduit atomiquement au démarrage. Deux mises à jour concurrentes peuvent aboutir à STALE_REVISION. Relire le solde avant toute nouvelle demande.

Les ordres sont locaux. Les données provisoires servent au suivi du flux. Seules les bougies confirmées alimentent les décisions. Le départ initialise la stratégie sur la dernière clôture connue, sans ordre. À la clôture suivante, le moteur règle d’abord les ordres antérieurs, valorise les positions, vérifie le risque et transmet les fills puis les bougies à la stratégie. Une intention acceptée peut être exécutée au plus tôt sur la bougie suivante. Le modèle OHLCV ne simule ni rang dans le carnet ni exécution partielle. Les commissions sont prélevées dans la devise de cotation.

Les flux partagés alimentent la base de marché. À chaque échéance, le moteur relit une fenêtre bornée et mutualise les calculs identiques du cycle. Les processus sont distincts par run et recréés à chaque clôture. Utiliser uniquement `self.state` pour la mémoire persistante du SDK. La graine de session combine le seed du plan et l’heure de clôture par XOR. Le traitement des arrêts est indépendant du code Python et ne déclenche pas `on_stop`. La simulation PAPER ne promet pas la même suite pseudo-aléatoire qu’un BACKTEST continu.

## Intervenir et redémarrer

- **Pause** suspend les nouvelles intentions. Les ordres antérieurs restent éligibles. Les notifications de fills attendent la prochaine décision. **Annuler les ordres** libère les réservations correspondantes.
- **Arrêt** annule les ordres et restitue le solde de cotation. Les actifs restent comptabilisés dans les lots du run arrêté à leur dernière valorisation. Ils ne sont ni liquidés ni réaffectés aux nouveaux plans. L’equity agrégée peut donc inclure des cours anciens.
- **Urgence** verrouille le portefeuille contre les admissions et nouvelles décisions, puis le superviseur arrête les runs. Vérifier les reliquats. Le déverrouillage exige la fin des runs actifs. Une anomalie d’intégrité peut nécessiter une intervention sur sauvegarde.
- **Reprise** exige des flux READY avec événement de moins de dix secondes, une clôture courante, un modèle compatible, des fonds réconciliés et un journal vérifié. Une limite de perte ou de repli déclenchée verrouille le run. Les séries et plateformes utilisées sont protégées contre une désactivation.
- **Incident**. SQLite enregistre dans la même transaction le curseur, les décisions, écritures, ordres, positions et état SDK. Au redémarrage, le moteur contrôle le journal et reconstruit les soldes pour comparaison avec le point de reprise. RECOVERING rattrape les clôtures et règle les ordres déjà ouverts. Il ignore les signaux manqués. Une lacune bloque la progression. Compléter l’historique si nécessaire. Après rattrapage, reprendre explicitement depuis PAUSED. En ERROR, traiter la cause avant de demander une reprise. Un écart comptable bloque cette opération.

## REST et WebSocket

Toutes les routes ci-dessous ont le préfixe `/api/v1/paper`. Les mutations requièrent un UUID `Idempotency-Key`. Réutiliser la même clé et le même contenu pour une relance après perte de réponse. Une commande porte `expected_revision` du modèle, du run ou du portefeuille concerné. Les révisions des runs évoluent aussi à chaque clôture. L’heure est en millisecondes UTC. Les en-têtes opérateur et agent sont décrits dans le [README](../README.md).

| Opération | Route |
|---|---|
| Portefeuilles et arrêt d’urgence opérateur | GET ou POST /wallets, POST /wallets/{id}/halt |
| Préflight et plans | POST /preflight, GET ou POST /plans, PATCH /plans/{id} |
| Démarrer et piloter | POST /plans/{id}/start, POST /runs/{id}/commands avec PAUSE, RESUME, CANCEL_ORDERS ou STOP |
| Journal et rapport | GET /runs/{id}/{events,bars,signals,risk,orders,fills,trades,ledger,equity,status,skipped,export} |
| Lecture typée et diagnostics | GET /catalog, POST /query, POST /checks, GET /checks/{id} |
| Proposition et arbitrage | POST /proposals, POST /proposals/{id}/decision réservé à l’opérateur |

Les listes de plans, runs, propositions et contrôles sont paginées par 50. Continuer avec `after=next`. Pour les événements, `after` est le dernier numéro de séquence reçu, exclusif, avec `limit` de 1 à 500. Pour retrouver le parcours complet d’une intention, sélectionner son numéro dans le journal ou demander `/runs/{id}/events?order_id=1` sans autre paramètre. La séquence est globale et peut sauter entre deux événements du même run. Sur `/api/v1/ws`, envoyer `{"stream":"paper","run_id":"<uuid>","after":0}`. En cas de coupure, réutiliser le dernier curseur confirmé et relire le run. Le navigateur limite l’export à 50 000 événements et vérifie la stabilité de la révision entre pages.

Exemple de lecture typée avec POST /query
```json
{"run_id":"<uuid>","dataset":"fills","fields":["seq","timestamp_ms","payload"],"limit":100}
```

Le contrôle lit le journal sans le modifier, vérifie la chaîne d’événements, les intervalles d’equity, les doublons de fills, les références de version et le rapprochement du portefeuille et du ledger. Il enregistre un rapport séparé. À la borne de 50 000 événements le résultat peut être INCONCLUSIVE. Le contrôle au redémarrage et à la reprise parcourt le journal complet. Ces contrôles ciblent les runs PAPER. Ils ne constituent pas une vérification exhaustive des bases SQLite.

## Délégations et recette réseau

Settings délivre un accès explicite lié à un portefeuille. Les trois profils donnent aussi accès aux lectures de marché, indicateurs et stratégies. Observation donne la lecture PAPER et les diagnostics. Proposition ajoute Recherche BACKTEST, y compris écriture et validation des stratégies, et le dépôt de propositions. Contrôle ajoute l’édition des plans et les commandes PAPER. Les droits existants restent inchangés. Consulter `/api/v1/capabilities` et `/api/v1/openapi.json` avec le jeton concerné.

Une proposition contient la configuration avant/après, la révision de base, un motif et un à huit backtests terminés de l’auteur portant sur la même version. L’opérateur apprécie la pertinence des paramètres et des résultats. L’approbation met à jour le modèle uniquement si sa révision est toujours actuelle. Aucun démarrage automatique.

La cible Docker `paper-test` est réservée à la recette. Les fournisseurs de test sont absents de l’image de production. La [CI](../.github/workflows/ci.yml) exécute les scénarios hors ligne, navigateur et HTTPS successivement. Le scénario de panne altère exclusivement la base temporaire du conteneur de test.

Pour vérifier l’image de production sur deux clôtures BTCUSDT publiques, lancer depuis la racine ce test facultatif après `docker compose build`. Il utilise un volume temporaire et n’expose aucun port. Le résultat de l’ordre simulé dépend de la liquidité et du cours d’ouverture suivant. Le test respecte les refus de risque et n’envoie aucune demande d’ordre à Binance.

```powershell
docker run --rm --read-only --cap-drop ALL --security-opt no-new-privileges --pids-limit 128 --tmpfs /tmp:size=16m,noexec,nosuid --tmpfs /data:uid=10001,gid=10001,size=256m --mount "type=bind,source=$PWD\tests\integration,target=/tests,readonly" --entrypoint python -e PM_DISPOSABLE=1 -e PUBLIC_CATALOG_TEST=1 pulsemantis:0.1.7 -u -B /tests/paper_public.py
```

Pour 04-H, depuis un deuxième poste autorisé du LAN/VPN, vérifier que les ports opérateur et agent brut restent inaccessibles. Utiliser le proxy TLS du même conteneur et un jeton de contrôle temporaire placé dans `PULSEMANTIS_AGENT_TOKEN`. Sur un **plan de recette dédié** prêt à démarrer, la commande suivante lance, met en pause, reprend puis arrête un run virtuel. Elle laisse un historique et peut conserver des actifs virtuels. Révoquer le jeton après le test.

```powershell
python tests/integration/remote_smoke.py --url https://hote-prive:9443/api/v1 --cafile ca.pem --paper-plan UUID_DU_PLAN
```

Sans `--paper-plan`, le test reste en lecture seule. La recette locale sur boucle réseau ne valide pas le filtrage entre postes.

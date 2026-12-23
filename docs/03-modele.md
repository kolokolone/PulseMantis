# BACKTEST · modèle OHLCV 1

Ces conventions sont fixées avant l’implémentation du moteur. Elles décrivent une simulation locale, sans courtier externe.

## Chronologie

Une exécution utilise une plateforme publique, une unité de temps, un à quatre instruments spot de même devise de cotation et un capital initial unique dans cette devise. Les actifs de base démarrent à zéro. L’ordre des instruments est l’ordre lexicographique des paires BASE/QUOTE. Plage UTC [début, fin[. Chaque instrument doit couvrir intégralement la plage et le préchauffage demandé avant le début. Aucune interpolation.

1. Préchauffer l’historique et les indicateurs. Le démarrage ne peut passer aucun ordre.
2. À chaque intervalle, régler les ordres du tour précédent par numéro croissant. Le prix de référence du marché est l’ouverture suivante. Une limite doit être strictement traversée et s’exécute au prix limite, sans amélioration. Si deux limites opposées du même instrument sont traversées, rejeter les deux, sans choisir un trajet intrabougie. Les ordres expirent après une bougie. Aucun recyclage intrabougie du produit d’une vente. L’admissibilité en volume se vérifie sur la bougie entière, sans fractionnement. Les fills sont donc communiqués uniquement à sa clôture.
3. Mettre à jour toutes les séries clôturées, puis livrer les fills et les clôtures dans cet ordre. Chaque rappel voit uniquement les données déjà connues. Les intentions sont traitées dans l’ordre d’émission et réservées immédiatement. Les décisions de la dernière clôture ne sont pas exécutables. Arrêter sans liquidation implicite.
4. Valoriser aux clôtures. Le seuil de perte ou de drawdown interrompt les nouvelles décisions. Les réservations sont locales au run.

## Montants

Décimaux en chaînes, pas de flottants pour les comptes. Points de base divisés par 10 000. Sur le marché, demi-spread plus slippage contre le sens de l’ordre, arrondi au tick supérieur pour acheter et inférieur pour vendre. Les quantités dérivées d’un montant sont tronquées au pas inférieur. Une quantité explicite doit respecter le pas. Réserver sur la limite ou la clôture ajustée, frais compris. Refuser un gap si le coût dépasse la réservation. Frais en devise de cotation arrondis vers le haut à 12 décimales. Les limites utilisent le taux maker et les marchés le taux taker. Les filtres relatifs utilisent la dernière clôture disponible comme approximation du prix de référence. Les règles figées proviennent du catalogue à la capture, sans prétention de reconstitution des règles historiques.

Lots FIFO, frais d’achat inclus au coût. Une vente produit un trade net, même si plusieurs lots sont consommés. Le reliquat conserve le solde de coût. Gain nul inclus dans le dénominateur, sans victoire. Rendements, taux de réussite et drawdown en fractions du capital, des ventes et du pic respectivement. Un dénominateur nul donne null. Benchmark mono-instrument avec achat à la première ouverture, mêmes coûts et filtres, valorisé à la dernière clôture. Pas de pondération implicite entre instruments.

## Empreintes

SHA-256 du JSON UTF-8 compact de serde_json::Value avec clés d’objets triées, tableaux dans l’ordre du moteur, décimaux financiers en chaînes. L’empreinte économique couvre chronologie ordonnée et métriques, sans identifiant technique aléatoire ni temps mural. Numéros locaux des ordres et événements à partir de 1. Empreintes distinctes du dataset et du snapshot complet. Le replay relit le snapshot stocké, contrôle les empreintes, la source immuable et les versions moteur, SDK, runtime et indicateurs. La reproductibilité exige une stratégie déterministe utilisant l’horloge et l’aléatoire injectés. Une divergence de résultat est signalée. Dans les événements equity, le tableau indicators contient les lectures à la clôture dans l’ordre des paires puis des dépendances du manifeste. Les valeurs sont des chaînes ou null.

## Statistiques

La réconciliation finale confronte le solde de chaque position aux lots restants et vérifie que le PnL total égale le réalisé plus la valeur de marché nette du coût résiduel, à 12 décimales. Une incohérence arrête la publication. Le turnover additionne les notionnels bruts. Une vente partielle répartit le coût FIFO au prorata, avec arrondi à 12 décimales hors solde final. La durée d’une vente est la moyenne des durées des lots cédés pondérée par les quantités. L’espérance est le réalisé net par vente et le facteur de profit divise les gains nets par les pertes nettes absolues. L’exposition compte les intervalles ayant une position à la clôture. Les durées sont en millisecondes. La récupération maximale mesure le délai de pic à retour au pic pour les épisodes achevés.

Les rendements simples de clôture à clôture commencent au capital initial. À partir de 30 observations, Sharpe utilise l’écart type échantillonnal et Sortino la racine de la moyenne des carrés des rendements négatifs sur tous les intervalles. Seuil et taux sans risque nuls. Multiplication par la racine du nombre d’intervalles par an, marché 24 h sur 24, 365 jours. CAGR et Calmar exigent une année entière. Ratios annualisés en flottants arrondis à dix décimales. Ces conventions ne préjugent pas de la pertinence statistique d’un petit échantillon.

## Exploitation et API 0.1.6

Le worker est un processus Linux dans le conteneur server. Une instance Python par run, avec 30 secondes CPU et 1,5 seconde par appel. Au plus deux runs actifs dont un par agent, pauses comprises. Le préflight vérifie la disponibilité du worker sans réserver un créneau. La décision finale est transactionnelle au lancement. Au plus 5 000 clôtures évaluées, tous instruments confondus, 200 intervalles de préchauffage par série et 40 000 événements de résultat. Les profils de stratégie utilisent les périodes du manifeste et deux écarts types pour Bollinger. Les données nécessaires sont recopiées dans la base applicative. Prévoir de l’espace pour les snapshots et les journaux. Pas de purge automatique des résultats.

Chaque appel ci-dessous utilise le préfixe `/api/v1`. Un agent Recherche s’authentifie par Bearer et consulte `capabilities` et `openapi.json`. Les lectures et la comparaison exigent `runs:read`, les écritures et le préflight `backtests:write`. Chaque mutation requiert une clé UUID `Idempotency-Key`, à réutiliser seulement pour la même opération et le même corps. `POST /plans` exige `expected_snapshot_hash` issu du préflight. Les listes `/plans` et `/runs` acceptent `after`, `limit` (1 à 500, 100 par défaut), `actor`, `mode`, `venue`, `strategy_id`, `version_id`, `instrument`, `id`, `from_ms` et `to_ms` ; `/runs` ajoute `status`. Le préflight retourne aussi `volumes` par instrument. Les erreurs de replay exposent `error` et un objet `error_details` (`category`, `stage`, `line`, `column`, `code`). Exemple de corps pour `POST /backtests/preflight`, à adapter aux identifiants, paramètres et dates disponibles.

```json
{
  "mode": "BACKTEST", "venue": "binance",
  "strategy_id": "<stratégie>", "version_id": "<version publiée>",
  "timeframe": "1m", "from_ms": 1735689600000, "to_ms": 1735689900000,
  "warmup": 3, "currency": "EUR", "seed": 42, "benchmark": true,
  "parameters": {},
  "risk": {
    "capital": "1000", "max_order": "500", "max_exposure": "1000",
    "max_open": 10, "max_per_hour": 60, "max_loss": "250",
    "max_drawdown": "0.25", "participation": "0.1",
    "maker_bps": "10", "taker_bps": "10", "spread_bps": "2", "slippage_bps": "1"
  }
}
```

- Envoyer le même corps à `POST /plans` avec `expected_snapshot_hash` issu du préflight. Pour une révision, utiliser `PATCH /plans/{id}` avec `expected_revision`. Les instruments proviennent de la version publiée.
- Envoyer `{"snapshot_hash":"<empreinte>"}` à `POST /plans/{id}/runs`. La réponse 202 fournit l’identifiant du run. Suivre `GET /runs/{id}` et envoyer `{"action":"PAUSE"}`, RESUME ou CANCEL à `POST /runs/{id}/commands`. Une annulation ou interruption ne publie aucun résultat partiel. Après redémarrage, un run interrompu passe en erreur. Relancer depuis le début via `POST /runs/{id}/replay` avec son snapshot_hash. Une reproduction de run achevé vérifie en plus son empreinte économique.
- Sous `GET /runs/{id}/`, consulter snapshot, metrics et export ou paginer events, signals, risk, orders, fills, trades, ledger et equity avec limit de 1 à 500 et after égal au next précédent. Terminer lorsque next vaut null. L’export contient le snapshot, la chronologie, les unités et les hypothèses, avec référence à la version source conservée par le serveur.
- Comparer deux à huit résultats via `POST /backtests/compare` et `{"run_ids":["<a>","<b>"]}`. Les différences de source, de version de stratégie et de paramètres sont signalées et admises. Tout autre écart d’hypothèse contrôlée invalide la comparaison directe.

Voir [le scénario REST reproductible](../tests/integration/backtest.py). Il est réservé à un volume Docker jetable, hors réseau. Les temps read_us, startup_us, indicators_us, python_us et simulation_us distinguent lecture et vérifications, initialisation du processus, préparation des séries, rappels Python avec IPC et simulation. Ils excluent notamment la persistance finale.

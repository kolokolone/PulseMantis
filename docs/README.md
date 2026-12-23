# PulseMantis — Spécifications d'implémentation par phase

La [spécification technique et fonctionnelle v0.3.2](PulseMantis_SPEC_v0.3.2.md) reste la référence. Ces fiches décomposent la [feuille de route](PulseMantis_SPEC_v0.3.2.md#L732) en travaux, contrats, incidents et critères observables. En cas d'écart, appliquer la référence et soumettre tout changement structurant à l'accord de l'opérateur.

## Ordre et périmètre

| Phase | Livrable et condition déterminante | Situation à la rédaction |
|---|---|---|
| [0 · Socle](00-socle.md) | Serveur, SPA, stockage et accès machine. Redémarrage sur volume persistant | Implémentation, recette locale, Compose et TLS privé validés le 23 décembre 2026 ; accès distant validé depuis un second poste du LAN/VPN |
| [1 · Marché](01-marche.md) | Catalogue public, historique, flux, indicateurs, reprise et isolation des fournisseurs | Implémentation et recette validées le 23 décembre 2026, essais réseau public compris (version 0.1.2) |
| [2 · Stratégies](02-strategies.md) | Éditeur, SDK et versions immuables. Exécution Python isolée | Implémentée en 0.1.4, [conditions de recette](02-runtime.md) |
| [3 · BACKTEST](03-backtest.md) | Snapshot, moteur, risque et simulation. Rejouer sans anticipation | Implémentée en 0.1.5, correctifs en 0.1.6, [modèle et limites](03-modele.md) |
| [4 · PAPER](04-paper.md) | Plans simultanés sur flux publics, portefeuille, supervision et reprise | Implémentée en 0.1.7, [guide et limites](04-modele.md). Recette interposte PAPER à confirmer avant clôture du MVP |
| [5 · DEMO](05-demo.md) | Premier connecteur privé, ordres démo et réconciliation | À implémenter. Accès DEMO à confirmer |
| [6 · Durcissement](06-durcissement.md) | Restauration, incidents, quotas, charge et catalogue OHLCV étendu | À implémenter |
| [7 · LIVE](07-live.md) | Revue des protections et décision opérateur indépendante | Optionnel, désactivé et non autorisé |

Les scénarios numérotés constituent un plan de recette. Leur présence ne signifie pas qu'ils ont été exécutés. Les routes futures et propositions de protocole doivent être confrontées à OpenAPI au moment de leur réalisation. Les chiffres de capacité proposés restent à mesurer.

## État des preuves existantes

- **Socle.** Les contrôles locaux, la recette Compose complète (processus Linux non root, racine en lecture seule, boucle locale, SIGTERM, volume nommé et remplacement du conteneur) et le proxy TLS privé optionnel (`compose.remote.yaml`, `deploy/Caddyfile`) ont été validés le 23 décembre 2026 sous Docker Desktop avec le backend WSL 2. L'accès distant privé a ensuite été validé depuis un second poste du LAN/VPN par l'opérateur le 23 décembre 2026. Voir le [suivi de livraison](../CHECKLIST.md).
- **Marché.** Les essais achevés comprennent le catalogue et le flux publics Binance, la reprise d'une clôture BTCEUR après arrêt, et le parcours navigateur isolé avec deux fournisseurs de test et un quota sur l'un d'eux. Ce dernier parcours utilise des plateformes réservées aux tests. La reprise locale a ajouté la lecture détaillée et la santé des plateformes activées côté agent, le WebSocket agent authentifié avec révocation vérifiée, le contrôle plateforme/capacité/intervalle sur les lectures opérateur et la reprise de pagination sur conflit 409. La clôture du 23 décembre 2026 (0.1.2) a ajouté les paramètres indépendants par indicateur (SMA, volume moyen, Bollinger), les profils nommés révisionnés, le cache borné des séries calculées, le catalogue complémentaire de filtres Binance, la tolérance de silence des flux peu actifs et des contrôles de charge bornés (`market_read.py`, `load_check.py`). Le catalogue étendu d'indicateurs relève de la phase 6 et la campagne de charge prolongée reste à mener.
- **Portée de la validation.** La validation du 23 décembre 2026 en version 0.1.2 couvre les contrôles Rust, frontend, migrations, Playwright hors ligne et contrat, Docker/Compose, TLS privé et les essais réseau public Binance (catalogue, import de 1 008 clôtures, flux et reprise du suivi). L'accès depuis un second poste du LAN/VPN a été confirmé par l'opérateur.

## Matrice de séparation

| Mode | Marché | Exécution | Capital et persistance |
|---|---|---|---|
| BACKTEST | Historique figé | Simulateur local | Virtuel indépendant par run |
| PAPER | Direct public | Simulateur local | Portefeuille virtuel persistant |
| DEMO | Données compatibles avec le profil de démonstration | Compte démo externe | Virtuel externe séparé |
| LIVE | Direct réel | Compte réel sous autorisations distinctes | Réel, exclu de tous les tests |

Un prix public réel ne détermine pas le mode d'exécution. Conserver la provenance des données séparée de la destination des ordres. Aucun partage implicite des clés, soldes, budgets ou identités entre environnements.

## Conventions communes à chaque lot

1. **Architecture.** Isoler domaine, services, ports, adaptateurs, persistance et présentations. Les capacités viennent du registre. Un nouveau fournisseur ne doit imposer aucune branche spécifique dans le moteur ou les stratégies.
2. **Intégrité.** UTC en millisecondes, plages avec fin exclue, décimaux financiers exacts encodés en chaînes JSON. Rust produit les montants officiels. Les approximations d'indicateurs exigent une tolérance documentée.
3. **Transactions.** Définir les clés d'unicité, le point de validation et la reprise avant chaque écriture importante. Une commande rejouée ne doit pas répéter son effet. Séparer conflit de révision, erreur transitoire et résultat inconnu.
4. **API.** JSON versionné sous /api/v1, OpenAPI vérifié, listes bornées, curseurs, erreurs avec code, message, détails et request_id. Pour un travail asynchrone, rendre un identifiant et un état consultable.
5. **Autorisations.** Vérifier identité, scope, ressource, compte, mode et transition côté serveur. Un outil absent du catalogue doit aussi être inaccessible par appel direct sans droit. Aucun SQL libre, secret ou commande système pour les agents.
6. **Observabilité.** Corréler plateforme, compte autorisé, mode, run, décision, ordre et job. Expurger les secrets, le code intégral et les prompts. Rendre les pannes et états indisponibles explicites dans l'interface.
7. **Qualité.** Prévoir tests unitaires, contrats, migrations, reprise, parcours UI et agent, vérification Docker, formatage, lint et compilation. Comparer les mesures avant et après sur une charge identique. Ne jamais utiliser de fonds réels.

## Fiche de preuve à renseigner pour chaque scénario

| Champ | Information attendue |
|---|---|
| Identifiant | Phase et cas, par exemple 01-D |
| Référence | Section source, version du code, schémas, configuration expurgée et environnement |
| Entrées | Jeu de données, période, provenance, compte virtuel éventuel, droits et état initial |
| Procédure | Étapes reproductibles et point exact d'injection de panne |
| Attendu | Invariant mesurable, réponse ou effet explicitement interdit |
| Observé | Valeurs, horodatage, traces expurgées et lien vers la preuve |
| Verdict | Réussi, échoué, bloqué ou non exécuté. Distinguer une hypothèse d'un fait observé |
| Suite | Écart, risque résiduel, correction et scénario de non-régression |

Clore une phase après intégration réelle, validation des critères applicables et consignation des écarts. Une fonction facultative non retenue reste indiquée comme indisponible. Une décision structurante encore ouverte reste dans le dossier de décision de l'opérateur.

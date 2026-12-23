# Phase 3 — Moteur événementiel et BACKTEST

[Plan et état de recette](README.md) · [Référence v0.3.2, ligne 742](PulseMantis_SPEC_v0.3.2.md#L742)


[Modèle OHLCV 1 et contrat REST](03-modele.md) · [Recette locale](../CHECKLIST.md)

## Conditions d'entrée et résultat

Exiger une version Python immuable, des données clôturées identifiables, un profil d'indicateurs versionné et un stockage des résultats. Produire un run BACKTEST entièrement rejouable, sans connexion privée. Le moteur doit accepter le fournisseur de test aussi bien que les séries Binance.

## Du plan au snapshot

Le plan décrit stratégie, instruments, périodes, capital par actif, devise de valorisation, règles de risque et d'arrêt. Le run fige une exécution. Modifier le modèle pendant un run ne doit modifier aucune hypothèse de celui-ci.

1. Préflight des droits, du mode, des instruments, des filtres, de la disponibilité du worker et des ressources. Vérifier la période, le warmup et la continuité de chaque dépendance.
2. Distinguer erreurs bloquantes et limites de modélisation visibles. Une plage incomplète doit être diagnostiquée. Ne jamais combler silencieusement les trous.
3. Figer les références et empreintes de données, la version de stratégie et du SDK, les paramètres, algorithmes et profils, le moteur, le modèle d'exécution, les frais, le spread, le slippage, le capital, le risque et la graine.
4. Protéger les données nécessaires au replay. Si une révision manque ou diffère au chargement, refuser de revendiquer une reproduction identique.
5. Conserver un hash déterministe du résultat économique. Spécifier avant implémentation la sérialisation canonique, les règles d'arrondi et l'ordre des événements simultanés. Exclure les identifiants techniques aléatoires et durées murales du calcul reproductible.

## Boucle causale

| Étape | Action et contrainte |
|---|---|
| Préchauffage | Alimenter les indicateurs sans transaction ni comptabilisation d'un rendement |
| Horloge virtuelle | Fusionner les événements de toutes les séries dans un ordre stable, sans lire au-delà du temps de connaissance |
| Exécution simulée | Évaluer les ordres déjà admissibles selon l'événement et les règles figées |
| Clôture | Publier seulement les données désormais connues, mettre à jour les indicateurs et appeler la stratégie |
| Intention | Vérifier les règles de risque, réserver les actifs et journaliser la décision |
| Comptabilité | Appliquer une fois chaque fill, ses frais et ses variations d'inventaire, puis valoriser le portefeuille |

Exemple de causalité à tester sur données 1h. Une bougie ouverte à 09h devient connue à 10h. Une décision issue de cette clôture peut utiliser l'ouverture suivante selon le modèle par défaut. Elle ne peut ni profiter du plus bas de la bougie écoulée ni consulter le plus haut de la suivante.

## Risque, simulation et ledger

- Un budget de 1 000 EUR partagé entre deux instruments autorise au total 1 000 EUR de fonds engagés dans cette enveloppe, frais réservés inclus. Sérialiser les décisions concurrentes qui utilisent le même solde.
- Refuser vente à découvert, dépassement de solde, exposition, fréquence, taille, nombre d'ordres, perte ou drawdown maximal. Contrôler prix, pas, quantité, notionnel, liquidité et fraîcheur à l'heure virtuelle.
- Séparer intentions, décisions de risque, ordres, exécutions et trades. Tenir le ledger en décimal, conserver les frais dans leur actif et attribuer les lots cédés en FIFO.
- Pour limites et seuils atteints dans la même bougie, expliciter une hypothèse conservatrice. Les données OHLCV seules ne permettent pas de reconstituer la priorité dans le carnet. Signaler les limites des exécutions partielles.

## Interfaces et résultats

L'écran de backtest présente hypothèses, préflight, progression par événements traités, pause, reprise, annulation et état terminal. Les tâches lourdes renvoient un identifiant consultable. Sous /api/v1, relier plans, runs, commandes, orders, fills, equity et metrics aux mêmes services métier.

Le scope backtests:write permet les opérations autorisées sur les travaux BACKTEST du client. Contrôler séparément les lectures et la propriété des ressources. Fournir par REST le préflight, les snapshots, le lancement, l'annulation, les résultats et la comparaison. Refuser toute promotion en PAPER, DEMO ou LIVE.

Exporter les hypothèses, la chronologie, les opérations et les métriques. Réconcilier equity, PnL réalisé net, latent et total. Afficher rendement, drawdown, frais, nombre de trades et taux de réussite avec leurs conventions. Un dénominateur nul doit produire une mesure indisponible. Comparer à buy-and-hold lorsque pertinent et signaler toute hypothèse non comparable.

## Recette à préparer

| ID | Expérience | Attendu |
|---|---|---|
| 03-A | Rejouer après redémarrage avec même snapshot et graine | Même hash, mêmes décisions ordonnées, mêmes soldes et frais |
| 03-B | Modifier uniquement des bougies futures | Préfixe des décisions strictement inchangé |
| 03-C | Faire croiser deux limites dans une bougie ambiguë | Règle conservatrice documentée et reproductible |
| 03-D | Émettre deux achats concurrents et une vente excédentaire | Enveloppe jamais dépassée, motif de refus conservé |
| 03-E | Acheter deux lots puis vendre partiellement avec frais | FIFO et soldes réconciliés avec un calcul indépendant |
| 03-F | Annuler puis rejouer la commande | État stable, aucun résultat partiel déclaré complet |
| 03-G | Créer, valider, publier, tester, ajuster et comparer via REST seul | Deux versions traçables, hypothèses communes vérifiables, première version intacte |
| 03-H | Exporter puis confronter aux lectures paginées | Mêmes événements et totaux, provenance et unités explicites |

Conserver les jeux de référence, hashes et écarts de calcul. Mesurer séparément lecture, indicateurs, appels Python et simulation. Une progression rapide ne justifie aucune simplification des règles causales.

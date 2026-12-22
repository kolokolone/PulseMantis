# Phase 6 — Durcissement, restauration et qualification sous charge

[Plan et état de recette](README.md) · [Référence v0.3.2, ligne 745](../PulseMantis_SPEC_v0.3.2.md#L745)


## Objectif et dépendances

Qualifier les parcours des phases 0 à 5 sur une installation reproductible. Établir la capacité mesurée, les procédures de reprise, la résistance aux pannes et les limites connues avant toute revue LIVE. Compléter le catalogue OHLCV. Les intégrations MCP et OMP restent facultatives et indépendantes de la recette REST.

## Sauvegarde et restauration

1. Inventorier app.sqlite3, market.sqlite3, sources versionnées, configurations nécessaires et dépendances des snapshots. Distinguer données de référence, historique irremplaçable et caches reconstruisibles.
2. Définir un point cohérent entre bases et fichiers. Employer une sauvegarde SQLite compatible WAL et une coordination applicative des écritures. Une copie isolée des fichiers principaux pendant les écritures ne suffit pas.
3. Enregistrer versions de schéma, empreintes, heure UTC, contenu, exclusions et état des tâches. Protéger les archives et séparer les secrets. Vérifier la lisibilité avant rotation.
4. Restaurer dans un emplacement isolé sans connecteur privé actif. Vérifier intégrité, clés étrangères, sources, versions épinglées, inventaire, réservations, ledger et résultats de référence.
5. Mesurer durée d'indisponibilité et fenêtre de perte potentielle. Documenter les objectifs retenus à partir des besoins opérateur. Prévoir un retour à la copie précédente avant bascule.
6. Maintenir les exécutions externes bloquées jusqu'à réconciliation. Restaurer une base n'annule aucune opération distante.

Tester la migration depuis une installation 0.2.0 représentative lorsque disponible et chaque schéma supporté. Conserver stratégies, réglages, versions, plans, historiques, ordres, fills, ledger, indicateurs et backtests. Distinguer explicitement jeux reconstruits et sauvegardes réelles.

## Purge et administration

Limiter sauvegarde, restauration, purge et réinitialisation au canal opérateur. Présenter cible, intervalle, volume estimé, dépendances protégées et conséquence avant confirmation. Réévaluer les références au moment d'agir. Bloquer les dépendances d'un run, snapshot ou historique à conserver. Tracer les opérations, traiter par lots bornés et vérifier la reprise après interruption.

## Indicateurs et stockage

La liste de contrôle est le [catalogue complet de la v0.3.2](../PulseMantis_SPEC_v0.3.2.md#L593). Pour chaque sortie OHLCV, spécifier formule et variante, paramètres, unité, entrées, warmup, gestion des absences, stabilité numérique, version et règle de causalité. Distinguer les familles usuelles déjà nécessaires en PAPER des entrées restantes.

- Comparer vecteurs de référence, calcul batch, mise à jour incrémentale, restauration de point de reprise et replay après réparation.
- Partager une série seulement à paramètres, algorithme, données et contexte identiques. Invalider les résultats dérivés affectés par une correction sans changer un snapshot figé.
- Vérifier les projections temporelles et la synchronisation inter-séries. Aucune valeur future ne devient visible via un décalage graphique.
- Vérifier la parité REST, WS, SDK et affichage générique. Laisser indisponibles les fonctions nécessitant carnet, transactions ou autres collecteurs absents.
- Mesurer mémoire, espace disque, taille des index, WAL, coût des checkpoints, latence à froid et à chaud. Justifier toute évolution de stockage par les mesures et la soumettre à approbation.

## Campagne de charge proposée

| Dimension | Protocole |
|---|---|
| Référence | Consigner CPU, RAM, SSD, OS, limites Docker, commit ou empreinte, profil de compilation, tailles des bases et durée |
| Point de départ | 4 vCPU, 8 Gio, SSD, 20 paires, 10 runs PAPER, jusqu'à 2 backtests. Adapter selon les mesures |
| Baseline | Isoler les lectures locales courantes puis ajouter flux, calculs, clients, imports et diagnostics par paliers |
| Mesures | Nombre de requêtes, erreurs et refus, médiane et p95, latence clôture-décision, files, contention SQLite, CPU, RSS et retard WS |
| Surcharge | Dépasser budgets par identité et globaux. Donner priorité aux flux, à l'OMS, à la réconciliation et au risque |
| Interprétation | Examiner la cible indicative p95 sous 250 ms sur les vues locales courantes. Séparer réseau externe, exports et jobs lourds |

Répéter dans des conditions comparables. Publier le jeu de données et les écarts avant/après. Une mesure de santé à vide ne qualifie pas les décisions sous charge.

## Accès et exploitation

Vérifier réseau privé, TLS, Host, Origin, séparation des listeners, révocation, expiration et filtrage des ressources. Recontrôler les droits avant traitement en file, couper les flux révoqués et maintenir la supervision des runs démarrés. Borner sources, jobs, fenêtres historiques, taille des réponses, exports, CPU et mémoire. Expurger logs, audits, erreurs et exports.

Distinguer processus vivant et service prêt. Exposer par composant les retards, reconnexions, trous, refus, ordres UNKNOWN, timeouts et saturations. Chaque alerte persistante doit indiquer portée, impact, mesure conservatoire, procédure de diagnostic et condition de retour.

Si MCP est retenu, négocier version, authentification, outils et schémas avec un client réel. Réutiliser les droits et services REST. Tester OMP séparément selon sa compatibilité, sans annoncer une intégration déduite d'un autre client.

## Recette à préparer

| ID | Incident ou vérification | Preuve |
|---|---|---|
| 06-A | Sauvegarde pendant activité puis restauration isolée | Références et soldes réconciliés, replay identique, délais chiffrés |
| 06-B | Archive défectueuse, disque plein ou migration interrompue | Échec visible, données antérieures récupérables |
| 06-C | Purge visant un snapshot protégé ou confirmation périmée | Refus sans perte, audit et périmètre explicites |
| 06-D | Agent répétitif, jobs lourds et révocation en file | Quotas effectifs, traitements critiques préservés, aucune mutation tardive |
| 06-E | Coupure réseau, flux retardé, worker bloqué, crash OMS | Alertes, confinement, reprise sans doublon |
| 06-F | Matrice complète des indicateurs | Résultats de référence, tolérances justifiées et absence d'anticipation |
| 06-G | Comparaison avant/après migration et agent désactivé | Historique intact, navigation et politiques opérateur conservées |

Livrer rapport de capacité, matrice des permissions, procédure de sauvegarde et retour arrière, fiches d'incident, rapport de migration et limites résiduelles. Une défaillance critique non résolue empêche la qualification LIVE.

# Phase 7 — LIVE optionnel et décision d'autorisation

[Plan et état de recette](README.md) · [Référence v0.3.2, ligne 746](../PulseMantis_SPEC_v0.3.2.md#L746)


## Statut et limite impérative

Cette fiche décrit les conditions d'une éventuelle extension. Elle ne constitue aucune autorisation d'activation, de connexion à un compte réel ou de soumission d'ordre. LIVE reste désactivé par défaut. Tous les essais utilisent des doubles de test isolés ou un compte DEMO autorisé. Aucun essai avec des fonds réels.

L'achèvement du MVP et le succès de la recette DEMO ne déclenchent aucune activation. La décision appartient à l'opérateur, pour un périmètre et une configuration identifiables.

## Dossier à examiner avant décision

| Pièce | Condition à satisfaire |
|---|---|
| Réconciliation DEMO | Prouver la résolution des timeouts, redémarrages, fills partiels, annulations concurrentes et déconnexions |
| Exploitation | Restaurations vérifiées, supervision active, alertes et arrêt d'urgence répétés hors production |
| Séparation | Connecteur, environnement, compte, portefeuille, secrets, quotas et journal sans ambiguïté |
| Accès | Compte distinct, clés dédiées sans retrait, restriction IP si disponible, droits minimaux et procédure de révocation |
| Stratégie | Version immuable, paramètres figés, provenance, dépendances et résultats de simulation avec hypothèses |
| Limites | Allocation par actif, exposition par instrument, perte et drawdown, taille et cadence, nombre d'ordres, règles d'arrêt |
| Responsabilité | Décision opérateur explicite, périmètre approuvé, motifs, horodatage et procédure de suspension |

Les seuils financiers ne sont pas définis dans cette fiche. Ils nécessitent une décision de l'opérateur. Une valeur absente ou impossible à interpréter ne doit jamais lever une limite.

## Contrôles successifs et indépendants

1. **Déploiement.** Maintenir l'interdiction globale en configuration par défaut. Une option UI, une requête REST ou une restauration ne peut pas la lever.
2. **Plateforme et compte.** Vérifier les capacités propres à l'adaptateur et à l'environnement. Refuser toute incohérence d'identité ou de permissions, même si une autre plateforme est autorisée.
3. **Run.** Présenter explicitement mode, compte, instruments, version, capital exposé, risques et politique d'arrêt. Obtenir une confirmation opérateur spécifique au run et à la configuration présentée.
4. **Préflight.** Exiger flux fiables, heure synchronisée, données suffisantes, soldes rapprochés, ordres connus, ressources et limites disponibles. Un écart interdit le départ.
5. **Décision individuelle.** Réévaluer le risque et les filtres à chaque intention. Enregistrer réservation et identifiant client avant tout envoi possible. Garantir l'idempotence.
6. **Surveillance.** Réconcilier en continu et périodiquement. Suspendre les nouvelles décisions en cas d'incertitude. Afficher les actifs détenus, les réservations et les ordres encore exposés.

L'affichage permanent du mode et du compte doit rester visible sur les écrans de commande et d'incident. Une confirmation portant sur une révision obsolète doit être rejetée. Aucun passage automatique depuis BACKTEST, PAPER ou DEMO.

## Invariants d'exécution et de reprise

- Spot sans levier. Interdire vente au-delà de l'inventaire disponible et appropriation du même capital par deux plans. Si l'attribution n'est pas fiable, restreindre à un plan par compte et instrument.
- Le mode UNKNOWN impose une recherche par identifiant et une réconciliation. Aucun renvoi aveugle, aucune libération prématurée du capital.
- Après incident, démarrer en RECOVERING sans nouvelle intention. Reconstituer ordres, fills, commissions, réservations et soldes. Maintenir le blocage en présence d'un écart inexpliqué.
- La pause bloque les intentions tout en suivant l'existant. L'arrêt tente les annulations et conserve les actifs. L'urgence bloque les nouvelles soumissions, signale les annulations incertaines et ne garantit aucune liquidation.
- Une reconnexion, une levée de quota ou une restauration ne vaut jamais nouvelle approbation. Vérifier à nouveau toutes les conditions de reprise.

## Frontière des agents

Aucune identité agent ne peut démarrer, modifier, arrêter ou annuler une exécution LIVE, éditer le risque global, gérer des clés ou émettre un ordre. Une lecture exige un droit explicite, limité au compte, au mode et à la ressource. Appliquer le même contrôle aux historiques, événements WS, rapports, exports et éventuels outils MCP.

Une stratégie Python ne peut ni changer le mode ni accéder au connecteur privé. Une proposition reste une demande documentée sans effet automatique. Les actions opérateur et refus sont attribuables sans exposer de secret.

## Recette exclusivement hors production

| ID | Montage sans fonds réels | Résultat bloquant |
|---|---|---|
| 07-A | Omettre tour à tour autorisation de déploiement, compte ou run sur banc isolé | Aucun envoi, contrôle manquant identifié |
| 07-B | Modifier la version ou le budget après la confirmation de test | Autorisation périmée, nouvelle décision requise |
| 07-C | Essayer les commandes avec chaque profil agent, par REST, WS et MCP si présent | Aucune mutation, refus tracé et aucune clé révélée |
| 07-D | Injecter flux périmé, solde divergent ou saturation | Décisions bloquées, alerte persistante et suivi conservé |
| 07-E | Reproduire sur DEMO une perte de réponse suivie d'un redémarrage | Un seul ordre identifié, rapprochement avant reprise |
| 07-F | Déclencher l'urgence pendant une exécution partielle DEMO | Aucune nouvelle entrée, état des reliquats et annulations visible |
| 07-G | Restaurer une sauvegarde dans un environnement sans accès production | Aucun démarrage spontané, aucun secret en clair dans les preuves |

## Décision de sortie

Consigner séparément les contrôles vérifiés hors production, les limites résiduelles et la décision d'autorisation. Toute preuve absente, ambiguïté d'exécution ou permission excessive maintient LIVE fermé. La recette hors production ne démontre ni l'exécution réelle ni une rentabilité future.

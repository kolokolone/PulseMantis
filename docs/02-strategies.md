# Phase 2 — Stratégies Python, versions et isolation

**Décision opérateur du 23 décembre 2026.** Un seul conteneur Docker pour le serveur, le worker et le TLS optionnel. Voir le [contrat livré](02-runtime.md) pour l’isolation par processus, les limites et les différences avec la référence initiale.

[Plan et état de recette](README.md) · [Référence v0.3.2, ligne 741](PulseMantis_SPEC_v0.3.2.md#L741)


## Conditions d'entrée

Disposer des métadonnées instruments et indicateurs, d'identités techniques révocables et d'un stockage persistant. L'objectif est de produire une version exécutable validée et reproductible. Les tests à blanc utilisent des données synthétiques identifiées. Aucun envoi d'ordre ni accès à un compte n'intervient dans cette phase.

## Objets et responsabilités

| Objet | Contenu à conserver | Règle |
|---|---|---|
| Stratégie | Identifiant serveur, nom, auteur, état d'archivage | Renommer ne modifie aucun chemin |
| Brouillon | Code, manifeste, paramètres, révision, provenance | Modifiable même si la validation échoue |
| Diagnostic | Révision analysée, étape, catégorie, ligne, colonne, message | Ne pas rattacher un ancien résultat à une révision plus récente |
| Version | Source immuable, SHA-256, versions SDK et dépendances, manifeste, preuve de validation | Une modification crée une autre version |
| État Python | Version de format, contenu sérialisable borné et rattaché au run | Refuser un format incompatible ou excessif |

L'éditeur présente la liste, la source, les paramètres typés, les erreurs localisées, l'historique et la version sélectionnée. Distinguer visuellement enregistrer, valider, publier et dupliquer. L'archivage logique reste réservé à l'opérateur. Une duplication possède une identité distincte.

## SDK et frontière Rust/Python

Le contrat indicatif Strategy expose on_start(ctx), on_bar(ctx, bar), on_fill(ctx, fill) et on_stop(ctx). Les rappels on_tick et on_timer restent conditionnés par les capacités futures. Déclarer avant démarrage les instruments, paramètres, intervalles, indicateurs, périodes et historique requis.

- Fournir un contexte en lecture seule limité au plan. L'historique s'arrête au temps de connaissance du moteur. L'horloge et l'aléatoire sont injectés.
- Retourner pour chaque indicateur sa valeur, son horodatage et son état. Une valeur en préchauffage reste indisponible. Le calcul standard appartient à Rust.
- Autoriser zéro ou plusieurs intentions typées avec instrument, côté, type, quantité ou montant, limite éventuelle et motif. Valider la forme et les bornes en Rust. Le moteur conservera le dernier mot sur le risque.
- Échanger des messages JSON versionnés sur socket Unix avec identifiant de corrélation. Rejeter réponse tardive, surdimensionnée, non finie, mal typée ou rattachée à un autre run.

## Publication et reprise

1. Vérifier l'identité, les droits sur la ressource et la révision attendue. Capturer la source exacte de la demande.
2. Contrôler syntaxe, classe et signatures, manifeste, types, paramètres et politique d'import. Ne jamais charger du Python utilisateur dans le processus Rust.
3. Exécuter un parcours synthétique isolé qui couvre démarrage, clôture, fill et arrêt. Collecter les diagnostics sans chemins sensibles.
4. Vérifier à nouveau la révision et l'identité du contenu validé. Écrire atomiquement la source sous un identifiant généré puis valider les métadonnées en base.
5. Réconcilier fichiers orphelins et références manquantes après panne. Refuser toute version dont le contenu ne correspond plus à l'empreinte. Conserver les sources référencées par les runs.

## Environnement d'exécution

Le worker est non privilégié, sans réseau, sans clés, sans base et sans socket Docker. Racine en lecture seule, espace temporaire limité, dépendances épinglées. Fixer et mesurer plafonds CPU, mémoire, processus, sortie, taille IPC et temps par appel. À expiration, interrompre le travail et ses descendants, rejeter ses intentions et tracer le diagnostic.

Le code externe exige un environnement dédié jetable sans accès aux autres sources ou exécutions. Un processus séparé dans un worker personnel partagé ne satisfait pas cette condition. Si l'isolation exigée est absente, retourner ISOLATED_RUNTIME_UNAVAILABLE. Le mécanisme concret et les plafonds restent à valider avant ouverture aux agents.

## REST et droits

Sous /api/v1/strategies, prévoir liste, création, lecture, PATCH du brouillon, validation, publication de versions et duplication. Contrôler strategies:read, strategies:write et strategies:validate séparément. Versionner le contrat OpenAPI. Une répétition avec la même clé et le même contenu restitue le résultat initial. Un conflit de révision exige une nouvelle lecture. Aucun paramètre ne permet de changer un run actif.

## Recette à préparer

| ID | Cas | Résultat requis |
|---|---|---|
| 02-A | Faute de syntaxe puis correction | Position exacte, brouillon conservé, publication bloquée puis autorisée |
| 02-B | Deux éditeurs et résultat de validation retardé | Conflit signalé, aucune publication du contenu non validé |
| 02-C | Boucle infinie, excès mémoire, sortie excessive | Limite appliquée, service Rust disponible, travail suivant indépendant |
| 02-D | Code externe tentant réseau, accès à un autre fichier ou à la base | Accès impossible dans l'environnement réel, aucun secret exposé |
| 02-E | Arrêt entre écriture et transaction puis reprise | Orphelin détecté, aucune version exécutable incomplète |
| 02-F | Publier deux fois avec la même clé puis créer une nouvelle version | Une seule publication initiale, ancienne référence et empreinte inchangées |
| 02-G | Client sans validation ou isolation absente | Échec avant exécution, refus audité, aucun repli sur le worker partagé |

La sortie exige le parcours complet depuis l'éditeur et depuis REST, les preuves d'isolation Docker et un test d'immuabilité de la référence active. Rejouer ce dernier avec un run complet dès la phase 3.

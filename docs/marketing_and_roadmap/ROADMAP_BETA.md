# Roadmap de bêta-test — LiftUp

> **Dates de la bêta alignées sur la roadmap v2 (objectifs de track). La date d'ouverture n'est confirmée que si les conditions du §6 sont remplies.**  
> Version : 2.0 — 23 novembre 2026.

## 1. Objectif

Organiser une bêta avec des dates, des responsables, des livrables et des critères de sortie. La bêta doit vérifier des parcours réels, recueillir des retours structurés et transformer les problèmes les plus importants en corrections planifiées. Elle suit les tests de maquette de janvier (5 personnes) et s'inscrit dans la roadmap v2 « Objectifs de track ».

## 2. Les trois dates de référence

| Jalon | Date proposée | Résultat attendu |
|---|---|---|
| **X — Début de la bêta** | **mi-mars 2027** | Version testable distribuée aux participants, consignes et canal de support prêts |
| **Y — Restitution de la bêta** | **fin mai 2027** | Présentation du bilan, des indicateurs, des bugs, des retours utilisateurs et des décisions |
| **Z — Fin de la première vague de corrections** | **à fixer lors de la restitution** | Corrections prioritaires intégrées et vérifiées, avec liste explicite des éléments reportés |

La date Z désigne la fin visée de la première vague de corrections, pas une promesse que toutes les suggestions seront intégrées. Les demandes seront triées selon leur impact, leur coût, leur risque et leur cohérence avec le périmètre du projet.

Historique : la version 1.0 (19 octobre 2026) prévoyait X le 16 novembre 2026, Y le 7 décembre 2026 et Z le 8 janvier 2027. La bêta est décalée à mars–mai 2027.

## 3. Planning détaillé

| Période | Phase | Actions | Livrable / critère de sortie | Porteur |
|---|---|---|---|---|
| Janvier 2027 | Tests de maquette, série 1 | 5 personnes, protocole écrit avant, l'équipe observe sans intervenir | Notes d'observation, consentements, synthèse | Gabriel |
| Janvier 2027 | Reprise du développement | Basculer le gros de l'équipe sur le code | Backlog et sprints | Arthur |
| Février 2027 | 2e consultation de la communauté | Itérer sur les maquettes | Résultats et décisions | Ridjan |
| Avant mi-mars | Préparation technique | Remplir les conditions du §6, vérifier les parcours, les environnements, la création de compte, la persistance et le support | Checklist de lancement remplie ; aucun bug bloquant connu non traité | Arthur |
| Jusqu'à fin mars | Communication | Tenir le rythme de publication (Instagram et TikTok) | Tableau de suivi des publications | Raphaël |
| Jusqu'à fin mars | Recrutement des testeurs | Recruter via le Discord LiftUp, envoyer les consignes, vérifier la compatibilité des appareils, préparer questionnaires et canal de support | 20 testeurs recrutés dont un noyau actif de 10 ; liste anonymisée et consentements | Ridjan |
| Mi-mars (début de la bêta) | Vague 1 : démarrage | Vérifier installation, inscription, connexion et premier parcours | Blocages d'accès identifiés rapidement | Arthur |
| Mars à mai | Vague 2 : usage | Tester les séances, exercices, sauvegarde et récupération des données | Taux de réussite par scénario | Arthur |
| Fin de la bêta | Vague 3 : clôture | Tester les parcours restants, relancer les participants et recueillir les retours finaux | Questionnaire de sortie et liste consolidée | Arthur |
| Fin mai 2027 | Y — Restitution | Présenter chiffres, problèmes, retours, limites, priorités et décisions | Rapport de restitution chiffré et backlog trié | Toute l'équipe |
| Après la restitution | Priorisation et corrections | Classer les retours (bloquant, majeur, normal, amélioration), corriger, tester les régressions | Version corrigée et notes de version (date Z) | Arthur |

Si la disponibilité réelle ne permet pas de tenir ces jalons, la date doit être déplacée avant le lancement plutôt que de réduire les tests de sécurité ou de qualité.

## 4. Périmètre de test proposé

Prioriser les parcours indispensables au MVP :

1. Installer et lancer l'application sur un appareil compatible.
2. Créer un compte et se connecter.
3. Consulter et modifier les informations de profil prévues.
4. Créer ou consulter un programme / une séance, selon les fonctionnalités réellement disponibles dans la version distribuée.
5. Ajouter des exercices, saisir les séries et répétitions, puis sauvegarder.
6. Quitter et relancer l'application, puis vérifier que les données sont toujours présentes.
7. Si l'analyse vidéo est incluse dans la version bêta, envoyer une vidéo compatible et vérifier que l'application présente un résultat explicable, ou un message d'erreur compréhensible.
8. Signaler un bug et remplir le questionnaire de fin.

Ne pas inclure une fonctionnalité dans le protocole si elle n'est pas réellement disponible dans la version candidate. Si la génération de programmes personnalisés ou l'analyse IA n'est pas assez fiable, la documenter comme expérimentale ou l'exclure du périmètre de validation.

## 5. Indicateurs de réussite proposés

Ces objectifs s'appuient sur la cible de la roadmap v2 (20 testeurs recrutés fin mars, dont un noyau actif de 10), mais ils doivent être confirmés par l'équipe avant le lancement.

| Indicateur | Cible proposée | Méthode |
|---|---|---|
| Bêta-testeurs recrutés | 20 à fin mars | Liste anonymisée et consentements |
| Bêta-testeurs actifs (noyau) | 10 | Au moins une session de test documentée |
| Scénarios essentiels terminés | ≥ 80 % des testeurs actifs | Checklist de scénarios |
| Persistance des séries enregistrées | 100 % sur les cas testés | Comparer saisie et données relues après redémarrage |
| Temps de réponse API | < 3 s pour les requêtes ciblées, hors traitement vidéo lourd | Mesure côté client / logs horodatés |
| Disponibilité pendant la fenêtre de test | Objectif de 99 % si l'instrumentation le permet | Surveillance et calcul du temps disponible |
| Bugs bloquants ouverts à la restitution | 0 idéalement ; sinon plan et risque explicités | Backlog de bugs |
| Retours utilisateurs exploitables | Un questionnaire complet par membre du noyau actif (10 visés) | Formulaire de fin |
| Traçabilité des suggestions | 100 % des retours classés | Backlog avec statut : retenu, reporté, refusé |

Les résultats doivent être rapportés avec les nombres absolus et la méthode de calcul. Si la bêta est trop petite pour estimer la disponibilité ou les performances de manière robuste, préciser cette limite au lieu de présenter une mesure comme représentative d'une production à grande échelle.

## 6. Conditions pour ouvrir la bêta

La date d'ouverture n'est confirmée que lorsque ces conditions sont remplies. Porteur : Arthur (pôle tech).

| Condition | État actuel connu | Action |
|---|---|---|
| Hébergement de production | Backend, base de données et service IA tournent en local via Docker Compose | DigitalOcean et VM fournie par Epitech : déployer, tester |
| HTTPS partout | Trafic en clair autorisé côté Android ; CORS ouvert à tous | Activer TLS, interdire le trafic en clair, restreindre CORS |
| Authentification réelle | Le token de connexion actuel est une chaîne simple, pas un JWT signé ; les routes ne vérifient pas le jeton | Implémenter JWT signé et vérification sur chaque route avant toute donnée réelle |
| Consentement RGPD | Consentement explicite non encore implémenté ; les blessures sont une donnée de santé | Écran de consentement explicite avant toute collecte de données de santé, retrait possible, suppression de compte |
| Service IA joint de façon fiable | Adresse du service IA codée en dur dans le backend | Passer par une variable d'environnement, ajouter timeouts et message d'erreur clair |
| Âge minimal | Politique 16 ans et plus prévue, non finalisée | Valider la date de naissance à l'inscription |

## 7. Collecte et traitement des retours

Chaque bug ou suggestion doit contenir :

- un identifiant ;
- le scénario concerné ;
- la version et l'appareil ;
- les étapes pour reproduire ;
- le résultat attendu et le résultat observé ;
- la gravité et l'impact utilisateur ;
- une capture ou un journal si nécessaire, en retirant les données personnelles ;
- un responsable et un statut.

### Grille de priorité

| Niveau | Définition | Exemple |
|---|---|---|
| **P0 — Bloquant** | Empêche l'utilisation ou expose des données | Impossible de se connecter, accès non autorisé |
| **P1 — Majeur** | Empêche un parcours essentiel ou provoque une perte de données | Séries non sauvegardées |
| **P2 — Normal** | Fonctionnement dégradé avec contournement possible | Écran de résultat incomplet |
| **P3 — Amélioration** | Confort, ergonomie ou demande non essentielle | Ajustement visuel |

Une demande populaire n'est pas automatiquement prioritaire : l'équipe doit aussi considérer le risque, la valeur utilisateur, le coût et le périmètre du MVP.

Les tests exigent le consentement écrit des participants, avec une case distincte pour toute vidéo, photo ou donnée de santé. Aucun nom, visage ou témoignage n'est publié sans accord explicite et séparé.

## 8. Réunion de restitution — fin mai 2027

### Agenda proposé (45–60 minutes)

1. Rappel des objectifs et du périmètre.
2. Profil des participants et taux de participation.
3. Résultats chiffrés par scénario.
4. Bugs bloquants et majeurs.
5. Retours qualitatifs récurrents.
6. Limites de l'essai et résultats non concluants.
7. Décisions : corriger, reporter, approfondir ou abandonner.
8. Présentation de la feuille de route jusqu'à la date Z.

### Structure du compte rendu

1. Résumé exécutif.
2. Méthode et taille de l'échantillon.
3. Résultats et indicateurs.
4. Problèmes observés.
5. Citations anonymisées et autorisées.
6. Décisions et raisons.
7. Backlog priorisé avec responsables et dates.
8. Risques restant ouverts.
9. Prochaine date de validation.

## 9. Critère de fin de la vague de corrections (date Z)

La vague de corrections est considérée comme terminée lorsque :

- chaque P0/P1 identifié a été corrigé ou fait l'objet d'une décision de blocage documentée ;
- les corrections ont été vérifiées par un test reproductible ;
- les tests de régression pertinents ont été exécutés ;
- les demandes non retenues ou reportées ont une justification ;
- une version et des notes de changement sont disponibles ;
- l'équipe décide si une deuxième bêta est nécessaire.

## 10. Porteurs

Un seul porteur par pôle.

| Pôle | Porteur | Objectif de track |
|---|---|---|
| UX et tests de maquette | Gabriel | Obligatoire 1 |
| Communication et publications | Raphaël | Obligatoire 2 |
| Communauté et recrutement des testeurs | Ridjan | B |
| Crédibilité et relais | Louis | C |
| Tech, DevOps et support de la bêta | Arthur | Support de la bêta |

## 11. Décisions prises et à prendre

### Décisions prises

- Bêta décalée à mars–mai 2027 (début mi-mars, restitution fin mai).
- Cible : 20 testeurs recrutés fin mars, dont un noyau actif de 10. Les anciens chiffres « 8 à 12 » sont abandonnés.
- Hébergement : DigitalOcean et VM fournie par Epitech.
- Responsables nommés (§10).

### Décisions à prendre

- Fixer la date Z lors de la restitution.
- Confirmer les plateformes et appareils pris en charge.
- Définir les fonctionnalités effectivement testables.
- Valider les critères de succès et le questionnaire.
- Choisir le canal privé de support.
- Définir les règles de confidentialité et de consentement.
- Confirmer la capacité de l'équipe à corriger les retours pendant la période prévue.

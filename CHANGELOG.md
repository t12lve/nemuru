# Journal des versions

Les notes détaillées et les installeurs sont sur la [page des releases](https://github.com/t12lve/nemuru/releases).

## 1.5.4 — 19 décembre 2026

**Correctifs**

- Détection automatique en phase « Rétablir le son » lorsque le volume Windows est déjà revenu à son niveau d'origine (par exemple au réveil du PC).
- Le bouton **Rétablir le son** réessaie le rétablissement audio avant d'effacer l'état mémorisé, affiche un message si le périphérique n'est pas prêt, et ne reste plus bloqué si aucun niveau n'était mémorisé.

## 1.5.3 — 5 décembre 2026

**Correctifs**

- Rétablissement fiable du volume après une mise en veille ou une hibernation : recrée un contrôleur audio neuf au réveil (au lieu de réutiliser l'ancien handle COM potentiellement invalidé), réessaie le temps que le périphérique se réinitialise et vérifie que Windows ne le remet pas à zéro tardivement.
- Applique le niveau de volume avant de lever le mode muet lors de la restauration.

## 1.5.2 — 29 novembre 2026

**Correctifs**

- Saisie libre de la durée : un clic dans le champ était annulé par la fenêtre, la saisie au clavier était ignorée et seuls les raccourcis 15, 30, 45, 60 et 90 minutes fonctionnaient.
- La première touche remplace désormais la durée affichée au lieu de s'y ajouter.
- Même correction pour le champ **Pendant** et pour l'adresse de la télé.
- Rangée des chiffres AZERTY acceptée avec ou sans Verr. Maj. (`&é"'(-è_çà` → `1234567890`).

## 1.5.1 — 29 novembre 2026

- **Réduire** envoie par défaut Nemuru dans la zone de notification.
- **Fermer** demande confirmation par défaut, avec avertissement si un compte est en cours.
- Choix du comportement de **Réduire** et **Fermer** dans le menu, enregistré dans `config.json`.

## 1.5.0 — 29 novembre 2026

- Interface GPU (GPUI) : rendu Direct3D 11, texte DirectWrite, fond animé et logo sur GPU.
- Ajustement du compte en direct : −5, +5 et +15 minutes, et +10 depuis l'icône de notification.
- Aperçu de la courbe de volume et barre de volume pendant le compte.
- Réouverture de la fenêtre au réveil du PC, raccourcis molette, flèches, Entrée et Échap.

## 1.4.1 — 25 octobre 2026

- Réouverture fiable depuis l'icône de la zone de notification.
- Sortie de veille propre, sans info-bulle figée.
- Interface dézoomée de 20 % et hauteur de fenêtre ajustée à 680 px.
- Nom du processus « Nemuru » dans le Gestionnaire des tâches.

## 1.4.0 — 22 octobre 2026

- Logo animé qui sert de barre de progression pendant le compte.
- Fenêtre plus fluide : **Commencer** épinglé, fondus, sections dépliables, horloge qui défile.
- Curseur de volume de Windows libre pendant le compte ; courbe **Sur la fin** par défaut.
- Fenêtre rangée près de l'horloge au démarrage du compte.
- Appairage de la télé par code QR et page locale.
- Site GitHub Pages.

## 1.3.0 — 21 octobre 2026

- Appairage de la Google TV quand l'ordre Cast est refusé.
- Extinction par la touche d'alimentation environ trente secondes avant la fin du compte.
- Allumage par la touche de réveil, ou par un signal de réveil sur le réseau local.

## 1.2.0 — 21 octobre 2026

- Extinction de la Google TV trente secondes avant la fin du compte.
- Vérification et installation automatiques des mises à jour depuis GitHub.

## 1.1.0 — 20 octobre 2026

- Première version publiée : baisse du volume de Windows, puis mise en veille.
- La fenêtre s'ouvre sans rien lancer ; le compte démarre avec **Commencer**.

# Avenzia GlassDock

Dock expérimental en Rust pour Windows 10 et 11 x64, par BestGameClips_. Développement indépendant. La version 0.2 est une première implémentation et la parité avec Glass Dock reste partielle.

**Ctrl + Alt + T** bascule la barre Windows. **Ctrl + Alt + D** ouvre le menu. Le dock masque les barres des tâches sur tous les écrans par défaut et apparaît sur l’écran principal. Explorer continue de fonctionner. Pour garder la barre, clic droit → Paramètres → Afficher la barre Windows. Ce choix est mémorisé.

## Installation

Télécharger la [dernière version](https://github.com/BestGameClips/Avenzia-GlassDock/releases/latest). Choisir Avenzia-GlassDock-Setup.exe pour installer dans son profil ou extraire Avenzia-Portable.zip pour essayer sans installation. La version portable enregistre aussi les réglages dans le profil. Ne lancer qu'une seule copie. Le démarrage automatique est optionnel dans l'installateur.

Les exécutables ne sont pas signés. Vérifier la provenance et comparer le résultat de `Get-FileHash .\Avenzia-GlassDock-Setup.exe` à SHA256SUMS.txt. En cas d’alerte antivirus, arrêter l’installation et vérifier le fichier.

## Utilisation

| Geste | Résultat |
| --- | --- |
| Glisser un .exe ou .lnk local depuis l’Explorateur | Épingler, jusqu’à 24 éléments |
| Glisser une épingle sur une autre | Échanger les positions |
| Clic droit sur une épingle | Désépingler |
| Carrés bleus | Recherche dans les raccourcis du menu Démarrer. Flèches, Entrée ou double-clic, Échap pour fermer |
| Icône soulignée | Activer, restaurer ou réduire la fenêtre |
| Clic droit sur une fenêtre | Accéder au titre ou demander la fermeture |
| Bouton lecture ou molette | Lecture/pause ou volume selon le lecteur |
| Survol d’une fenêtre | Aperçu DWM après 420 ms si disponible |
| Horloge | Calendrier mensuel |
| Menu ou clic droit | Fenêtres, batterie, date, minuteur et commandes |
| Paramètres | Thème, opacité, taille, animations, haut/bas, largeur, masquage |
| Bord haut ou bas du dock masqué | Survoler la petite bande centrale pour le faire revenir |

Le centre de contrôle ouvre les pages Windows pour le réseau, le Bluetooth, le son, le mélangeur, la luminosité et les notifications. Si un raccourci est absent, choisir Toutes les applications. Le menu Fenêtres inclut les fenêtres qui dépassent la largeur disponible. Les applications en plein écran peuvent masquer le dock.

## Dépannage

1. **Barre absente** — appuyer sur Ctrl + Alt + T. Si le dock répond, choisir également Quitter et restaurer Windows dans son menu.
2. **Dock bloqué** — ouvrir le Gestionnaire des tâches avec Ctrl + Maj + Échap. Dans Exécuter une nouvelle tâche, saisir la commande ci-dessous pour l’installation standard. Pour le ZIP, remplacer le chemin par celui du fichier extrait.

```text
"%LOCALAPPDATA%\Programs\AvenziaGlassDock\Avenzia-GlassDock.exe" --restore
```

3. **Si cela ne suffit pas** — dans Détails, afficher la colonne Ligne de commande. Terminer uniquement le processus principal, sans argument --watch. Son surveillant attend sa fin pour réafficher la barre. Si les deux ont déjà été arrêtés, relancer la commande de restauration. En dernier recours, redémarrer Explorateur Windows dans le Gestionnaire des tâches, ou exécuter explorer.exe s’il est absent. Enregistrer son travail avant de fermer la session.
4. **Démarrage en boucle** — désactiver Avenzia GlassDock dans les applications de démarrage. Fermer le dock et renommer le fichier %LOCALAPPDATA%\AvenziaGlassDock\settings.txt pour réinitialiser les paramètres. Pour un essai sans masquage, lancer avec --smoke.
5. **Barre toujours visible** — un autre logiciel peut réserver le raccourci ou empêcher le démarrage du surveillant. Le dock privilégie la barre Windows dans ce cas. Le repositionnement d’Explorer peut conserver une zone réservée.
6. **Désinstallation** — quitter le dock puis Paramètres Windows → Applications → Avenzia GlassDock → Désinstaller. En portable, supprimer le dossier extrait et, si souhaité, le fichier de réglages indiqué ci-dessus.

Le surveillant est une seconde instance du même exécutable. Il attend sur un handle Windows sans boucle active et demande la restauration si le processus principal se termine, y compris après un crash. Il ne détecte pas un simple gel. La restauration automatique dépend du surveillant et d’Explorer. Si tout l’arbre de processus est tué, utiliser le dépannage manuel.

## Performances et confidentialité

Fenêtre Win32 dessinée en GDI, double tampon, icônes conservées en mémoire, vérification à 1 Hz et animation limitée au survol. Aucun compte, télémétrie, capture d’écran ou lecture du presse-papiers. Les fenêtres sont énumérées localement. Les liens d’aide et de mise à jour ouvrent GitHub dans le navigateur à la demande. N’épingler que des raccourcis de confiance.

## Compilation et mises à jour

Sur Windows x64, installer Rust stable MSVC et les outils de compilation Visual Studio C++. Exécuter `cargo test --locked` puis `cargo build --release --locked`. Le binaire est dans target/release. Le workflow [Windows x64](https://github.com/BestGameClips/Avenzia-GlassDock/actions) teste une fausse barre avec arrêt forcé du dock, mesure le processus principal pendant cinq secondes et produit un EXE, un ZIP et un installeur Inno Setup. Ce test ne mesure pas un vrai bureau utilisateur.

Pour une nouvelle release, augmenter la version numérique dans Cargo.toml, actualiser Cargo.lock avec cargo check, puis pousser sur main. Les versions existantes restent intactes. Vérifier les mises à jour compare le numéro installé au fichier version.txt de GitHub. Dans Paramètres, Vérifier GitHub au lancement active cette requête HTTPS optionnelle à chaque lancement. Par défaut elle est désactivée. GitHub reçoit alors l’adresse IP de connexion. Si une version plus récente existe, le dock propose d’ouvrir la release dans le navigateur. Quitter le dock puis installer la nouvelle version. Aucune mise à jour silencieuse.

## Limites de cette version

Pas de réfraction Liquid Glass, de dock indépendant par écran, de galerie de widgets, de panneau Discord, de paroles ou vidéos, d’assistant de première configuration ou d’installation automatique des mises à jour. L’effet est une transparence uniforme. Les raccourcis évitent d’intercepter la touche Windows. Les performances et la récupération après crash restent à confirmer sur Windows 10 et 11 avec Explorer réel, notamment après veille, débranchement d’un écran et changement d’échelle.

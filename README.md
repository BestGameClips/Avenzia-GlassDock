# Avenzia GlassDock

Dock indépendant en Rust pour Windows 10 et 11 x64, par BestGameClips_. Le dock flottant, les reflets sur les bords, l’effet loupe et la capsule d’activité s’inspirent du style Liquid Glass. Sur les versions de Windows 11 compatibles, Avenzia utilise le fond acrylique du compositeur Windows. Si le système refuse cet effet, le dock utilise un dégradé opaque.

**Ctrl + Alt + T** bascule la barre Windows. **Ctrl + Alt + D** ouvre les applications. Le dock masque les barres des tâches d’Explorer par défaut, après confirmation du raccourci et du processus de secours. Pour les garder visibles, ouvrir le centre de contrôle → **Réglages** → **Barre Windows**. Les réglages permettent de déplacer le dock sur un autre écran.

## Installation

Télécharger la [dernière version](https://github.com/BestGameClips/Avenzia-GlassDock/releases/latest). Choisir **Avenzia-GlassDock-Setup.exe** pour installer dans son profil, **Avenzia-GlassDock.msi** pour une installation Windows Installer, ou **Avenzia-Portable.zip** pour essayer sans installation. Les trois formats enregistrent les réglages dans le profil. Choisir un seul format d’installation. L’installateur EXE propose le démarrage automatique en option.

Les exécutables ne sont pas signés. Vérifier la provenance et comparer le résultat de `Get-FileHash .\Avenzia-GlassDock-Setup.exe` à SHA256SUMS.txt. En cas d’alerte antivirus, arrêter l’installation et vérifier le fichier.

## Utilisation

| Geste | Résultat |
| --- | --- |
| Glisser un .exe ou .lnk local depuis l’Explorateur | Épingler, jusqu’à 24 éléments |
| Glisser une épingle sur une autre | Échanger les positions |
| Clic droit sur une épingle | Désépingler ou lancer une nouvelle instance |
| Bouton en grille ou Ctrl + Alt + D | Rechercher parmi les raccourcis du menu Démarrer. Flèches, Entrée ou double-clic pour ouvrir, Échap pour fermer |
| Clic droit sur une application dans la grille | Épingler au dock ou ouvrir le dossier du raccourci |
| Cliquer sur l’icône d’une application ouverte | Activer ou réduire la fenêtre. Si plusieurs fenêtres appartiennent au même programme, choisir la fenêtre à afficher ou à fermer |
| Survol d’une application ouverte | Aperçu DWM après 420 ms si la fenêtre prend en charge les miniatures |
| Capsule à gauche | Titre de la session multimédia Windows, commandes de lecture, minuteurs et chronomètre |
| Horloge à droite | Calendrier mensuel |
| Bouton à deux curseurs | Centre de contrôle, avec volume principal, muet, volume par session, CPU, RAM et batterie |
| Centre de contrôle → Réglages | Acrylique ou fond opaque, thème clair, taille, animations, écran, haut ou bas, largeur, masquage, barre Windows |
| Bord haut ou bas du dock masqué | Survoler la bande du dock pour le faire revenir |

Le centre de contrôle ouvre les commandes de Windows pour le réseau, le Bluetooth, la sortie audio, la luminosité, le mode nuit et les réglages d’alimentation. Le panneau **Alimentation** permet de verrouiller la session et demande confirmation avant un arrêt ou un redémarrage. Le mélangeur intégré ajuste jusqu’à cinq sessions de la sortie audio active. Son bouton **Windows** ouvre le mélangeur système complet. La capsule affiche les titres que les lecteurs compatibles publient dans la session multimédia de Windows.

Le regroupement fonctionne pour les fenêtres dont Avenzia peut identifier l’exécutable. Certains raccourcis, applications empaquetées et processus inaccessibles peuvent garder une icône distincte. Si une application manque, clic droit sur le dock → **Toutes les applications** ouvre la liste Windows. **Rechercher dans Windows** ouvre la recherche système, qui couvre aussi les fichiers.

## Verre et activité audio

Dans **Réglages**, **Réfraction** active une déformation des pixels le long des bords supérieur et inférieur du dock et de sa capsule. La courbure suit la loi de Snell avec un indice de 1,49. Le centre conserve l’acrylique Windows ou son dégradé de secours. Le fond opaque désactive la réfraction.

Le rendu lit localement deux bandes du bureau juste à côté du dock, de 48 pixels de haut au maximum. Ces pixels sont traités en mémoire et libérés après le dessin. Le rendu se renouvelle chaque seconde et lors des animations. Le masquage et le mode plein écran suspendent cet effet.

**Suivi audio** active deux indicateurs locaux. Cliquer sur la capsule pour les consulter ensemble.

- **Discord** affiche la durée depuis la détection d’une session micro active de Discord, PTB, Canary ou Development. La détection vérifie les sessions Windows toutes les trois secondes. Un test micro peut aussi activer l’indicateur. Le navigateur, l’identité des interlocuteurs et le statut exact de l’appel échappent à cette détection.
- **Écouteurs** affiche le nom et le pourcentage du premier périphérique Bluetooth dont Windows fournit le niveau de batterie et qui partage l’identifiant matériel d’une sortie audio active. Le relevé se renouvelle environ toutes les 30 secondes. Certains pilotes omettent ces données. Le bouton Bluetooth ouvre les réglages Windows.

Les deux options sont actives par défaut et se désactivent indépendamment. Le suivi consulte les métadonnées des sessions Windows sans lire le flux du microphone ni se connecter à Discord.

## Dépannage

1. **Barre absente** — appuyer sur Ctrl + Alt + T. Si le dock répond, choisir également Quitter et restaurer Windows dans son menu.
2. **Dock bloqué** — ouvrir le Gestionnaire des tâches avec Ctrl + Maj + Échap. Dans Exécuter une nouvelle tâche, saisir la commande ci-dessous pour l’installation standard. Pour le MSI, utiliser le raccourci **Restaurer la barre Windows** du menu Démarrer ou remplacer `AvenziaGlassDock` par `AvenziaGlassDockMSI` dans le chemin. Pour le ZIP, utiliser le chemin du fichier extrait.

```text
"%LOCALAPPDATA%\Programs\AvenziaGlassDock\Avenzia-GlassDock.exe" --restore
```

3. **Si cela ne suffit pas** — dans Détails, afficher la colonne Ligne de commande. Terminer uniquement le processus principal, sans argument --watch. Son surveillant attend sa fin pour réafficher la barre. Si les deux ont déjà été arrêtés, relancer la commande de restauration. En dernier recours, redémarrer Explorateur Windows dans le Gestionnaire des tâches, ou exécuter explorer.exe s’il est absent. Enregistrer son travail avant de fermer la session.
4. **Démarrage en boucle** — désactiver Avenzia GlassDock dans les applications de démarrage. Fermer le dock et renommer le fichier %LOCALAPPDATA%\AvenziaGlassDock\settings.txt pour réinitialiser les paramètres. Pour un essai sans masquage, lancer avec --smoke.
5. **Barre toujours visible** — un autre logiciel peut réserver le raccourci ou empêcher le démarrage du surveillant. Le dock privilégie la barre Windows dans ce cas. Le repositionnement d’Explorer peut conserver une zone réservée.
6. **Désinstallation** — quitter le dock puis Paramètres Windows → Applications → Avenzia GlassDock → Désinstaller. Pour le MSI, sélectionner **Avenzia GlassDock (MSI)**. En portable, supprimer le dossier extrait. Le MSI et le ZIP conservent le dossier de réglages. Pour une suppression complète, retirer `%LOCALAPPDATA%\AvenziaGlassDock` après avoir fermé le dock et terminé la désinstallation.

Le surveillant est une seconde instance du même exécutable. Il attend sur un handle Windows sans boucle active et demande la restauration si le processus principal se termine, y compris après un crash. Il ne détecte pas un simple gel. La restauration automatique dépend du surveillant et d’Explorer. Si tout l’arbre de processus est tué, utiliser le dépannage manuel.

## Performances et confidentialité

Rendu Win32 avec double tampon GDI et fond acrylique DWM quand Windows le permet. Les icônes sont conservées en mémoire. Le dock surveille les fenêtres environ une fois par seconde et suspend les mises à jour des icônes lorsqu’une application est en plein écran sur son écran. Aucun compte, envoi d’image, télémétrie ou lecture du presse-papiers. Les fenêtres sont énumérées localement. Les liens d’aide et de mise à jour ouvrent GitHub dans le navigateur à la demande. N’épingler que des raccourcis de confiance.

## Compilation et mises à jour

Sur Windows x64, installer Rust stable MSVC et les outils de compilation Visual Studio C++. Exécuter `cargo test --locked` puis `cargo build --release --locked`. Le binaire est dans target/release. Le workflow [Windows x64](https://github.com/BestGameClips/Avenzia-GlassDock/actions) vérifie l’ouverture du lanceur, du centre de contrôle et des réglages, simule un arrêt forcé avec une barre de test, mesure le processus principal pendant cinq secondes et produit un EXE, un ZIP, un installeur Inno Setup et un MSI WiX. Ce test ne mesure pas un vrai bureau utilisateur.

Pour une nouvelle release, augmenter la version numérique dans Cargo.toml, actualiser Cargo.lock avec cargo check, puis pousser sur main. Les versions existantes restent intactes. Vérifier les mises à jour compare le numéro installé au fichier version.txt de GitHub. Dans Paramètres, Vérifier GitHub au lancement active cette requête HTTPS optionnelle à chaque lancement. Par défaut elle est désactivée. GitHub reçoit alors l’adresse IP de connexion. Si une version plus récente existe, le dock propose d’ouvrir la release dans le navigateur. Quitter le dock puis installer la nouvelle version. Aucune mise à jour silencieuse.

## Limites de cette version

Le matériau acrylique vient de Windows. La réfraction sur toute la surface, une instance du dock par écran, les commandes d’appel Discord, les niveaux séparés gauche, droite et boîtier, les pochettes animées, la recherche de fichiers intégrée et les mises à jour en arrière-plan restent à implémenter. Un dock peut être placé sur l’écran choisi. Le raccourci Ctrl + Alt + D permet d’ouvrir le lanceur sans intercepter la touche Windows.

Les tests Actions utilisent un bureau de test et une barre factice. La composition visuelle, le plein écran, la récupération d’Explorer et les changements d’écran ou de DPI restent à vérifier sur des PC Windows 10 et 11.

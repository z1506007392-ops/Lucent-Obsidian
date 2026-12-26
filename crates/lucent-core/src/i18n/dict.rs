//! The dictionaries (`i18n/`) at run time: the native widgets look strings up by key. Each language is parsed once, when
//! first asked for.

use std::collections::HashMap;
use std::sync::OnceLock;

use super::Lang;

/// `"key": "value"` pairs of one TS object literal starting at `start` and ending at the first
/// line that is just `}` / `};` (values keep their TS escapes; see `unescape`).
pub(crate) fn pairs(src: &str, start: &str) -> Vec<(String, String)> {
    let from = src.find(start).unwrap_or_else(|| panic!("{start} not found")) + start.len();
    let body = &src[from..from + src[from..].find("\n}").expect("object end")];
    let mut strings = Vec::new(); // (literal, followed by ':')
    let mut chars = body.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        if c != '"' {
            continue;
        }
        let mut end = i + 1;
        while let Some((j, c)) = chars.next() {
            end = j;
            if c == '\\' {
                chars.next();
            } else if c == '"' {
                break;
            }
        }
        let colon = body[end + 1..].trim_start().starts_with(':');
        strings.push((body[i + 1..end].to_string(), colon));
    }
    let mut out = Vec::new();
    let mut it = strings.into_iter();
    while let Some((s, colon)) = it.next() {
        if colon {
            out.push((s, it.next().expect("value").0));
        }
    }
    out
}

/// The escapes of a TS string literal: `\"`, `\\`, `\n`, `\t`, `\uXXXX`, `\u{…}`.
pub(crate) fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match it.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('u') => {
                let hex: String = if it.peek() == Some(&'{') {
                    it.next();
                    it.by_ref().take_while(|&c| c != '}').collect()
                } else {
                    it.by_ref().take(4).collect()
                };
                if let Some(ch) = u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32) {
                    out.push(ch);
                }
            }
            Some(other) => out.push(other),
            None => {}
        }
    }
    out
}

fn source(lang: Lang) -> (&'static str, &'static str) {
    match lang {
        Lang::En => (include_str!("../../i18n/translations.ts"), "const en = {"),
        Lang::Zh => (include_str!("../../i18n/locales/zh.ts"), "= {"),
    }
}

type Dict = HashMap<&'static str, &'static str>;

/// Strings only the native dock has: `(key, English, French)`. A dictionary that has the key wins; the Chinese is in
/// `i18n/native.txt`.
pub const NATIVE: &[(&str, &str, &str)] = &[
    ("settings.appPreviewControls", "Playback buttons in previews", "Boutons de lecture dans les aperçus"),
    ("settings.appPreviewControlsHint", "Previous, play and next under the windows of an app that plays music or a video.", "Précédent, lecture et suivant sous les fenêtres d’une application qui joue de la musique ou une vidéo."),
    ("preview.actionUnavailable", "The app no longer accepts this command", "L'application n'accepte plus cette commande"),
    ("winx.control", "Control Panel", "Panneau de configuration"),
    ("desktops.move", "Move windows between desktops", "Changer une fenêtre de bureau"),
    ("settings.perScreenHint", "Pick which screen's bar you edit at the top of this page.", "Choisissez en haut de cette page l'écran dont vous réglez la barre."),
    ("settings.barText", "Bar text color", "Couleur du texte de la barre"),
    ("menu.pinStart", "Pin to Start menu", "Épingler au menu Démarrer"),
    ("settings.attentionStyle", "Attention effect", "Effet d'attention"),
    ("settings.attentionFlash", "Flash", "Clignotement"),
    ("settings.attentionBounce", "Bounce", "Rebond"),
    ("settings.windowGap", "Window gap", "Espacement des fenêtres"),
    ("settings.windowGapHint", "Space between the dock and maximized windows, from 0 to 48 px.", "Espace entre le dock et les fenêtres agrandies, de 0 à 48 px."),
    ("settings.hideMaximized", "Also hide over maximized windows", "Masquer aussi devant les fenêtres agrandies"),
    ("settings.adaptiveKeepStretched", "Keep adaptive bar stretched", "Garder la barre adaptative étirée"),
    (
        "settings.adaptiveKeepStretchedHint",
        "Stay stretched while any visible maximized window is on the screen, even behind smaller windows",
        "Reste étirée tant qu'une fenêtre agrandie est visible sur l'écran, même derrière une plus petite fenêtre",
    ),
    ("settings.autoBalanceSearch", "Auto-balance Search bar width", "Équilibrer la largeur de la recherche"),
    (
        "settings.autoBalanceSearchHint",
        "Dynamically resize the Search tile left of the divider so both sides stay symmetrical",
        "Ajuste dynamiquement la largeur de la recherche à gauche du séparateur pour garder les deux côtés symétriques",
    ),
    ("settings.winKeyOpensSearch", "Open Search on Windows key", "Ouvrir la recherche avec la touche Win"),
    (
        "settings.winKeyOpensSearchHint",
        "Pressing the Windows key opens Search when Search is on the bar (clicking the Start icon still opens Start)",
        "La touche Windows ouvre la recherche lorsqu'elle est dans la barre (cliquer sur Démarrer ouvre toujours le menu)",
    ),
    ("menu.runAsAdmin", "Run as administrator", "Exécuter en tant qu'administrateur"),
    ("menu.endTask", "End task", "Fin de tâche"),
    ("menu.copyPath", "Copy as path", "Copier comme chemin"),
    ("menu.properties", "Properties", "Propriétés"),
    ("widget.wifi.name", "Wi-Fi", "Wi-Fi"),
    ("widget.wifi.desc", "The network in use, its signal, and the network list", "Le réseau utilisé, son signal et la liste des réseaux"),
    ("net.notConnected", "Not connected", "Non connecté"),
    ("net.connectedShort", "Connected", "Connecté"),
    ("menu.unpinStart", "Unpin from Start menu", "Détacher du menu Démarrer"),
    ("menu.pinBoth", "Pin to dock and Start menu", "Épingler au dock et au menu Démarrer"),
    ("menu.startPicture", "Image or GIF…", "Image ou GIF…"),
    ("menu.startPictureReset", "Back to the Airybar mark", "Revenir au logo Airybar"),
    ("settings.alwaysOnTop", "Always on top", "Toujours au premier plan"),
    ("settings.desktopOnly", "Only on the desktop", "Seulement sur le bureau"),
    (
        "settings.desktopOnlyHint",
        "The bar shows only while the desktop and your wallpaper are in front. Any open app slides it away; the screen edge brings it back",
        "La barre ne s'affiche que lorsque le bureau est au premier plan, avec votre fond d'écran. Toute application ouverte la masque, le bord de l'écran la rappelle",
    ),
    ("settings.dockExtraHeight", "Extra dock height", "Hauteur supplémentaire du dock"),
    ("settings.gpu", "GPU", "GPU"),
    ("settings.gpuHint", "Which processor draws the bar and its animations. The docks rebuild on it as soon as you pick another one.", "Quel processeur dessine la barre et ses animations. Les docks se reconstruisent dessus dès que vous en choisissez un autre"),
    ("settings.gpuMode", "Processor", "Processeur"),
    ("settings.gpuActive", "In use", "Utilisée"),
    ("settings.gpuAuto", "Automatic", "Automatique"),
    ("settings.gpuIntegrated", "Integrated (iGPU)", "Intégrée (iGPU)"),
    ("settings.gpuDiscrete", "Discrete (dGPU)", "Dédiée (dGPU)"),
    ("settings.barAdaptive", "Adaptive", "Adaptative"),
    ("settings.autoHideStyle", "Hide animation", "Animation de masquage"),
    ("settings.autoHideSlide", "Slide", "Glissement"),
    ("settings.autoHideFade", "Fade", "Fondu"),
    ("settings.autoHideScale", "Modern", "Moderne"),
    ("settings.dragHint", "You can also drag the bar itself up or down: it stays where you drop it, and snaps to the top past the middle of the screen.", "Vous pouvez aussi faire glisser la barre vers le haut ou le bas : elle reste où vous la lâchez, et passe en haut au-delà du milieu de l'écran."),
    ("settings.keepOtherScreens", "Keep the bar on the other screens", "Garder la barre sur les autres écrans"),
    ("settings.keepOtherScreensHint", "A game or fullscreen app hides the bar only on its own screen, even while you use another one. Rest the cursor on the screen edge to open it there.", "Un jeu ou une application en plein écran masque la barre seulement sur son écran, même quand vous en utilisez un autre. Laissez le curseur au bord de l'écran pour l'y ouvrir."),
    ("settings.font", "Font", "Police"),
    ("settings.lockWidgets", "Lock widgets", "Verrouiller les widgets"),
    ("settings.unlockWidgets", "Unlock widgets", "Déverrouiller les widgets"),
    ("settings.dateFormat", "Date", "Date"),
    ("settings.dateFormatHint", "The order of day, month and year on the clock. Automatic follows the language.", "L'ordre du jour, du mois et de l'année sur l'horloge. Automatique suit la langue."),
    ("startbtn.windows", "Use Windows logo", "Utiliser le logo Windows"),
    ("settings.lockBarSize", "Lock the bar size", "Verrouiller la taille de la barre"),
    ("settings.lockBarSizeHint", "Dragging the ends or the edge of the bar no longer resizes it. The size slider still works.", "Tirer les bouts ou le bord de la barre ne la redimensionne plus. Le curseur de taille fonctionne toujours."),
    ("settings.lockWidgetsHint", "Widgets on the bar can no longer be moved, resized or removed by accident.", "Les widgets de la barre ne peuvent plus être déplacés, redimensionnés ou retirés par erreur."),
    ("settings.oldThemes", "Old themes", "Anciens thèmes"),
    ("settings.legacy", "Legacy mode", "Mode Legacy"),
    ("settings.legacyHint", "The original look: Segoe UI, clear liquid glass, the bulge. Off puts your look back.", "Le look d'origine : Segoe UI, verre liquide clair, la bulle. Désactivé, votre look revient."),
    ("settings.oldThemesHint", "The brighter colors from older versions.", "Les couleurs plus vives des anciennes versions."),
    ("settings.adaptiveSplitStretch", "Keep stretched in split-screen", "Rester étirée en écran partagé"),
    ("settings.adaptiveSplitStretchHint", "Keeps the adaptive bar stretched when snapped windows fill the screen.", "Garde la barre adaptative étirée lorsque des fenêtres ancrées remplissent l'écran."),
    ("settings.screenshotDock", "Show the bar in screenshots", "Montrer la barre dans les captures d'écran"),
    ("settings.screenshotDockHint", "With Print Screen, Windows+Shift+S and the Snipping Tool. The glass pauses for a few seconds, then goes live again.", "Avec Impr. écran, Windows+Maj+S et l'Outil Capture. Le verre se fige quelques secondes, puis redevient vivant."),
    ("settings.volumeStep", "Volume step of the mouse wheel", "Pas du volume à la molette"),
    ("settings.gamePerformance", "In-game performance", "Performances en jeu"),
    ("settings.gameMode", "Game mode", "Mode jeu"),
    ("settings.quickToggles", "Quick toggles", "Interrupteurs rapides"),
    ("settings.toggleHotspot", "Mobile hotspot", "Point d'accès mobile"),
    ("settings.toggleFocus", "Focus (Airybar)", "Concentration (Airybar)"),
    ("settings.toggleMic", "Microphone", "Micro"),
    ("settings.toggleSaver", "Energy saver", "Économiseur d'énergie"),
    ("settings.toggleDark", "Windows dark mode", "Mode sombre de Windows"),
    ("battery.saver", "Battery saver", "Économiseur de batterie"),
    ("battery.saverHint", "Applies while the PC runs on battery", "S'applique quand le PC est sur batterie"),
    ("battery.settings", "Power settings", "Paramètres d'énergie"),
    ("picker.categoryOff", "The widgets of this category are turned off in Settings › Modules.", "Les widgets de cette catégorie sont désactivés dans Paramètres › Modules."),
    ("tray.appMenu", "App menu", "Menu de l'application"),
    ("tray.dropPin", "Release to pin", "Relâchez pour épingler"),
    ("tray.dropCancel", "Release to cancel", "Relâchez pour annuler"),
    ("tray.dragToPin", "Drag to the bar to pin", "Glissez vers la barre pour épingler"),
    ("tray.pin", "Keep on the bar", "Garder sur la barre"),
    ("tray.unpin", "Remove from the bar", "Retirer de la barre"),
    ("settings.altTabHover", "Select a window by moving the mouse over it", "Sélectionner une fenêtre au survol de la souris"),
    ("settings.adminKeys", "Work over administrator apps", "Fonctionner par-dessus les applications administrateur"),
    ("settings.adminKeysHint", "Alt+Tab and the Windows key keep opening Airybar while an app run as administrator is in front. Windows asks for permission once: a small helper is added to Program Files.", "Alt+Tab et la touche Windows continuent d'ouvrir Airybar quand une application lancée en administrateur est devant. Windows demande l'autorisation une fois : un petit assistant est ajouté dans Program Files."),
    ("settings.adminKeysFailed", "Permission was not given: nothing was changed", "Autorisation refusée : rien n'a été modifié"),
    ("settings.adminKeysOld", "The key helper is out of date", "L'assistant clavier n'est plus à jour"),
    ("settings.adminKeysUpdate", "Update", "Mettre à jour"),
    ("devices.noLevel", "Doesn't share its battery level", "Ne communique pas sa batterie"),
    ("devices.emptyHint", "No connected device found. Bluetooth devices, Logitech wireless devices and Xbox controllers appear here once they are on.", "Aucun appareil connecté. Les appareils Bluetooth, les périphériques sans fil Logitech et les manettes Xbox apparaissent ici une fois allumés."),
    ("devices.settings", "Bluetooth settings", "Paramètres Bluetooth"),
    ("widget.notifications.name", "Notifications", "Notifications"),
    ("widget.notifications.desc", "Windows' notification center: read, open or clear what apps sent you", "Le centre de notifications de Windows : lire, ouvrir ou effacer ce que les applications ont envoyé"),
    ("notifications.none", "No new notifications", "Aucune nouvelle notification"),
    ("notifications.clearAll", "Clear all", "Tout effacer"),
    ("notifications.off", "Access is off", "Accès désactivé"),
    ("notifications.offHint", "Windows does not let apps read your notifications yet. In Windows settings, turn on notification access for this device, for apps, and for desktop apps. They stay on this PC.", "Windows ne laisse pas encore les applications lire vos notifications. Dans les paramètres Windows, activez l'accès aux notifications pour cet appareil, pour les applications et pour les applications de bureau. Elles restent sur ce PC."),
    ("notifications.allow", "Open Windows settings", "Ouvrir les paramètres Windows"),
    ("settings.iconMagnify", "Icons grow on hover", "Les icônes grossissent au survol"),
    ("settings.iconMagnifyInPlace", "Icons stay in their place", "Les icônes restent à leur place"),
    ("settings.iconMagnifyInPlaceHint", "They still grow under the cursor, without pushing their neighbors aside.", "Elles grossissent toujours sous le curseur, sans pousser leurs voisines."),
    ("settings.iconMagnifyHint", "Off: the icons stay in place under the cursor, the bubble effect still follows it.", "Désactivé : les icônes restent en place sous le curseur, l'effet de bulle le suit toujours."),
    ("settings.dimMinimized", "Dim minimized apps", "Atténuer les applications réduites"),
    ("settings.dimMinimizedHint", "An app whose windows are all minimized shows a fainter icon.", "Une application dont toutes les fenêtres sont réduites affiche une icône plus pâle."),
    ("settings.splitOpenApps", "Open apps on their own side", "Les applications ouvertes de leur côté"),
    ("settings.splitOpenAppsHint", "A pinned app moves past the divider while it is open and goes back to its place once it is closed. Off: pinned apps never move.", "Une application épinglée passe de l'autre côté du séparateur tant qu'elle est ouverte et revient à sa place une fois fermée. Désactivé : les applications épinglées ne bougent pas."),
    ("settings.minimizedOpacity", "Visibility of minimized apps", "Visibilité des applications réduites"),
    ("widget.folder.name", "App Folder", "Dossier d'applications"),
    ("widget.folder.desc", "Group apps in one tile, with your own picture or GIF", "Regroupe des apps dans une tuile, avec votre image ou GIF"),
    ("modules.allOn", "Turn all on", "Tout activer"),
    ("settings.dayNight", "Day and night themes", "Thèmes jour et nuit"),
    ("settings.dayNightHint", "Switch between two themes on their own, with Windows' light and dark mode or at sunrise and sunset in your weather city.", "Passe tout seul d'un thème à l'autre, avec le mode clair ou sombre de Windows ou au lever et au coucher du soleil de votre ville météo."),
    ("settings.dayNightOff", "Off", "Désactivé"),
    ("settings.dayNightWindows", "Windows mode", "Mode de Windows"),
    ("settings.dayNightSun", "Sunrise and sunset", "Lever et coucher du soleil"),
    ("settings.dayTheme", "Day theme", "Thème de jour"),
    ("settings.nightTheme", "Night theme", "Thème de nuit"),
    ("settings.accentWindows", "Windows accent color", "Couleur d'accentuation de Windows"),
    ("settings.accentWindowsHint", "The accent follows the one set in Windows, even when Windows takes it from your wallpaper.", "L'accent suit celui de Windows, même quand Windows le prend dans votre fond d'écran."),
    ("setup.dayNight.hint", "Changes theme with Windows' light and dark mode. Pick the day and night themes in Settings › Appearance.", "Change de thème avec le mode clair ou sombre de Windows. Choisissez les thèmes de jour et de nuit dans Paramètres › Verre liquide."),
    ("setup.ready.title", "You're all set", "Tout est prêt"),
    ("setup.ready.subtitle", "Six things worth knowing before you start.", "Six choses utiles à savoir avant de commencer."),
    ("setup.tip.restore", "Gives the Windows taskbar back at any time.", "Rend la barre des tâches de Windows à tout moment."),
    ("setup.tip.pinTitle", "Pin by dragging", "Épinglez en glissant"),
    ("setup.tip.pin", "Drag a shortcut, a program or a folder from the desktop or Explorer onto the bar.", "Glissez un raccourci, un programme ou un dossier du bureau ou de l'Explorateur sur la barre."),
    ("setup.tip.switcherTitle", "Window switcher", "Sélecteur de fenêtres"),
    ("setup.tip.switcher", "Alt + Tab shows every open window with a live preview.", "Alt + Tab montre chaque fenêtre ouverte avec un aperçu en direct."),
    ("setup.tip.menuTitle", "Right-click the bar", "Clic droit sur la barre"),
    ("setup.tip.menu", "Add widgets, open Settings or undo your last change.", "Ajoutez des widgets, ouvrez les Paramètres ou annulez la dernière modification."),
    ("setup.tip.toolsTitle", "Windows tools", "Outils de Windows"),
    ("setup.tip.tools", "Right-click the Start button for Terminal, Device Manager, Control Panel and the other Windows tools.", "Clic droit sur le bouton Démarrer pour le Terminal, le Gestionnaire de périphériques, le Panneau de configuration et les autres outils de Windows."),
    ("setup.tip.modulesTitle", "More widgets", "Plus de widgets"),
    ("setup.tip.modules", "Settings › Modules turns each widget on or off. A widget turned off leaves the bar and the widget list.", "Paramètres › Modules active ou désactive chaque widget. Un widget désactivé quitte la barre et la liste des widgets."),
];

/// Values are leaked: a dictionary lives for the whole process (one per language used, about 100 KB).
fn dictionary(lang: Lang) -> &'static Dict {
    static DICTS: [OnceLock<Dict>; 2] = [const { OnceLock::new() }; 2];
    DICTS[lang as usize].get_or_init(|| {
        let (src, start) = source(lang);
        let mut d: Dict = pairs(src, start).into_iter().map(|(k, v)| (&*Box::leak(k.into_boxed_str()), &*Box::leak(unescape(&v).into_boxed_str()))).collect();
        for &(k, en, fr) in NATIVE {
            d.entry(k).or_insert_with(|| bi(lang, fr, en));
        }
        d
    })
}

/// A native string written in the code in French and English, in `lang`: English, or the Chinese of `i18n/native.txt`,
/// one line per English text (English while a line is missing). The French text is only the code's own note now.
pub fn bi(lang: Lang, _fr: &'static str, en: &'static str) -> &'static str {
    static TABLE: OnceLock<HashMap<&str, &str>> = OnceLock::new();
    if lang != Lang::Zh {
        return en;
    }
    let table = TABLE.get_or_init(|| NATIVE_TABLE.lines().skip(1).filter_map(|l| l.split_once('|')).collect());
    table.get(en).copied().unwrap_or(en)
}

const NATIVE_TABLE: &str = include_str!("../../i18n/native.txt");

/// The webview string `key` in `lang`; English when it is missing there, the key itself when nowhere.
pub fn ui(lang: Lang, key: &'static str) -> &'static str {
    dictionary(lang).get(key).or_else(|| dictionary(Lang::En).get(key)).copied().unwrap_or(key)
}

/// A key built at run time (`td` in the WebView: `tier.${key}`): None when no dictionary has it.
pub fn ui_dyn(lang: Lang, key: &str) -> Option<&'static str> {
    dictionary(lang).get(key).or_else(|| dictionary(Lang::En).get(key)).copied()
}

/// `ui` with its `{name}` placeholders filled.
pub fn ui_fill(lang: Lang, key: &'static str, args: &[(&str, &str)]) -> String {
    let mut s = ui(lang, key).to_string();
    for (name, value) in args {
        s = s.replace(&format!("{{{name}}}"), value);
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_strings_are_in_every_language() {
        let braces = |s: &str| s.matches('{').count();
        let mut seen = std::collections::HashSet::new();
        for line in NATIVE_TABLE.lines() {
            let row: Vec<&str> = line.split('|').collect();
            assert!(row.len() == 2 && row.iter().all(|c| !c.trim().is_empty() && braces(c) == braces(row[0])), "{line}");
            assert!(seen.insert(row[0]), "twice: {}", row[0]);
        }
        for (key, en, _) in NATIVE {
            assert!(seen.contains(en), "{key} is not in native.txt");
        }
        assert_eq!((bi(Lang::Zh, "Licence", "License"), bi(Lang::En, "Licence", "License")), ("许可证", "License"));
        assert_eq!(bi(Lang::Zh, "Pas traduit", "Not in the table"), "Not in the table");
    }

    #[test]
    fn runtime_lookup_reads_the_webview_dictionaries() {
        assert_eq!(ui(Lang::En, "volume.title"), "Volume");
        assert!(!ui(Lang::Zh, "volume.title").is_ascii());
        assert_eq!(ui(Lang::En, "no.such.key"), "no.such.key");
        assert_eq!(unescape(r#"a\"b\\cé\u{1F600}\n"#), "a\"b\\cé😀\n");
        let filled = ui_fill(Lang::En, "storage.freeOf", &[("free", "12 GB"), ("total", "1 TB")]);
        assert!(filled.contains("12 GB") && filled.contains("1 TB") && !filled.contains('{'), "{filled}");
    }
}

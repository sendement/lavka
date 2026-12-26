//! Shelves of the first page: what people look for first, chosen by hand,
//! and by which of the store's categories the rest of a shelf is found.

use crate::catalog::{Catalog, Pkg};
use crate::i18n::t;

pub struct Shelf {
    pub en: &'static str,
    pub ru: &'static str,
    pub ids: &'static [&'static str],
    cats: &'static [&'static str],
    /// Not those with one of these.
    but: &'static [&'static str],
}

impl Shelf {
    pub fn title(&self) -> &'static str {
        t(self.en, self.ru)
    }

    fn has(&self, p: &Pkg) -> bool {
        let of = |list: &[&str]| p.cats.iter().any(|c| list.contains(&c.as_str()));
        of(self.cats) && !of(self.but)
    }

    /// The chosen ones that are in the catalogue.
    pub fn chosen(&self, c: &Catalog) -> Vec<String> {
        self.ids.iter().filter_map(|i| c.get(i)).map(|p| p.id.clone()).collect()
    }

    /// All of the shelf: the chosen ones, then the rest by name.
    pub fn members(&self, c: &Catalog) -> Vec<String> {
        let mut out = self.chosen(c);
        let mut rest: Vec<_> = c.all.iter().filter(|p| self.has(p) && !out.contains(&p.id)).collect();
        rest.sort_by_cached_key(|p| p.name.to_lowercase());
        out.extend(rest.iter().map(|p| p.id.clone()));
        out
    }
}

#[rustfmt::skip]
pub const SHELVES: &[Shelf] = &[
    Shelf { en: "Games and launchers", ru: "Игры и лаунчеры", cats: &["Game"], but: &["Emulator"], ids: &[
        "com.valvesoftware.Steam", "com.heroicgameslauncher.hgl", "net.lutris.Lutris", "com.usebottles.bottles", "org.prismlauncher.PrismLauncher",
        "com.vysp3r.ProtonPlus", "net.davidotek.pupgui2", "com.github.Matoking.protontricks", "com.moonlight_stream.Moonlight", "dev.lizardbyte.app.Sunshine",
        "io.github.unknownskl.greenlight", "io.itch.itch", "io.github.sharkwouter.Minigalaxy", "com.steamgriddb.steam-rom-manager" ] },
    Shelf { en: "Emulators", ru: "Эмуляторы", cats: &["Emulator"], but: &[], ids: &[
        "net.retrodeck.retrodeck", "org.libretro.RetroArch", "org.DolphinEmu.dolphin-emu", "net.pcsx2.PCSX2", "org.ppsspp.PPSSPP", "net.rpcs3.RPCS3",
        "org.duckstation.DuckStation", "info.cemu.Cemu" ] },
    Shelf { en: "Browsers", ru: "Браузеры", cats: &["WebBrowser"], but: &[], ids: &[
        "org.mozilla.firefox", "com.google.Chrome", "org.chromium.Chromium", "com.brave.Browser", "com.vivaldi.Vivaldi", "app.zen_browser.zen",
        "io.gitlab.librewolf-community", "com.opera.Opera", "org.torproject.torbrowser-launcher", "org.kde.falkon" ] },
    Shelf { en: "Talking and mail", ru: "Общение и почта", cats: &["InstantMessaging", "Chat", "Email", "VideoConference"], but: &[], ids: &[
        "org.telegram.desktop", "com.discordapp.Discord", "dev.vencord.Vesktop", "org.signal.Signal", "com.rtosta.zapzap", "com.viber.Viber",
        "im.riot.Riot", "org.mozilla.thunderbird", "com.slack.Slack", "us.zoom.Zoom", "org.ferdium.Ferdium", "im.dino.Dino" ] },
    Shelf { en: "Films, music, recording", ru: "Кино, музыка, запись", cats: &["AudioVideo", "Audio", "Video"], but: &[], ids: &[
        "org.videolan.VLC", "io.mpv.Mpv", "com.spotify.Client", "tv.kodi.Kodi", "com.stremio.Stremio", "org.jellyfin.JellyfinDesktop", "io.freetubeapp.FreeTube",
        "com.obsproject.Studio", "org.kde.kdenlive", "org.shotcut.Shotcut", "org.audacityteam.Audacity", "fr.handbrake.ghb", "org.nickvision.tubeconverter",
        "org.strawberrymusicplayer.strawberry", "com.github.wwmm.easyeffects", "org.ardour.Ardour" ] },
    Shelf { en: "Drawing and photos", ru: "Рисование и фото", cats: &["Graphics"], but: &["Viewer"], ids: &[
        "org.gimp.GIMP", "org.kde.krita", "org.inkscape.Inkscape", "org.blender.Blender", "com.github.PintaProject.Pinta", "org.darktable.Darktable",
        "com.rawtherapee.RawTherapee", "org.kde.digikam", "org.upscayl.Upscayl", "org.freecad.FreeCAD", "org.flameshot.Flameshot" ] },
    Shelf { en: "Office and notes", ru: "Документы и заметки", cats: &["Office"], but: &["Finance"], ids: &[
        "org.libreoffice.LibreOffice", "org.onlyoffice.desktopeditors", "com.wps.Office", "md.obsidian.Obsidian", "com.logseq.Logseq", "net.cozic.joplin_desktop",
        "org.kde.okular", "org.gnome.Evince", "com.calibre_ebook.calibre", "com.github.johnfactotum.Foliate", "net.ankiweb.Anki", "org.zotero.Zotero" ] },
    Shelf { en: "Development", ru: "Разработка", cats: &["Development"], but: &[], ids: &[
        "com.visualstudio.code", "com.vscodium.codium", "dev.zed.Zed", "com.sublimehq.SublimeText", "com.jetbrains.PyCharm-Community", "com.jetbrains.IntelliJ-IDEA-Community",
        "com.google.AndroidStudio", "org.godotengine.Godot", "io.dbeaver.DBeaverCommunity", "com.getpostman.Postman", "com.usebruno.Bruno",
        "io.podman_desktop.PodmanDesktop", "io.qt.QtCreator", "org.gnome.Builder" ] },
    Shelf { en: "Files, passwords, network", ru: "Файлы, пароли, сеть", cats: &["Network", "FileTransfer", "P2P", "RemoteAccess", "Security"], but: &["WebBrowser", "InstantMessaging", "Chat", "Email"], ids: &[
        "org.qbittorrent.qBittorrent", "com.transmissionbt.Transmission", "org.localsend.localsend_app", "com.bitwarden.desktop", "org.keepassxc.KeePassXC",
        "com.rustdesk.RustDesk", "com.anydesk.Anydesk", "org.remmina.Remmina", "com.nextcloud.desktopclient.nextcloud", "com.dropbox.Client",
        "org.filezillaproject.Filezilla", "com.protonvpn.www", "org.cryptomator.Cryptomator" ] },
    Shelf { en: "The system", ru: "Система", cats: &["System", "Utility"], but: &[], ids: &[
        "com.github.tchx84.Flatseal", "io.github.flattool.Warehouse", "it.mijorus.gearlever", "io.missioncenter.MissionCenter", "net.nokyan.Resources", "org.gnome.Boxes",
        "org.virt_manager.virt-manager", "org.kde.filelight", "org.gnome.baobab", "org.bleachbit.BleachBit", "org.gnome.DejaDup", "org.freedesktop.Piper",
        "io.github.antimicrox.antimicrox", "org.kde.ark", "io.github.peazip.PeaZip" ] },
    Shelf { en: "Learning and science", ru: "Учёба и наука", cats: &["Education", "Science"], but: &[], ids: &[] },
];

/// A category's words, so that "браузер" finds browsers whose authors wrote
/// nothing in Russian.
#[rustfmt::skip]
const WORDS: &[(&str, &str)] = &[
    ("WebBrowser", "браузер интернет browser"), ("InstantMessaging", "мессенджер чат общение messenger"), ("Chat", "мессенджер чат общение"), ("Email", "почта mail"),
    ("Player", "плеер проигрыватель"), ("Video", "видео"), ("Audio", "звук аудио музыка"), ("Music", "музыка"), ("AudioVideoEditing", "монтаж редактор видео"),
    ("Game", "игра игры"), ("Emulator", "эмулятор приставка"), ("Graphics", "графика рисование картинки"), ("RasterGraphics", "рисовать рисование"), ("Photography", "фото фотографии"),
    ("Office", "офис документы"), ("WordProcessor", "текст документы word"), ("Spreadsheet", "таблицы excel"), ("TextEditor", "текстовый редактор блокнот"),
    ("Development", "разработка программирование"), ("IDE", "среда разработки"), ("P2P", "торрент torrent"), ("FileTransfer", "загрузка скачать файлы"),
    ("RemoteAccess", "удалённый доступ удаленный"), ("Security", "безопасность пароли"), ("Calculator", "калькулятор"), ("Calendar", "календарь"), ("Archiving", "архиватор архив"),
    ("FileManager", "файловый менеджер файлы"), ("TerminalEmulator", "терминал консоль"), ("Education", "учёба учеба обучение"), ("Recorder", "запись экрана диктофон"),
    ("Finance", "финансы деньги бюджет"), ("Viewer", "просмотр"), ("Science", "наука"), ("Clock", "часы таймер"),
];

pub fn words(p: &Pkg) -> impl Iterator<Item = &'static str> + '_ {
    WORDS.iter().filter(|w| p.cats.iter().any(|c| c == w.0)).map(|w| w.1)
}

/// Chosen by hand for some shelf.
pub fn known(id: &str) -> bool {
    let own = id
        .strip_prefix("pacman/")
        .and_then(|n| ALIKE.iter().find(|a| a.1 == n))
        .or_else(|| id.strip_prefix("nix/").and_then(|n| ALIKE_NIX.iter().find(|a| a.1 == n)))
        .map_or(id, |a| a.0);
    SHELVES.iter().any(|s| s.ids.contains(&own))
}

/// The shelves' programs as pacman calls them, where it has them: they are
/// surely the same, and the shelves are there without Flathub too.
#[rustfmt::skip]
pub const ALIKE: &[(&str, &str)] = &[
    ("com.valvesoftware.Steam", "steam"), ("net.lutris.Lutris", "lutris"), ("org.prismlauncher.PrismLauncher", "prismlauncher"),
    ("com.github.Matoking.protontricks", "protontricks"), ("com.moonlight_stream.Moonlight", "moonlight-qt"), ("dev.lizardbyte.app.Sunshine", "sunshine"),
    ("com.heroicgameslauncher.hgl", "heroic-games-launcher"), ("com.usebottles.bottles", "bottles"), ("com.vysp3r.ProtonPlus", "protonplus"),
    ("net.davidotek.pupgui2", "protonup-qt"), ("org.libretro.RetroArch", "retroarch"), ("org.DolphinEmu.dolphin-emu", "dolphin-emu"),
    ("net.pcsx2.PCSX2", "pcsx2"), ("org.ppsspp.PPSSPP", "ppsspp"), ("net.rpcs3.RPCS3", "rpcs3"), ("info.cemu.Cemu", "cemu"),
    ("org.mozilla.firefox", "firefox"), ("com.google.Chrome", "google-chrome"), ("org.chromium.Chromium", "chromium"), ("com.brave.Browser", "brave-bin"),
    ("com.vivaldi.Vivaldi", "vivaldi"), ("app.zen_browser.zen", "zen-browser-bin"), ("io.gitlab.librewolf-community", "librewolf"), ("com.opera.Opera", "opera"),
    ("org.torproject.torbrowser-launcher", "torbrowser-launcher"), ("org.kde.falkon", "falkon"), ("org.telegram.desktop", "telegram-desktop"),
    ("com.discordapp.Discord", "discord"), ("dev.vencord.Vesktop", "vesktop"), ("org.signal.Signal", "signal-desktop"), ("im.riot.Riot", "element-desktop"),
    ("org.mozilla.thunderbird", "thunderbird"), ("im.dino.Dino", "dino"), ("org.videolan.VLC", "vlc"), ("io.mpv.Mpv", "mpv"), ("com.spotify.Client", "spotify"),
    ("tv.kodi.Kodi", "kodi"), ("com.obsproject.Studio", "obs-studio"), ("org.kde.kdenlive", "kdenlive"), ("org.shotcut.Shotcut", "shotcut"),
    ("org.audacityteam.Audacity", "audacity"), ("fr.handbrake.ghb", "handbrake"), ("org.strawberrymusicplayer.strawberry", "strawberry"),
    ("com.github.wwmm.easyeffects", "easyeffects"), ("org.ardour.Ardour", "ardour"), ("org.gimp.GIMP", "gimp"), ("org.kde.krita", "krita"),
    ("org.inkscape.Inkscape", "inkscape"), ("org.blender.Blender", "blender"), ("com.github.PintaProject.Pinta", "pinta"), ("org.darktable.Darktable", "darktable"),
    ("com.rawtherapee.RawTherapee", "rawtherapee"), ("org.kde.digikam", "digikam"), ("org.freecad.FreeCAD", "freecad"), ("org.flameshot.Flameshot", "flameshot"),
    ("org.libreoffice.LibreOffice", "libreoffice-fresh"), ("md.obsidian.Obsidian", "obsidian"), ("org.kde.okular", "okular"), ("org.gnome.Evince", "evince"),
    ("com.calibre_ebook.calibre", "calibre"), ("com.github.johnfactotum.Foliate", "foliate"), ("net.ankiweb.Anki", "anki"), ("dev.zed.Zed", "zed"),
    ("org.godotengine.Godot", "godot"), ("io.dbeaver.DBeaverCommunity", "dbeaver"), ("io.qt.QtCreator", "qtcreator"), ("org.gnome.Builder", "gnome-builder"),
    ("io.podman_desktop.PodmanDesktop", "podman-desktop"), ("org.qbittorrent.qBittorrent", "qbittorrent"), ("com.transmissionbt.Transmission", "transmission-gtk"),
    ("com.bitwarden.desktop", "bitwarden"), ("org.keepassxc.KeePassXC", "keepassxc"), ("com.rustdesk.RustDesk", "rustdesk"), ("org.remmina.Remmina", "remmina"),
    ("com.nextcloud.desktopclient.nextcloud", "nextcloud-client"), ("org.filezillaproject.Filezilla", "filezilla"), ("com.protonvpn.www", "proton-vpn-gtk-app"),
    ("io.missioncenter.MissionCenter", "mission-center"), ("net.nokyan.Resources", "resources"), ("org.gnome.Boxes", "gnome-boxes"),
    ("org.virt_manager.virt-manager", "virt-manager"), ("org.kde.filelight", "filelight"), ("org.gnome.baobab", "baobab"), ("org.bleachbit.BleachBit", "bleachbit"),
    // Mostly the AUR's.
    ("com.visualstudio.code", "visual-studio-code-bin"), ("com.vscodium.codium", "vscodium-bin"), ("com.sublimehq.SublimeText", "sublime-text-4"),
    ("com.google.AndroidStudio", "android-studio"), ("com.getpostman.Postman", "postman-bin"), ("com.usebruno.Bruno", "bruno-bin"),
    ("com.rtosta.zapzap", "zapzap"), ("com.viber.Viber", "viber"), ("com.slack.Slack", "slack-desktop"), ("us.zoom.Zoom", "zoom"), ("org.ferdium.Ferdium", "ferdium-bin"),
    ("com.stremio.Stremio", "stremio"), ("org.jellyfin.JellyfinDesktop", "jellyfin-desktop"), ("io.freetubeapp.FreeTube", "freetube-bin"),
    ("org.nickvision.tubeconverter", "parabolic"), ("org.upscayl.Upscayl", "upscayl-bin"), ("org.onlyoffice.desktopeditors", "onlyoffice-bin"),
    ("com.wps.Office", "wps-office"), ("com.logseq.Logseq", "logseq-desktop-bin"), ("net.cozic.joplin_desktop", "joplin-desktop"),
    ("com.anydesk.Anydesk", "anydesk-bin"), ("com.dropbox.Client", "dropbox"), ("org.cryptomator.Cryptomator", "cryptomator"),
    ("it.mijorus.gearlever", "gearlever"), ("io.github.sharkwouter.Minigalaxy", "minigalaxy"), ("org.duckstation.DuckStation", "duckstation-qt-bin"),
    ("com.steamgriddb.steam-rom-manager", "steam-rom-manager-bin"), ("io.github.unknownskl.greenlight", "greenlight-bin"),
    ("org.gnome.DejaDup", "deja-dup"), ("org.freedesktop.Piper", "piper"), ("org.kde.ark", "ark"), ("org.localsend.localsend_app", "localsend"),
];

/// And as Nix does, where it could not be told by itself.
#[rustfmt::skip]
pub const ALIKE_NIX: &[(&str, &str)] = &[
    ("com.valvesoftware.Steam", "steam"), ("com.heroicgameslauncher.hgl", "heroic"), ("net.lutris.Lutris", "lutris"), ("com.usebottles.bottles", "bottles"),
    ("org.prismlauncher.PrismLauncher", "prismlauncher"), ("com.vysp3r.ProtonPlus", "protonplus"), ("net.davidotek.pupgui2", "protonup-qt"),
    ("com.github.Matoking.protontricks", "protontricks"), ("com.moonlight_stream.Moonlight", "moonlight-qt"), ("dev.lizardbyte.app.Sunshine", "sunshine"),
    ("io.github.unknownskl.greenlight", "greenlight"), ("org.libretro.RetroArch", "retroarch"), ("org.DolphinEmu.dolphin-emu", "dolphin-emu"),
    ("org.mozilla.firefox", "firefox"), ("com.google.Chrome", "google-chrome"), ("org.chromium.Chromium", "chromium"), ("com.brave.Browser", "brave"),
    ("com.vivaldi.Vivaldi", "vivaldi"), ("io.gitlab.librewolf-community", "librewolf"), ("org.torproject.torbrowser-launcher", "tor-browser"),
    ("org.telegram.desktop", "telegram-desktop"), ("com.discordapp.Discord", "discord"), ("dev.vencord.Vesktop", "vesktop"), ("org.signal.Signal", "signal-desktop"),
    ("im.riot.Riot", "element-desktop"), ("com.slack.Slack", "slack"), ("us.zoom.Zoom", "zoom-us"), ("org.videolan.VLC", "vlc"), ("io.mpv.Mpv", "mpv"),
    ("com.spotify.Client", "spotify"), ("tv.kodi.Kodi", "kodi"), ("com.obsproject.Studio", "obs-studio"), ("org.kde.kdenlive", "kdePackages.kdenlive"),
    ("fr.handbrake.ghb", "handbrake"), ("org.nickvision.tubeconverter", "parabolic"), ("org.gimp.GIMP", "gimp"), ("org.kde.krita", "krita"),
    ("org.blender.Blender", "blender"), ("org.libreoffice.LibreOffice", "libreoffice"), ("org.onlyoffice.desktopeditors", "onlyoffice-desktopeditors"),
    ("com.wps.Office", "wpsoffice"), ("org.kde.okular", "kdePackages.okular"), ("com.visualstudio.code", "vscode"), ("com.vscodium.codium", "vscodium"),
    ("dev.zed.Zed", "zed-editor"), ("com.sublimehq.SublimeText", "sublime4"), ("com.jetbrains.PyCharm-Community", "pycharm-oss"),
    ("com.jetbrains.IntelliJ-IDEA-Community", "intellij-idea-oss"), ("io.dbeaver.DBeaverCommunity", "dbeaver-bin"), ("com.getpostman.Postman", "postman"),
    ("com.usebruno.Bruno", "bruno"), ("com.transmissionbt.Transmission", "transmission_4-gtk"), ("com.bitwarden.desktop", "bitwarden-desktop"),
    ("com.nextcloud.desktopclient.nextcloud", "nextcloud-client"), ("com.protonvpn.www", "proton-vpn"), ("org.localsend.localsend_app", "localsend"),
    ("com.anydesk.Anydesk", "anydesk"), ("com.dropbox.Client", "dropbox"), ("com.rustdesk.RustDesk", "rustdesk"), ("org.kde.filelight", "kdePackages.filelight"),
    ("org.kde.ark", "kdePackages.ark"), ("org.kde.falkon", "kdePackages.falkon"), ("org.gnome.DejaDup", "deja-dup"), ("org.virt_manager.virt-manager", "virt-manager"),
    ("io.missioncenter.MissionCenter", "mission-center"), ("org.qbittorrent.qBittorrent", "qbittorrent"), ("org.keepassxc.KeePassXC", "keepassxc"),
    ("io.itch.itch", "itch"), ("io.github.sharkwouter.Minigalaxy", "minigalaxy"), ("com.steamgriddb.steam-rom-manager", "steam-rom-manager"),
    ("im.dino.Dino", "dino"), ("org.jellyfin.JellyfinDesktop", "jellyfin-desktop"), ("org.strawberrymusicplayer.strawberry", "strawberry"),
    ("org.upscayl.Upscayl", "upscayl"), ("com.logseq.Logseq", "logseq"), ("org.gnome.Evince", "evince"), ("org.godotengine.Godot", "godot"),
    ("io.podman_desktop.PodmanDesktop", "podman-desktop"), ("io.qt.QtCreator", "qtcreator"), ("org.gnome.Builder", "gnome-builder"),
    ("org.remmina.Remmina", "remmina"), ("it.mijorus.gearlever", "gearlever"), ("net.nokyan.Resources", "resources"), ("org.gnome.Boxes", "gnome-boxes"),
    ("org.gnome.baobab", "baobab"), ("org.bleachbit.BleachBit", "bleachbit"),
];

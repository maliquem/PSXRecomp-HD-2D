//! Interface text in English and Portuguese. The launcher follows the system
//! language until the player picks one in Settings > Launcher.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lang {
    En,
    Pt,
}

impl Lang {
    pub fn from_system() -> Self {
        match sys_locale::get_locale() {
            Some(l) if l.to_ascii_lowercase().starts_with("pt") => Lang::Pt,
            _ => Lang::En,
        }
    }

    pub fn text(self) -> &'static Text {
        match self {
            Lang::En => &EN,
            Lang::Pt => &PT,
        }
    }
}

pub struct Text {
    pub play: &'static str,
    pub install: &'static str,
    pub settings: &'static str,
    pub controls: &'static str,
    pub launcher_art: &'static str,
    pub manual: &'static str,
    pub update: &'static str,
    pub quit: &'static str,
    pub hint_select: &'static str,
    pub hint_confirm: &'static str,
    pub hint_back: &'static str,
    pub hint_tabs: &'static str,
    pub hint_change: &'static str,
    pub not_in_prototype: &'static str,
    pub tab_video: &'static str,
    pub tab_game: &'static str,
    pub tab_launcher: &'static str,
    pub window_mode: &'static str,
    pub windowed: &'static str,
    pub borderless: &'static str,
    pub fullscreen: &'static str,
    pub resolution: &'static str,
    pub aspect: &'static str,
    pub vsync: &'static str,
    pub on: &'static str,
    pub off: &'static str,
    pub widescreen_hack: &'static str,
    pub widescreen_why: &'static str,
    pub launcher_language: &'static str,
    pub system: &'static str,
    pub game_text: &'static str,
}

pub static EN: Text = Text {
    play: "Play",
    install: "Install",
    settings: "Settings",
    controls: "Controls",
    launcher_art: "Launcher art",
    manual: "Manual",
    update: "Update",
    quit: "Quit",
    hint_select: "Select",
    hint_confirm: "Confirm",
    hint_back: "Back",
    hint_tabs: "Tabs",
    hint_change: "Change",
    not_in_prototype: "Not in the prototype yet",
    tab_video: "Video",
    tab_game: "Game",
    tab_launcher: "Launcher",
    window_mode: "Window mode",
    windowed: "Windowed",
    borderless: "Borderless",
    fullscreen: "Fullscreen",
    resolution: "Internal resolution",
    aspect: "Aspect ratio",
    vsync: "V-Sync",
    on: "On",
    off: "Off",
    widescreen_hack: "Widescreen hack",
    widescreen_why: "Needs 16:9",
    launcher_language: "Launcher language",
    system: "System",
    game_text: "Game text",
};

pub static PT: Text = Text {
    play: "Jogar",
    install: "Instalar",
    settings: "Configurações",
    controls: "Controles",
    launcher_art: "Arte do launcher",
    manual: "Manual",
    update: "Atualizar",
    quit: "Sair",
    hint_select: "Escolher",
    hint_confirm: "Confirmar",
    hint_back: "Voltar",
    hint_tabs: "Abas",
    hint_change: "Mudar",
    not_in_prototype: "Ainda não está no protótipo",
    tab_video: "Vídeo",
    tab_game: "Jogo",
    tab_launcher: "Launcher",
    window_mode: "Modo da janela",
    windowed: "Janela",
    borderless: "Sem borda",
    fullscreen: "Tela cheia",
    resolution: "Resolução interna",
    aspect: "Proporção",
    vsync: "V-Sync",
    on: "Ligado",
    off: "Desligado",
    widescreen_hack: "Widescreen",
    widescreen_why: "Precisa de 16:9",
    launcher_language: "Idioma do launcher",
    system: "Sistema",
    game_text: "Texto do jogo",
};

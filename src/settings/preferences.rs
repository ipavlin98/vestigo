use super::{ActionSpec, CommandSpec, Settings};
use crate::search::Filter;
use std::sync::OnceLock;

macro_rules! preferences {
    ($($preference:ident => $($field:ident).+),* $(,)?) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub(crate) enum Preference {
            $($preference),*
        }

        impl Settings {
            pub(crate) fn is_default(&self, preference: Preference) -> bool {
                let defaults = defaults();
                match preference {
                    $(Preference::$preference => self.$($field).+ == defaults.$($field).+),*
                }
            }

            pub(crate) fn restore(&mut self, preference: Preference) {
                let defaults = defaults();
                match preference {
                    $(Preference::$preference => self.$($field).+ = defaults.$($field).+.clone()),*
                }
            }
        }
    };
}

preferences! {
    Language => language,
    Zoom => zoom,
    Tray => tray,
    CheckUpdates => check_updates,
    Opening => opening,
    Recent => recent,
    IdleStatus => idle_status,
    HideExtensions => hide_shortcut_extensions,
    SmallIcons => replace_small_icons,
    WebSuggestions => web_suggestions,
    SuggestHistory => suggestions.history,
    SuggestWindows => suggestions.windows_recent,
    SuggestDownloads => suggestions.downloads,
    SuggestDesktop => suggestions.desktop,
    ExcludedTypes => suggestions.excluded_types,
    OpenDialogs => suggestions.open_dialogs,
    DoubleCtrl => triggers.double_ctrl,
    Explorer => triggers.explorer,
    Desktop => triggers.desktop,
    Dialogs => triggers.dialogs,
    SearchHotkey => hotkeys.search,
    WindowHotkey => hotkeys.window,
    MenuHotkey => hotkeys.menu,
    Repeat => hotkeys.repeat,
    Fullscreen => hotkeys.fullscreen,
    PathCrumbs => path_crumbs,
    DisabledApps => disabled_apps,
    OpenerPath => opener.path,
    OpenerArguments => opener.arguments,
    Api => api.enabled,
    ApiPort => api.port,
    HiddenLow => index.hidden_low,
    WindowsUsage => index.windows_usage,
    FolderSizes => index.folder_sizes,
    Rewalk => index.rewalk,
    DoubleClick => menu.double_click,
    MiddleClick => menu.middle_click,
}

fn defaults() -> &'static Settings {
    static DEFAULTS: OnceLock<Settings> = OnceLock::new();
    DEFAULTS.get_or_init(Settings::default)
}

pub(crate) trait Shipped: Clone + PartialEq + 'static {
    fn shipped(&self) -> Option<Self>;

    fn altered(&self) -> bool {
        self.shipped().is_some_and(|shipped| shipped != *self)
    }

    fn restore(&mut self) {
        if let Some(shipped) = self.shipped() {
            *self = shipped;
        }
    }
}

impl Shipped for Filter {
    fn shipped(&self) -> Option<Self> {
        self.builtin.map(Self::builtin)
    }
}

impl Shipped for ActionSpec {
    fn shipped(&self) -> Option<Self> {
        self.builtin.map(|builtin| builtin.action())
    }
}

impl Shipped for CommandSpec {
    fn shipped(&self) -> Option<Self> {
        self.builtin.map(Self::builtin)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Shortcut;

    #[test]
    fn restoring_one_setting_leaves_its_neighbours_alone() {
        let mut settings = Settings::default();
        settings.hotkeys.search = None;
        settings.hotkeys.window = Shortcut::parse("ctrl-shift-w");
        settings.api.port = 1234;
        settings.api.enabled = true;
        assert!(!settings.is_default(Preference::SearchHotkey) && !settings.is_default(Preference::ApiPort));
        settings.restore(Preference::SearchHotkey);
        settings.restore(Preference::ApiPort);
        assert_eq!(settings.hotkeys.search, Shortcut::parse("alt-space"));
        assert_eq!(settings.hotkeys.window, Shortcut::parse("ctrl-shift-w"));
        assert_eq!((settings.api.enabled, settings.api.port), (true, 38431));
        assert!(settings.is_default(Preference::ApiPort) && !settings.is_default(Preference::Api));
    }

    #[test]
    fn only_a_built_in_item_goes_back_to_how_it_came() {
        let mut settings = Settings::default();
        let command = &mut settings.commands[0];
        command.keyword = "other".into();
        command.enabled = !command.enabled;
        assert!(command.altered());
        command.restore();
        assert_eq!(settings.commands, Settings::default().commands);
        let mut own = Filter { name: "Mine".into(), keyword: "m".into(), ..Filter::default() };
        assert!(!own.altered());
        own.restore();
        assert_eq!(own.keyword, "m");
    }
}

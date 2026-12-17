use gpui::{App, Global, WindowAppearance};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Appearance {
    #[default]
    Automatic,
    Light,
    Dark,
}

impl Appearance {
    pub const ALL: [Appearance; 3] = [Appearance::Automatic, Appearance::Light, Appearance::Dark];

    pub fn name(self) -> &'static str {
        match self {
            Appearance::Automatic => "automatic",
            Appearance::Light => "light",
            Appearance::Dark => "dark",
        }
    }

    pub fn named(name: &str) -> Option<Appearance> {
        Appearance::ALL.into_iter().find(|each| each.name() == name)
    }

    pub fn is_dark(self, system: WindowAppearance) -> bool {
        match self {
            Self::Automatic => matches!(
                system,
                WindowAppearance::Dark | WindowAppearance::VibrantDark
            ),
            Self::Light => false,
            Self::Dark => true,
        }
    }
}

#[derive(Clone, Copy, Default)]
pub struct AppAppearance(pub Appearance);

impl Global for AppAppearance {}

pub fn app_appearance(cx: &App) -> Appearance {
    cx.try_global::<AppAppearance>()
        .map_or(Appearance::Automatic, |chosen| chosen.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_system_follows_the_desktop() {
        for (system, dark) in [
            (WindowAppearance::Light, false),
            (WindowAppearance::VibrantLight, false),
            (WindowAppearance::Dark, true),
            (WindowAppearance::VibrantDark, true),
        ] {
            assert_eq!(Appearance::Automatic.is_dark(system), dark);
            assert!(!Appearance::Light.is_dark(system));
            assert!(Appearance::Dark.is_dark(system));
        }
    }

    #[gpui::test]
    fn a_live_preference_can_return_to_system(cx: &mut gpui::TestAppContext) {
        cx.update(|cx| {
            assert_eq!(app_appearance(cx), Appearance::Automatic);
            for mode in [Appearance::Dark, Appearance::Light, Appearance::Automatic] {
                cx.set_global(AppAppearance(mode));
                assert_eq!(app_appearance(cx), mode);
                assert_eq!(Appearance::named(mode.name()), Some(mode));
            }
        });
    }
}

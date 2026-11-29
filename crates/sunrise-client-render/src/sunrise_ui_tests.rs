use super::*;
use crate::settings_shell::Shell;

const SIZE: (f32, f32) = (854.0, 480.0);

struct ExtraPage;

impl added::Page for ExtraPage {
    fn id(&self) -> &'static str {
        "test.extra"
    }
    fn title(&self) -> &'static str {
        "test.extra.title"
    }
    fn place(&self) -> added::Place {
        added::Place::SunriseSettings
    }
    fn rows(&self, _: &mut Vec<added::Row>) {}
    fn act(&self, _: usize, _: added::Act) {}
}

static EXTRA_PAGES: [&dyn added::Page; 1] = [&ExtraPage];

#[test]
fn sunrise_settings_keeps_shaders_pack_options_gameplay_and_tools() {
    let s = Settings::default();
    let ids: Vec<Tab> = SunriseScreen::default()
        .sheets(&s)
        .iter()
        .map(|sheet| sheet.id)
        .collect();
    assert_eq!(
        ids,
        [Tab::Shaders, Tab::PackOptions, Tab::Gameplay, Tab::Tools]
    );
}

#[test]
fn a_page_of_one_group_shows_no_group_name() {
    let s = Settings::default();
    let mut shell = Shell::<SunriseScreen>::default();
    crate::options_ui::TEST_PAGES.set(Some(&EXTRA_PAGES));
    for tab in [Tab::PackOptions, Tab::Tools, Tab::Extras] {
        shell.show(tab);
        let (lines, _) = shell.lines_at(&s, SIZE);
        assert_eq!(lines[0].group.map(|g| g.0), Some(""), "{tab:?}");
        assert_eq!(lines[0].h(), 0.0, "{tab:?}");
        assert_eq!((lines[1].y, lines[1].setting.is_some()), (0.0, true));
    }
    assert_eq!(
        shell.listed(&s, SIZE)[0].1,
        SunriseRow::Open(Page::Added(0))
    );
    shell.show(Tab::Shaders);
    let (lines, _) = shell.lines_at(&s, SIZE);
    assert_eq!(lines[0].group.map(|g| g.0), Some(shader_ui::INSTALLED));
    assert!(lines[1].y > 0.0);
}

#[test]
fn tools_open_the_ai_agent_page_with_no_ai_on_too() {
    let mut s = Settings::default();
    for no_ai in [false, true] {
        s.extras.no_ai = no_ai;
        let mut shell = Shell::<SunriseScreen>::default();
        shell.show(Tab::Tools);
        let rows: Vec<SunriseRow> = shell
            .listed(&s, SIZE)
            .into_iter()
            .map(|(_, row)| row)
            .collect();
        assert_eq!(rows, [SunriseRow::Open(Page::Agent)]);
    }
}

#[test]
fn shadow_cache_toggle_and_undo_on_shaders_tab() {
    let mut s = Settings::default();
    let before = s.clone();
    let mut screen = SunriseScreen::default();
    let initial = s.sunrise.shadow_cache;
    let out = screen.press(&mut s, SunriseRow::ShadowCache, false);
    assert_eq!(out, vec![Output::Event(crate::options_ui::Event::Changed)]);
    assert_eq!(s.sunrise.shadow_cache, !initial);
    assert_eq!(screen.differs(&s, &before), Some(true));
    let undone = screen.undo(&mut s, &before);
    assert!(undone.contains(&Output::Event(crate::options_ui::Event::Changed)));
    assert_eq!(s.sunrise.shadow_cache, initial);
    assert_eq!(screen.differs(&s, &before), Some(false));
}

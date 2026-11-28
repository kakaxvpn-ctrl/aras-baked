use aras_demo::app::{App, Conn, Tab};
use liquid_rust::Vec2;

fn settle(a: &mut App) { while a.update(1.0 / 120.0) {} }
fn run(a: &mut App, secs: f32) { for _ in 0..(secs * 60.0) as u32 { a.update(1.0 / 60.0); } }
fn p(x: f32, y: f32) -> Vec2 { Vec2::new(x, y) }

#[test]
fn rests_after_launch_so_the_host_can_stop_rendering() {
    let mut a = App::new(false);
    settle(&mut a);
    assert!(!a.update(1.0 / 60.0));
}

#[test]
fn connect_button_runs_the_fake_handshake_and_back() {
    let mut a = App::new(false);
    settle(&mut a);
    assert_eq!(a.conn, Conn::Off);
    assert!(a.tap(p(201.0, 745.0)));
    assert!(matches!(a.conn, Conn::Connecting(_)));
    run(&mut a, 2.2);
    assert!(matches!(a.conn, Conn::On(_)));
    a.tap(p(201.0, 745.0));
    assert_eq!(a.conn, Conn::Off);
}

#[test]
fn menu_opens_from_the_more_button_and_any_tap_closes_it() {
    let mut a = App::new(false);
    settle(&mut a);
    a.tap(p(364.0, 89.0));
    assert!(a.menu_open());
    settle(&mut a);
    a.tap(p(200.0, 500.0));
    assert!(!a.menu_open());
}

#[test]
fn tab_bar_is_ltr_first_tab_on_the_left() {
    let mut a = App::new(false);
    settle(&mut a);
    a.tap(p(340.0, 820.0)); // far right = last tab
    assert_eq!(a.tab, Tab::Settings);
    a.tap(p(60.0, 820.0)); // far left = first tab
    assert_eq!(a.tab, Tab::Connect);
}

#[test]
fn servers_scroll_is_clamped_and_rows_select() {
    let mut a = App::new(false);
    a.select_tab(Tab::Servers);
    settle(&mut a);
    a.set_scroll(99999.0);
    assert!(a.scroll > 0.0 && a.scroll < 2000.0);
    a.set_scroll(0.0);
    a.tap(p(200.0, 128.0 + 28.0 + 64.0 + 20.0)); // second row of "پیشنهادی"
    assert_eq!(a.selected, 1);
}

#[test]
fn settings_toggles_flow_into_the_glass_appearance() {
    let mut a = App::new(false);
    a.select_tab(Tab::Settings);
    settle(&mut a);
    a.tap(p(200.0, 128.0 + 28.0 + 52.0 + 30.0)); // reduce transparency
    assert!(a.scene.appearance.reduce_transparency);
    a.tap(p(200.0, 128.0 + 28.0 + 26.0)); // dark mode
    assert!(a.dark && a.scene.appearance.dark);
}

#[test]
fn row_hits_cover_every_list_action_for_the_player() {
    use aras_demo::app::Act;
    let acts = |tab| {
        let mut a = App::new(true);
        a.select_tab(tab);
        a.row_hits().into_iter().map(|r| r.0).collect::<Vec<_>>()
    };
    assert_eq!((0..12).map(Act::Select).collect::<Vec<_>>(), acts(Tab::Servers));
    assert_eq!((0..4).map(Act::Tool).collect::<Vec<_>>(), acts(Tab::Tools));
    let s = acts(Tab::Settings);
    for want in [Act::Dark, Act::ReduceTransparency, Act::ReduceMotion] {
        assert!(s.contains(&want), "{want:?} missing from the Settings rows");
    }
    assert_eq!("select:3", Act::Select(3).name());
}

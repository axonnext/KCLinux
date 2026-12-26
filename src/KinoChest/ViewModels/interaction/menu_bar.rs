//! The menu bar worked with the mouse and with the keyboard.
use super::{keyboard::Keyboard, *};
use crate::MainWindow::bindings::{
    AboutData, CoversData, ImdbData, MenuLine, ScanData, ShelfCover, ShelfRow,
};
use slint::platform::{Key, PointerEventButton, WindowEvent};

const LIBRARY: [&str; 8] = [
    "Add Library…",
    "Rescan",
    "Find Matches and Ratings…",
    "Find Unmatched…",
    "Fix Unsorted…",
    "Find Missing Episode Ratings…",
    "Export Catalogue…",
    "Import Catalogue…",
];
const HELP: [&str; 2] = ["KinoChest Help", "About KinoChest"];

type Log = Rc<RefCell<Vec<&'static str>>>;

/// The window with an open library, and a list of the commands that it is asked for.
fn window() -> (Keyboard, Log) {
    let keyboard = Keyboard::new();
    let ui = &keyboard.ui;
    let log = Log::default();
    macro_rules! note {
        ($($data:expr, $callback:ident, $name:literal;)*) => {$({
            let log = log.clone();
            $data.$callback(move || log.borrow_mut().push($name));
        })*};
    }
    note! {
        ui.global::<LibraryData>(), on_add, "add";
        ui.global::<ScanData>(), on_rescan, "rescan";
        ui.global::<ImdbData>(), on_find_matches_and_ratings, "both";
        ui.global::<ImdbData>(), on_find_matches, "matches";
        ui.global::<ImdbData>(), on_fix_unsorted, "unsorted";
        ui.global::<ImdbData>(), on_find_missing_ratings, "episodes";
        ui.global::<ImdbData>(), on_cancel, "cancel";
        ui.global::<LibraryData>(), on_export_catalogue, "export";
        ui.global::<LibraryData>(), on_import_catalogue, "import";
        ui, on_open_help, "help";
    }
    (keyboard, log)
}

fn lines(model: &ModelRc<MenuLine>) -> Vec<(String, bool)> {
    let line = |line: MenuLine| (line.title.to_string(), line.enabled);
    model.iter().map(line).collect()
}

/// A line of the open menu. Rescan is also the name of a button in the window.
fn menu_line(ui: &MainWindow, label: &str) -> Option<LogicalRect> {
    fn last(item: ItemRc, label: &str) -> Option<ItemRc> {
        std::iter::successors(item.last_child(), ItemRc::previous_sibling)
            .find_map(|child| last(child, label))
            .or_else(|| {
                let name = item.accessible_string_property(AccessibleStringProperty::Label);
                name.is_some_and(|name| name == label).then_some(item)
            })
    }
    let window = ItemRc::new_root(WindowInner::from_pub(ui.window()).component());
    let item = last(window, label).filter(ItemRc::is_visible)?;
    let mut place = item.geometry();
    place.origin = item.map_to_window(place.origin);
    let button = place_of(ui, label);
    // The button is what is found when no menu is open.
    (label != LIBRARY[1] || place != button).then_some(place)
}

impl Keyboard {
    fn shows(&self, line: &str) -> bool {
        menu_line(&self.ui, line).is_some()
    }

    fn middle(&self, label: &str) -> (f32, f32) {
        let place = menu_line(&self.ui, label).unwrap_or_else(|| place_of(&self.ui, label));
        (place.center().x, place.center().y)
    }

    fn click_on(&self, label: &str) {
        let (x, y) = self.middle(label);
        self.click(x, y);
    }

    fn mouse(&self, event: impl Fn(slint::LogicalPosition) -> WindowEvent, (x, y): (f32, f32)) {
        let position = slint::LogicalPosition::new(x, y);
        self.ui.window().dispatch_event(event(position));
        self.draw();
    }

    fn point(&self, at: (f32, f32)) {
        self.mouse(|position| WindowEvent::PointerMoved { position }, at);
    }
}

fn down(position: slint::LogicalPosition) -> WindowEvent {
    let button = PointerEventButton::Left;
    WindowEvent::PointerPressed { position, button }
}

fn up(position: slint::LogicalPosition) -> WindowEvent {
    let button = PointerEventButton::Left;
    WindowEvent::PointerReleased { position, button }
}

#[test]
fn the_bar_has_two_menus_and_settings_between_them() {
    let (keyboard, _) = window();
    let ui = &keyboard.ui;
    let [library, settings, help] = ["Library", "Settings", "Help"].map(|e| place_of(ui, e));
    assert!(library.max_x() <= settings.min_x() && settings.max_x() <= help.min_x());
    ui.global::<LibraryData>().set_opened(false);
    let menu = lines(&ui.get_library_menu());
    // Without a library there is nothing to do but add one.
    assert_eq!(menu, LIBRARY.map(|line| (line.into(), line == LIBRARY[0])));
    let groups: Vec<_> = ui
        .get_library_menu()
        .iter()
        .map(|l| l.starts_group)
        .collect();
    assert_eq!(
        groups,
        [true, false, true, false, false, false, true, false]
    );
    assert_eq!(lines(&ui.get_help_menu()), HELP.map(|l| (l.into(), true)));
    // The lines are only there while their menu is open, below the entry that opened it.
    assert!(!keyboard.shows(LIBRARY[0]));
    keyboard.click_on("Library");
    assert!(LIBRARY.iter().all(|line| keyboard.shows(line)));
    assert_eq!(place_of(ui, "Library"), library);
    let first = menu_line(ui, LIBRARY[0]).unwrap();
    assert!(first.min_y() > library.max_y() && first.min_y() < library.max_y() + 12.);
    keyboard.click_on("Library");
    assert!(!keyboard.shows(LIBRARY[0]));
    ui.hide().unwrap();
}

#[test]
fn a_click_on_a_line_runs_its_command_once_and_closes_the_menu() {
    let (keyboard, log) = window();
    let ui = &keyboard.ui;
    let (scan, imdb) = (ui.global::<ScanData>(), ui.global::<ImdbData>());
    for line in LIBRARY {
        keyboard.click_on("Library");
        keyboard.click_on(line);
        assert!(!keyboard.shows(line), "{line}");
    }
    keyboard.click_on("Help");
    keyboard.click_on(HELP[0]);
    assert_eq!(
        log.take(),
        [
            "add", "rescan", "both", "matches", "unsorted", "episodes", "export", "import", "help"
        ]
    );
    // The menu was open when a scan and a search began.
    keyboard.click_on("Library");
    scan.set_running(true);
    keyboard.click_on(LIBRARY[0]);
    keyboard.click_on(LIBRARY[1]);
    assert!(log.borrow().is_empty() && keyboard.shows(LIBRARY[0]));
    imdb.set_combined_active(true);
    keyboard.draw();
    keyboard.click_on("Cancel IMDb Search");
    assert_eq!(log.take(), ["cancel"]);

    // Settings opens with one click, and closes a menu that was open.
    let settings = ui.global::<SettingsData>();
    keyboard.click_on("Library");
    keyboard.click_on("Settings");
    assert!(settings.get_shown());
    assert!(!keyboard.shows(LIBRARY[0]));
    assert_eq!(settings.get_session(), 1);
    // About opens over it. The library stays out of reach behind both.
    keyboard.click_on("Help");
    keyboard.click_on(HELP[1]);
    assert!(ui.global::<AboutData>().get_shown());
    assert!(
        lines(&ui.get_help_menu())
            .iter()
            .all(|(_, enabled)| !enabled)
    );
    assert!(
        lines(&ui.get_library_menu())
            .iter()
            .all(|(_, enabled)| !enabled)
    );
    keyboard.click_on("Settings");
    assert_eq!(settings.get_session(), 1);
    assert!(log.borrow().is_empty());
    ui.hide().unwrap();
}

#[test]
fn the_keyboard_reaches_every_entry_of_the_bar() {
    let (keyboard, log) = window();
    let ui = &keyboard.ui;
    keyboard.press(Key::F10);
    assert!(keyboard.shows(LIBRARY[0]));
    // The first line is chosen at once. The arrow keys start over at either end.
    keyboard.press(Key::DownArrow);
    keyboard.press(Key::Return);
    assert_eq!(log.take(), ["rescan"]);
    keyboard.press(Key::F10);
    keyboard.press(Key::UpArrow);
    keyboard.press(" ");
    assert_eq!(log.take(), ["import"]);
    keyboard.press(Key::F10);
    keyboard.press(Key::End);
    keyboard.press(Key::DownArrow);
    keyboard.press(Key::Return);
    assert_eq!(log.take(), ["add"]);

    // Lines that cannot be chosen are passed over. Only the search can be stopped now.
    let (scan, imdb) = (ui.global::<ScanData>(), ui.global::<ImdbData>());
    scan.set_running(true);
    imdb.set_combined_active(true);
    keyboard.press(Key::F10);
    keyboard.press(Key::DownArrow);
    keyboard.press(Key::Return);
    assert_eq!(log.take(), ["cancel"]);
    scan.set_running(false);
    imdb.set_combined_active(false);

    // To the right are Settings, which has no menu, and Help. After it comes Library again.
    keyboard.press(Key::F10);
    keyboard.press(Key::RightArrow);
    assert!(!keyboard.shows(LIBRARY[0]) && !keyboard.shows(HELP[0]));
    assert!(!ui.global::<SettingsData>().get_shown());
    keyboard.press(Key::RightArrow);
    assert!(keyboard.shows(HELP[0]));
    keyboard.press(Key::RightArrow);
    assert!(keyboard.shows(LIBRARY[0]));
    keyboard.press(Key::LeftArrow);
    keyboard.press(Key::Return);
    assert_eq!(log.take(), ["help"]);
    keyboard.press(Key::F10);
    keyboard.press(Key::RightArrow);
    keyboard.press(Key::Return);
    assert!(ui.global::<SettingsData>().get_shown());
    assert!(log.borrow().is_empty());
    ui.hide().unwrap();
}

#[test]
fn closing_a_menu_gives_the_keys_back_and_chooses_nothing() {
    let (keyboard, log) = window();
    let ui = &keyboard.ui;
    let browse = ui.global::<BrowseData>();
    keyboard.click(321., 75.);
    keyboard.press("a");
    assert_eq!(browse.get_query(), "a");
    for close in [Key::Escape, Key::F10] {
        keyboard.press(Key::F10);
        assert!(keyboard.shows(LIBRARY[0]));
        // The field stays as it is while the menu has the keys.
        keyboard.press("b");
        keyboard.press(Key::Backspace);
        keyboard.press(close);
        assert!(!keyboard.shows(LIBRARY[0]));
        assert_eq!(browse.get_query(), "a");
        keyboard.press("c");
        assert_eq!(browse.get_query(), "ac");
        keyboard.press(Key::Backspace);
    }
    // A click beside the menu only closes it.
    keyboard.click_on("Library");
    let (x, y) = keyboard.middle("Surprise Me");
    keyboard.click(x, y);
    assert!(!keyboard.shows(LIBRARY[0]));
    keyboard.press("d");
    assert_eq!(browse.get_query(), "ad");
    assert!(log.borrow().is_empty());

    // In a dialog the keys go back to the field that had them.
    let settings = ui.global::<SettingsData>();
    keyboard.click_on("Settings");
    // The first field after the tabs.
    for _ in 0..6 {
        if settings.get_pending_api_key().is_empty() {
            keyboard.press(Key::Tab);
            keyboard.press("k");
        }
    }
    assert_eq!(settings.get_pending_api_key(), "k");
    keyboard.press(Key::F10);
    assert!(keyboard.shows(LIBRARY[0]));
    keyboard.press(Key::Escape);
    assert!(settings.get_shown() && !keyboard.shows(LIBRARY[0]));
    keyboard.press("l");
    assert_eq!(settings.get_pending_api_key(), "kl");
    ui.hide().unwrap();
}

#[test]
fn the_mouse_goes_from_menu_to_menu_and_can_be_held_down() {
    let (keyboard, log) = window();
    let ui = &keyboard.ui;
    let [library, settings, help] = ["Library", "Settings", "Help"].map(|e| keyboard.middle(e));
    // Nothing opens before a click.
    keyboard.point(help);
    keyboard.point(library);
    assert!(!keyboard.shows(LIBRARY[0]) && !keyboard.shows(HELP[0]));
    keyboard.click(library.0, library.1);
    keyboard.point(settings);
    assert!(!keyboard.shows(LIBRARY[0]) && !ui.global::<SettingsData>().get_shown());
    keyboard.point(help);
    assert!(keyboard.shows(HELP[0]));
    keyboard.point(library);
    assert!(keyboard.shows(LIBRARY[0]) && !keyboard.shows(HELP[0]));

    // The line under the mouse is the one that Enter chooses.
    let rescan = keyboard.middle(LIBRARY[1]);
    keyboard.point(rescan);
    keyboard.press(Key::Return);
    assert_eq!(log.take(), ["rescan"]);

    // Press on the bar, go to a line and let go there.
    keyboard.point(help);
    keyboard.mouse(down, help);
    keyboard.point(library);
    let export = keyboard.middle(LIBRARY[6]);
    keyboard.point(export);
    keyboard.mouse(up, export);
    assert_eq!(log.take(), ["export"]);
    assert!(!keyboard.shows(LIBRARY[0]));

    // The rule between two groups is not a line.
    keyboard.click(library.0, library.1);
    let (x, _) = rescan;
    let rule = menu_line(ui, LIBRARY[1]).unwrap().max_y() + 4.;
    keyboard.click(x, rule);
    assert!(log.borrow().is_empty() && keyboard.shows(LIBRARY[0]));
    ui.hide().unwrap();
}

#[test]
fn a_cover_opens_its_own_menu_with_the_menu_key_or_shift_f10() {
    let (keyboard, log) = window();
    let ui = &keyboard.ui;
    let browse = ui.global::<BrowseData>();
    browse.set_shelf_view(true);
    browse.set_total(1);
    ui.global::<CoversData>()
        .set_lines(ModelRc::new(VecModel::from(vec![ShelfRow {
            kind: 2,
            covers: ModelRc::new(VecModel::from(vec![ShelfCover {
                key: "film".into(),
                label: "A film".into(),
                ..Default::default()
            }])),
            ..Default::default()
        }])));
    keyboard.draw();
    keyboard.click_on("A film");
    // How many menus are open, and how many tooltips.
    let popups = || {
        let window = WindowInner::from_pub(ui.window());
        let open = window.active_popups();
        let tooltips = open
            .iter()
            .filter(|popup| matches!(popup.window_kind, WindowKind::ToolTip))
            .count();
        (open.len() - tooltips, tooltips)
    };
    let (x, y) = keyboard.middle("A film");
    let move_the_mouse = || [(x + 1., y), (x, y)].map(|place| keyboard.point(place));
    // Long enough for the tooltip of what is under the mouse.
    let rest = || {
        std::thread::sleep(std::time::Duration::from_millis(700));
        (0..3).for_each(|_| keyboard.draw());
    };
    let press_shift_f10 = || {
        let text = SharedString::from(Key::Shift);
        let window = ui.window();
        window.dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
        keyboard.press(Key::F10);
        window.dispatch_event(WindowEvent::KeyReleased { text });
    };
    for with_shift in [false, true] {
        for tooltip_shows in [false, true] {
            move_the_mouse();
            if tooltip_shows {
                rest();
                assert_eq!(popups(), (0, 1));
            }
            if with_shift {
                press_shift_f10();
            } else {
                keyboard.press(Key::Menu);
            }
            assert_eq!(popups(), (1, 0));
            // The tooltip stays away from the menu, so that Esc closes the menu.
            rest();
            assert_eq!(popups(), (1, 0));
            assert!(!keyboard.shows(LIBRARY[0]));
            keyboard.press(Key::Escape);
            assert_eq!(popups(), (0, 0));
        }
    }
    // The tooltip comes back with the mouse, and does not take F10 from the menu bar.
    move_the_mouse();
    rest();
    assert_eq!(popups(), (0, 1));
    keyboard.press(Key::F10);
    assert!(keyboard.shows(LIBRARY[0]));
    assert!(log.borrow().is_empty());
    ui.hide().unwrap();
}

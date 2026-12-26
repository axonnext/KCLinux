//! What the menu bar (see `menu_bar.slint`) leaves to Rust: where the lines of an open menu are, and
//! the key that opens it.

use super::bindings::{MainWindow, MenuLine, MenuLines};
use slint::private_unstable_api::re_exports::{
    Menu, MenuEntry, MenuVTable, MenuVTable_static, VRc, WindowInner, WindowKind, vtable,
};
use slint::{ComponentHandle, Keys, Model, ModelRc, SharedVector, Weak};

/// Keeps F10 working. Slint itself holds no more than a weak reference to it.
pub(crate) struct MenuKey {
    _shortcut: VRc<MenuVTable>,
}

/// F10 opens the menu bar, as in other programs, whatever has the keys.
pub(crate) fn arrange_menu_bar(ui: &MainWindow) -> MenuKey {
    let menus = ui.global::<MenuLines>();
    let (line_height, rule_height) = (menus.get_line_height(), menus.get_rule_height());
    menus.on_at(move |lines, height| index(line_at(&lines, height, line_height, rule_height)));
    menus.on_next(|lines, from, down| index(next_line(&lines, usize::try_from(from).ok(), down)));

    let shortcut = VRc::into_dyn(VRc::new(Shortcut { ui: ui.as_weak() }));
    WindowInner::from_pub(ui.window()).setup_menubar_shortcuts(shortcut.clone());
    MenuKey {
        _shortcut: shortcut,
    }
}

/// Slint only takes a key for the whole window from a menu. This one is never shown.
struct Shortcut {
    ui: Weak<MainWindow>,
}

impl Menu for Shortcut {
    fn sub_menu(&self, parent: Option<&MenuEntry>, entries: &mut SharedVector<MenuEntry>) {
        *entries = SharedVector::default();
        if parent.is_none() {
            entries.push(MenuEntry {
                id: "menu-bar".into(),
                enabled: true,
                shortcut: Keys::from_parts(["F10"]).unwrap_or_default(),
                ..MenuEntry::default()
            });
        }
    }

    fn activate(&self, _: &MenuEntry) {
        if let Some(ui) = self.ui.upgrade()
            // A list or a right-click menu that is open keeps the keys. A tooltip never has them.
            && WindowInner::from_pub(ui.window())
                .active_popups()
                .iter()
                .all(|popup| matches!(popup.window_kind, WindowKind::ToolTip))
        {
            ui.invoke_toggle_menu_bar();
        }
    }

    fn visible(&self) -> bool {
        true
    }
}

MenuVTable_static!(static SHORTCUT_VT for Shortcut);

fn index(line: Option<usize>) -> i32 {
    line.and_then(|line| i32::try_from(line).ok()).unwrap_or(-1)
}

fn line_at(
    lines: &ModelRc<MenuLine>,
    height: f32,
    line_height: f32,
    rule_height: f32,
) -> Option<usize> {
    let mut top = 0.;
    for (index, line) in lines.iter().enumerate() {
        if line.starts_group && index > 0 {
            top += rule_height;
        }
        if (top..top + line_height).contains(&height) {
            return line.enabled.then_some(index);
        }
        top += line_height;
    }
    None
}

fn next_line(lines: &ModelRc<MenuLine>, from: Option<usize>, down: bool) -> Option<usize> {
    let count = lines.row_count();
    let enabled = |index: &usize| lines.row_data(*index).is_some_and(|line| line.enabled);
    // Begin after the line that is chosen, or at the end that is nearest without one.
    let steps = 1..=count;
    if down {
        let before = from.unwrap_or(count.wrapping_sub(1));
        steps.map(|step| (before + step) % count).find(enabled)
    } else {
        let after = from.unwrap_or(0);
        steps
            .map(|step| (after + count - step) % count)
            .find(enabled)
    }
}

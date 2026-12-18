//! The macOS menu bar, hung on the menu model (`menu.rs`). It only shows and reports: a
//! chosen item is handed to `App::run_menu` on the next frame, and the keys shown beside
//! the items stay the keymap's to handle, so a field being typed in still gets `⌘A`.

use crate::menu::{APP, HELP, Menu, MenuItem};
use block2::RcBlock;
use eframe::egui;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{NSApplication, NSEvent, NSEventMask, NSEventModifierFlags, NSMenu, NSMenuItem};
use objc2_foundation::{NSObject, NSObjectProtocol, NSString};
use std::cell::RefCell;
use std::ptr::NonNull;

thread_local! {
    /// The tags of the items chosen since the last frame.
    static CHOSEN: RefCell<Vec<usize>> = const { RefCell::new(Vec::new()) };
    /// Presses of ⌘` in Moody's windows since the last frame, true for ⇧⌘`.
    static CYCLES: RefCell<Vec<bool>> = const { RefCell::new(Vec::new()) };
    /// Wakes the window, which sleeps while nothing happens in it.
    static WAKE: RefCell<Option<egui::Context>> = const { RefCell::new(None) };
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements, and `Target` has no Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "MoodyMenuTarget"]
    struct Target;

    impl Target {
        #[unsafe(method(chosen:))]
        fn chosen(&self, item: &NSMenuItem) {
            CHOSEN.with_borrow_mut(|chosen| chosen.push(item.tag() as usize));
            WAKE.with_borrow(|ctx| ctx.iter().for_each(egui::Context::request_repaint));
        }
    }

    unsafe impl NSObjectProtocol for Target {}
);

pub(crate) struct Bar {
    mtm: MainThreadMarker,
    target: Retained<Target>,
    /// Kept for as long as the bar: letting go of it would end the watch on the keys.
    _keys: Option<Retained<AnyObject>>,
    /// What the bar shows now.
    shown: Vec<Menu>,
    /// Our menus in the bar, after the application's own.
    tops: Vec<Retained<NSMenuItem>>,
    /// Our lines in the application's own menu, and the separator after them.
    own: Vec<Retained<NSMenuItem>>,
    /// Every item that runs something and its id; its place here is its tag.
    lines: Vec<(Retained<NSMenuItem>, &'static str)>,
}

impl Bar {
    /// None when this is not the main thread, where alone menus can be made.
    pub fn new(ctx: &egui::Context) -> Option<Self> {
        let mtm = MainThreadMarker::new()?;
        WAKE.set(Some(ctx.clone()));
        let target = Target::alloc(mtm).set_ivars(());
        // SAFETY: NSObject's `init` is all there is to initialise.
        let target: Retained<Target> = unsafe { msg_send![super(target), init] };
        Some(Self {
            mtm,
            target,
            _keys: watch_keys(mtm),
            shown: Vec::new(),
            tops: Vec::new(),
            own: Vec::new(),
            lines: Vec::new(),
        })
    }

    /// The ids of the items chosen since the last call.
    pub fn chosen(&mut self) -> Vec<&'static str> {
        let tags = CHOSEN.take();
        tags.into_iter().filter_map(|tag| self.lines.get(tag).map(|(_, id)| *id)).collect()
    }

    /// Makes the bar show `menus`. Only what applies changes often, so that is set on the
    /// items in place; anything else builds the menus anew.
    pub fn sync(&mut self, menus: Vec<Menu>) {
        if menus == self.shown {
            return;
        }
        if same_lines(&menus, &self.shown) {
            // `build` made the lines in this order, a submenu's where its line is.
            let enabled = menus.iter().flat_map(|menu| menu.lines()).filter_map(|item| match item {
                MenuItem::Action { enabled, .. } => Some(*enabled),
                _ => None,
            });
            for ((item, _), enabled) in self.lines.iter().zip(enabled) {
                item.setEnabled(enabled);
            }
        } else {
            self.build(&menus);
        }
        self.shown = menus;
    }

    fn build(&mut self, menus: &[Menu]) {
        let app = NSApplication::sharedApplication(self.mtm);
        let Some(bar) = app.mainMenu() else { return };
        for top in self.tops.drain(..) {
            bar.removeItem(&top);
        }
        // The application's own menu is the system's: only our lines in it are ours.
        let own = bar.itemAtIndex(0).and_then(|first| first.submenu());
        for line in self.own.drain(..) {
            own.iter().for_each(|own| own.removeItem(&line));
        }
        self.lines.clear();
        let none = NSString::new();
        for menu in menus {
            let title = NSString::from_str(menu.title);
            let sub = self.menu(menu.title, &menu.items);
            // Settings… and what else is the application's go under About, where the
            // system has them (A-14).
            if let (APP, Some(own)) = (menu.title, &own) {
                // An item can be in one menu only: out of the one just made, into the system's.
                let mut lines: Vec<Retained<NSMenuItem>> = sub.itemArray().iter().collect();
                sub.removeAllItems();
                // About Moody takes the place of the system's, which shows only a name and
                // an icon: ours has the notices the components' licences ask for.
                if matches!(menu.items.first(), Some(MenuItem::Action { id: "about.open", .. })) {
                    let about = lines.remove(0);
                    if lines.first().is_some_and(|line| line.isSeparatorItem()) {
                        lines.remove(0);
                    }
                    let system = own.itemAtIndex(0).filter(|item| item.action() == Some(sel!(orderFrontStandardAboutPanel:)));
                    if let Some(system) = system {
                        own.removeItem(&system);
                    }
                    own.insertItem_atIndex(&about, 0);
                    self.own.push(about);
                }
                let about = (0..own.numberOfItems()).find(|n| own.itemAtIndex(*n).is_some_and(|item| item.isSeparatorItem()));
                let lines = lines.into_iter().chain([NSMenuItem::separatorItem(self.mtm)]);
                for (at, line) in (about.map_or(0, |n| n + 1)..).zip(lines) {
                    own.insertItem_atIndex(&line, at);
                    self.own.push(line);
                }
                continue;
            }
            // SAFETY: an item without an action, which only opens its menu.
            let top = unsafe { NSMenuItem::initWithTitle_action_keyEquivalent(self.mtm.alloc(), &title, None, &none) };
            bar.addItem(&top);
            bar.setSubmenu_forItem(Some(&sub), &top);
            // The system puts its search of every menu's items at the top of the Help menu.
            if menu.title == HELP {
                app.setHelpMenu(Some(&sub));
            }
            self.tops.push(top);
        }
    }

    /// A menu of `items`, with a menu of its own hung on each submenu's line.
    fn menu(&mut self, title: &str, items: &[MenuItem]) -> Retained<NSMenu> {
        let menu = NSMenu::initWithTitle(self.mtm.alloc(), &NSString::from_str(title));
        menu.setAutoenablesItems(false);
        for item in items {
            match item {
                MenuItem::Action { id, title, shortcut, enabled } => {
                    let line = self.line(id, title, shortcut.as_deref(), *enabled);
                    menu.addItem(&line);
                }
                MenuItem::Sub { title, items } => {
                    let inner = self.menu(title, items);
                    // SAFETY: an item without an action, which only opens its menu.
                    let line = unsafe {
                        NSMenuItem::initWithTitle_action_keyEquivalent(
                            self.mtm.alloc(),
                            &NSString::from_str(title),
                            None,
                            &NSString::new(),
                        )
                    };
                    menu.addItem(&line);
                    menu.setSubmenu_forItem(Some(&inner), &line);
                }
                MenuItem::Separator => menu.addItem(&NSMenuItem::separatorItem(self.mtm)),
            }
        }
        menu
    }

    /// A line that reports `id` when it is chosen. It shows `shortcut` and no more: see
    /// `watch_keys`.
    fn line(&mut self, id: &'static str, title: &str, shortcut: Option<&str>, enabled: bool) -> Retained<NSMenuItem> {
        let (key, held) = shortcut.and_then(key_equivalent).unwrap_or((String::new(), NSEventModifierFlags::empty()));
        // SAFETY: `chosen:` is a method of the target, which the item is given below.
        let line = unsafe {
            let title = NSString::from_str(title);
            let line = NSMenuItem::initWithTitle_action_keyEquivalent(
                self.mtm.alloc(),
                &title,
                Some(sel!(chosen:)),
                &NSString::from_str(&key),
            );
            line.setTarget(Some(&self.target));
            line
        };
        line.setKeyEquivalentModifierMask(held);
        line.setTag(self.lines.len() as isize);
        line.setEnabled(enabled);
        self.lines.push((line.clone(), id));
        line
    }
}

/// No key belongs to a menu: an item only shows the key that the keymap binds. Left alone,
/// the menu bar would take `⌘A` before the window saw it (a field being typed in would
/// never get it) and flash a menu title at every repeat of a held key, which costs the
/// window frames: a held ⌘] glide drew at less than half the rate. So keys with ⌘ or ⌃, the only ones a menu is asked about, go to the window
/// before the menus see them. The application's own menu keeps its keys: quit, hide.
///
/// Only Moody's own window: in a plug-in's editor the keys go as AppKit sends them, to the
/// plug-in's views first and then to the menus.
fn watch_keys(mtm: MainThreadMarker) -> Option<Retained<AnyObject>> {
    let pass = RcBlock::new(move |event: NonNull<NSEvent>| -> *mut NSEvent {
        // SAFETY: AppKit hands over a live event for the length of the call.
        let key = unsafe { event.as_ref() };
        let app = NSApplication::sharedApplication(mtm);
        // ⌘` goes round the editors in helpers too, which AppKit does not know of: in any
        // window of Moody's, the window does it (`windowcycle.rs`).
        if let Some(back) = cycle_key(key).filter(|_| app.modalWindow().is_none()) {
            CYCLES.with_borrow_mut(|cycles| cycles.push(back));
            WAKE.with_borrow(|ctx| ctx.iter().for_each(egui::Context::request_repaint));
            return std::ptr::null_mut();
        }
        let held = key.modifierFlags().intersects(NSEventModifierFlags::Command | NSEventModifierFlags::Control);
        let (true, Some(window)) = (held, app.keyWindow()) else { return event.as_ptr() };
        if app.mainWindow().is_none_or(|main| main != window) {
            return event.as_ptr();
        }
        // ⌘? is the system's, for the search in the Help menu (A-14): it goes the way AppKit
        // sends it.
        let only_cmd_shift = NSEventModifierFlags::Command | NSEventModifierFlags::Shift;
        let held = key.modifierFlags() & NSEventModifierFlags::DeviceIndependentFlagsMask;
        let typed = key.charactersIgnoringModifiers().map(|typed| typed.to_string());
        if held.difference(NSEventModifierFlags::CapsLock) == only_cmd_shift && typed.as_deref() == Some("?") {
            return event.as_ptr();
        }
        let own = app.mainMenu().and_then(|bar| bar.itemAtIndex(0)).and_then(|first| first.submenu());
        if own.is_some_and(|own| own.performKeyEquivalent(key)) {
            return std::ptr::null_mut();
        }
        let Some(responder) = window.firstResponder() else { return event.as_ptr() };
        responder.keyDown(key);
        std::ptr::null_mut()
    });
    // SAFETY: the block returns the event it was given or null.
    unsafe { NSEvent::addLocalMonitorForEventsMatchingMask_handler(NSEventMask::KeyDown, &pass) }
}

/// Whether the key is ⌘` (false) or ⇧⌘` (true); none for any other.
fn cycle_key(key: &NSEvent) -> Option<bool> {
    let held =
        (key.modifierFlags() & NSEventModifierFlags::DeviceIndependentFlagsMask).difference(NSEventModifierFlags::CapsLock);
    let typed = key.charactersIgnoringModifiers()?.to_string();
    if !matches!(typed.as_str(), "`" | "~") {
        return None;
    }
    let back = held == NSEventModifierFlags::Command | NSEventModifierFlags::Shift;
    (held == NSEventModifierFlags::Command || back).then_some(back)
}

/// The presses of ⌘` in Moody's windows since the last call, true for ⇧⌘`.
pub(crate) fn take_cycles() -> Vec<bool> {
    CYCLES.with_borrow_mut(std::mem::take)
}

/// Whether two sets of menus differ at most in what applies.
fn same_lines(a: &[Menu], b: &[Menu]) -> bool {
    let plain = |menus: &[Menu]| -> Vec<Menu> {
        let mut menus = menus.to_vec();
        for item in menus.iter_mut().flat_map(|menu| &mut menu.items) {
            if let MenuItem::Action { enabled, .. } = item {
                *enabled = true;
            }
        }
        menus
    };
    plain(a) == plain(b)
}

/// A key as the keymap shows it ("⇧⌘D", "Space") as the key and modifiers a menu item
/// shows. None for a key that has no character to give it.
fn key_equivalent(label: &str) -> Option<(String, NSEventModifierFlags)> {
    let mut held = NSEventModifierFlags::empty();
    let mut rest = label;
    loop {
        let flag = match rest.chars().next()? {
            '⌃' => NSEventModifierFlags::Control,
            '⌥' => NSEventModifierFlags::Option,
            '⇧' => NSEventModifierFlags::Shift,
            '⌘' => NSEventModifierFlags::Command,
            _ => break,
        };
        // A key that is itself one of these signs does not occur: the keymap names keys.
        held |= flag;
        rest = &rest[rest.chars().next()?.len_utf8()..];
    }
    let special = |code: u32| char::from_u32(code).map(String::from);
    let key = match rest {
        "Space" => " ".to_string(),
        "Enter" => "\r".to_string(),
        "Tab" => "\t".to_string(),
        "Backspace" => "\u{8}".to_string(),
        "Delete" => "\u{7f}".to_string(),
        "Escape" => "\u{1b}".to_string(),
        "⏶" => special(0xF700)?,
        "⏷" => special(0xF701)?,
        "⏴" => special(0xF702)?,
        "⏵" => special(0xF703)?,
        "Home" => special(0xF729)?,
        "End" => special(0xF72B)?,
        "PageUp" => special(0xF72C)?,
        "PageDown" => special(0xF72D)?,
        "−" => "-".to_string(),
        name if name.chars().count() == 1 => name.to_lowercase(),
        name => {
            let n: u32 = name.strip_prefix('F')?.parse().ok()?;
            special(0xF704 + n.checked_sub(1)?)?
        }
    };
    Some((key, held))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_label_becomes_the_key_and_modifiers_of_a_menu_item() {
        let both = NSEventModifierFlags::Shift | NSEventModifierFlags::Command;
        assert_eq!(key_equivalent("⇧⌘D"), Some(("d".to_string(), both)));
        assert_eq!(key_equivalent("S"), Some(("s".to_string(), NSEventModifierFlags::empty())));
        assert_eq!(key_equivalent("Space"), Some((" ".to_string(), NSEventModifierFlags::empty())));
        assert_eq!(key_equivalent("⌥⏴"), Some(("\u{F702}".to_string(), NSEventModifierFlags::Option)));
        assert_eq!(key_equivalent("F2"), Some(("\u{F705}".to_string(), NSEventModifierFlags::empty())));
        assert_eq!(key_equivalent("Insert"), None);
    }

    #[test]
    fn menus_that_differ_only_in_what_applies_keep_their_items() {
        let line = |enabled| MenuItem::Action { id: "x", title: "X".into(), shortcut: None, enabled };
        let menu = |enabled| vec![Menu { title: "M", items: vec![line(enabled), MenuItem::Separator] }];
        assert!(same_lines(&menu(true), &menu(false)));
        assert!(!same_lines(&menu(true), &[]));
    }
}

//! macOS: an editor's window is an `NSPanel` made on the main thread, at the level of
//! Moody's own windows: a click on Moody's window puts that in front of it, as with the
//! pedal board's window (Beer, 2026-12-09), rather than the editor floating above. As a
//! panel it can still become the key window, so the plug-in's text fields get what is typed.
//!
//! Keys go to the plug-in first, as AppKit sends them: plain keys to its view, keys with ⌘
//! to its view's key equivalents and then to the menu bar. A plain Space that the plug-in
//! does not use travels up the responder chain to the panel's content view, which takes it
//! for the transport (`take_space`). Plug-ins that swallow every key keep Space too.
//!
//! In a helper process (`be_a_helper`) the panel is dressed for an app that is hardly ever
//! the active one: it does not hide when its app deactivates (Moody says when it goes and
//! comes back, `set_away`), comes to the front regardless, may show over a full-screen window
//! and comes along to the Space in use. A key equivalent the plug-in does not use has no menu
//! bar to go on to there: ⌘W closes the panel, as the menu would, and the rest are kept for
//! Moody (`take_keys`).
//!
//! The host bar (the design page's `plugins`) takes the place of the title: the panel's title
//! bar is see-through and as high as a document window's, the system's lights stay on its
//! left as the main window has them, and a view of Moody's lies over the rest with a bypass
//! switch and the track's name. The light closes the panel; there is no cross of Moody's. It
//! is in the title bar, not the content, so the content is still the plug-in's alone and its
//! size the plug-in's. A press on the switch is counted (`take_bypass`); a press on the
//! name, when Moody gave what may take the plug-in's place, opens them in a menu under it
//! (the design page's `replace`), and the one chosen is kept for Moody (`take_replace`); a
//! press anywhere else in the bar moves the panel.

use super::{CYCLE, CYCLE_BACK, away, in_helper, off_screen};
use crate::PluginError;
use crate::editor::{EditorBar, Place, View};
use crate::host::Waker;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::runtime::ProtocolObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSApplication, NSAutoresizingMaskOptions, NSBackingStoreType, NSBezierPath, NSColor, NSEvent, NSEventModifierFlags, NSFont,
    NSFontAttributeName, NSForegroundColorAttributeName, NSMenu, NSMenuItem, NSPanel, NSResponder, NSRunningApplication,
    NSStringDrawing, NSTitlebarSeparatorStyle, NSView, NSWindow, NSWindowButton, NSWindowCollectionBehavior, NSWindowDelegate,
    NSWindowOrderingMode, NSWindowStyleMask, NSWindowTitleVisibility,
};
use objc2_foundation::{NSDictionary, NSNotification, NSObject, NSObjectProtocol, NSPoint, NSRect, NSSize, NSString};
use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::rc::Rc;

pub(crate) fn available_here() -> bool {
    true
}

/// AppKit makes windows on its main thread only.
pub(crate) fn available() -> bool {
    MainThreadMarker::new().is_some()
}

pub(crate) fn app_active() -> Option<bool> {
    Some(NSApplication::sharedApplication(MainThreadMarker::new()?).isActive())
}

/// The content view of Moody's own window, which a floating editor is kept above.
pub(crate) fn main_view() -> Option<*mut c_void> {
    let mtm = MainThreadMarker::new()?;
    let view = NSApplication::sharedApplication(mtm).mainWindow()?.contentView()?;
    // The window holds its content view; the pointer is only lent for the call.
    Some(Retained::as_ptr(&view) as *mut c_void)
}

/// The host bar laid over the panel's title bar, under its lights, whose title it hides: in
/// the view AppKit puts them in, so that it moves and is drawn with it. It spans the whole
/// bar, so nothing of the system's shows round the lights; its switch starts after them.
fn host_bar(panel: &NSPanel, mtm: MainThreadMarker, shared: &Rc<Shared>) -> Option<Retained<BarView>> {
    panel.setTitlebarAppearsTransparent(true);
    panel.setTitleVisibility(NSWindowTitleVisibility::Hidden);
    panel.setTitlebarSeparatorStyle(NSTitlebarSeparatorStyle::None);
    panel.setBackgroundColor(Some(&colour(shared.bar.borrow().ground)));
    let close = panel.standardWindowButton(NSWindowButton::CloseButton)?;
    // SAFETY: the button's superview is the title bar's view, held by the panel.
    let titlebar = unsafe { close.superview()? };
    // The last light the system shows; zoom is greyed, as an editor's size is the plug-in's.
    let last = [NSWindowButton::ZoomButton, NSWindowButton::MiniaturizeButton]
        .into_iter()
        .filter_map(|b| panel.standardWindowButton(b))
        .find(|b| !b.isHidden())
        .unwrap_or_else(|| close.clone());
    let lights = last.frame();
    shared.lead.set(lights.origin.x + lights.size.width + LIGHTS_GAP);
    let view = BarView::new(mtm, shared.clone(), titlebar.bounds());
    view.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable);
    titlebar.addSubview_positioned_relativeTo(&view, NSWindowOrderingMode::Below, Some(&close));
    Some(view)
}

/// Keeps the zoom light greyed: AppKit lights it again when the panel becomes resizable,
/// and filling the screen is not a size a plug-in's editor takes.
fn grey_zoom(panel: &NSPanel) {
    if let Some(zoom) = panel.standardWindowButton(NSWindowButton::ZoomButton) {
        zoom.setEnabled(false);
    }
}

/// What the window and its delegate share.
struct Shared {
    /// The plug-in's view, until it is going: cleared before the editor is destroyed, so
    /// AppKit never calls it after.
    view: RefCell<Option<Rc<dyn View>>>,
    resizable: Cell<bool>,
    /// Moody is resizing the window itself, at the plug-in's request.
    ours: Cell<bool>,
    close_asked: Cell<bool>,
    /// The panel had the keyboard when the user closed it, which AppKit has undone by the
    /// time Moody closes it for good.
    was_key: Cell<bool>,
    space: Cell<u32>,
    /// In a helper: key equivalents the plug-in did not use, as Moody's keymap writes them.
    keys: RefCell<Vec<String>>,
    /// What the host bar shows, and presses of its switch.
    bar: RefCell<EditorBar>,
    bypass: Cell<u32>,
    /// What was chosen in the menu under the name, until Moody takes it.
    replace: RefCell<Option<String>>,
    /// Where the name and its arrow were drawn, left and right: what opens the menu.
    name: Cell<(f64, f64)>,
    /// Where the bar's own parts start: after the system's lights.
    lead: Cell<f64>,
    waker: Option<Waker>,
}

impl Shared {
    /// The view, lent out of the cell so that a call into the plug-in borrows nothing.
    fn view(&self) -> Option<Rc<dyn View>> {
        self.view.borrow().clone()
    }

    fn wake(&self) {
        if let Some(wake) = &self.waker {
            wake();
        }
    }
}

fn round(size: NSSize) -> (u32, u32) {
    (size.width.round().max(1.0) as u32, size.height.round().max(1.0) as u32)
}

fn size((w, h): (u32, u32)) -> NSSize {
    NSSize::new(w as f64, h as f64)
}

define_class!(
    // SAFETY: NSView has no subclassing requirements, and `ContentView` has no Drop.
    #[unsafe(super(NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "MoodyEditorContentView"]
    #[ivars = Rc<Shared>]
    struct ContentView;

    impl ContentView {
        /// So that a key reaches this view when the plug-in's view does not take focus.
        #[unsafe(method(acceptsFirstResponder))]
        fn accepts_first_responder(&self) -> bool {
            true
        }

        #[unsafe(method(keyDown:))]
        fn key_down(&self, event: &NSEvent) {
            let held = NSEventModifierFlags::Command
                | NSEventModifierFlags::Control
                | NSEventModifierFlags::Option
                | NSEventModifierFlags::Shift;
            let space = event.charactersIgnoringModifiers().is_some_and(|c| c.to_string() == " ");
            if space && !event.modifierFlags().intersects(held) {
                if !event.isARepeat() {
                    let shared = self.ivars();
                    shared.space.set(shared.space.get() + 1);
                    shared.wake();
                }
                return;
            }
            // SAFETY: NSView's own keyDown: with the event it was given; it passes the key on
            // up the chain.
            unsafe { msg_send![super(self), keyDown: event] }
        }

        /// The plug-in's views first, as AppKit has it. In Moody's own process what they do
        /// not use goes on to the menu bar; a helper has none, so it is kept for Moody.
        #[unsafe(method(performKeyEquivalent:))]
        fn perform_key_equivalent(&self, event: &NSEvent) -> bool {
            // SAFETY: NSView's own performKeyEquivalent: with the event it was given, which
            // asks the views inside this one.
            let used: bool = unsafe { msg_send![super(self), performKeyEquivalent: event] };
            used || (in_helper() && self.keep_key(event))
        }
    }
);

impl ContentView {
    /// In a helper, a key equivalent nothing in the window used: ⌘W closes the window, as
    /// the menu bar's item would, and the rest are Moody's. Whether it was one.
    fn keep_key(&self, event: &NSEvent) -> bool {
        let Some(chord) = chord(event) else { return false };
        if event.isARepeat() {
            return true;
        }
        if chord == "cmd+w" {
            if let Some(window) = self.window() {
                window.performClose(None);
            }
            return true;
        }
        // Moody goes on to its next window, which it may only bring forward as the active app.
        if (chord == CYCLE || chord == CYCLE_BACK) && !off_screen() {
            hand_to_moody(self.mtm());
        }
        let shared = self.ivars();
        shared.keys.borrow_mut().push(chord);
        shared.wake();
        true
    }
}

/// A key pressed with ⌘ as Moody's keymap writes it (`cmd+shift+s`); none for one without ⌘
/// or with a key the keymap has no name for.
fn chord(event: &NSEvent) -> Option<String> {
    let held = event.modifierFlags();
    if !held.contains(NSEventModifierFlags::Command) {
        return None;
    }
    let typed = event.charactersIgnoringModifiers()?.to_string();
    let mut chars = typed.chars();
    let (c, None) = (chars.next()?, chars.next()) else { return None };
    let key = match c {
        ' ' => "space".to_owned(),
        '\r' | '\u{3}' => "enter".to_owned(),
        '\t' => "tab".to_owned(),
        '\u{7f}' | '\u{8}' => "backspace".to_owned(),
        '\u{f728}' => "delete".to_owned(),
        '\u{f700}' => "arrowup".to_owned(),
        '\u{f701}' => "arrowdown".to_owned(),
        '\u{f702}' => "arrowleft".to_owned(),
        '\u{f703}' => "arrowright".to_owned(),
        // The keymap splits a chord at `+`, and writes that key as the `=` it is on; the
        // same for `~` on its key.
        '+' => "=".to_owned(),
        '~' => "`".to_owned(),
        c if c.is_ascii_graphic() => c.to_ascii_lowercase().to_string(),
        _ => return None,
    };
    let names = [
        (NSEventModifierFlags::Command, "cmd+"),
        (NSEventModifierFlags::Control, "ctrl+"),
        (NSEventModifierFlags::Option, "alt+"),
        (NSEventModifierFlags::Shift, "shift+"),
    ];
    Some(names.iter().filter(|(flag, _)| held.contains(*flag)).map(|(_, name)| *name).collect::<String>() + &key)
}

impl ContentView {
    fn new(mtm: MainThreadMarker, shared: Rc<Shared>, frame: NSRect) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(shared);
        // SAFETY: NSView's designated initialiser.
        unsafe { msg_send![super(this), initWithFrame: frame] }
    }
}

/// The bar's parts in points, as a built-in's window has them (`mixer/window.rs`): the switch
/// 4 in from where the bar starts, 18 square, the name after it.
const PART: f64 = 18.0;
/// From the system's last light to the bar.
const LIGHTS_GAP: f64 = 6.0;
const INSET: f64 = 4.0;
const NAME_SIZE: f64 = 12.0;
/// The track's chip, as the kit's `track_chip` (`moody-ui`): 20 high, the dot 6 across.
const CHIP_H: f64 = 20.0;
const CHIP_R: f64 = 4.0;
const CHIP_PAD: f64 = 6.0;
const CHIP_DOT: f64 = 3.0;
const CHIP_GAP: f64 = 5.0;
const CHIP_SIZE: f64 = 11.0;
const CHIP_MOST: f64 = 140.0;
/// The room of the arrow after the name, when it opens the menu.
const ARROW_W: f64 = 14.0;

fn colour([r, g, b, a]: [u8; 4]) -> Retained<NSColor> {
    let c = |v: u8| v as f64 / 255.0;
    NSColor::colorWithSRGBRed_green_blue_alpha(c(r), c(g), c(b), c(a))
}

define_class!(
    // SAFETY: NSView has no subclassing requirements, and `BarView` has no Drop.
    #[unsafe(super(NSView, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "MoodyEditorHostBar"]
    #[ivars = Rc<Shared>]
    struct BarView;

    impl BarView {
        /// Top down, as the painter counts.
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        /// A press on the switch is not a move of the window.
        #[unsafe(method(mouseDownCanMoveWindow))]
        fn mouse_down_can_move_window(&self) -> bool {
            false
        }

        /// The first press on a panel behind another works, as the switch in Moody's does.
        #[unsafe(method(acceptsFirstMouse:))]
        fn accepts_first_mouse(&self, _: Option<&NSEvent>) -> bool {
            true
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _: NSRect) {
            self.draw();
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            let p = self.convertPoint_fromView(event.locationInWindow(), None);
            let Some(window) = self.window() else { return };
            let (left, right) = self.ivars().name.get();
            if self.switch().contains(p) {
                let shared = self.ivars();
                shared.bypass.set(shared.bypass.get() + 1);
                shared.wake();
            } else if p.x >= left && p.x < right && !self.ivars().bar.borrow().replace.is_empty() {
                self.offer_replacements(left);
            } else {
                window.performWindowDragWithEvent(event);
            }
        }

        /// A line of the menu under the name was chosen: its tag is its place in the list.
        #[unsafe(method(chooseReplacement:))]
        fn choose_replacement(&self, item: &NSMenuItem) {
            let shared = self.ivars();
            let chosen = shared.bar.borrow().replace.get(item.tag() as usize).map(|c| c.value.clone());
            if let Some(kind) = chosen {
                shared.replace.replace(Some(kind));
                shared.wake();
            }
        }
    }
);

trait Contains {
    fn contains(&self, p: NSPoint) -> bool;
}

impl Contains for NSRect {
    fn contains(&self, p: NSPoint) -> bool {
        let (o, s) = (self.origin, self.size);
        p.x >= o.x && p.x < o.x + s.width && p.y >= o.y && p.y < o.y + s.height
    }
}

impl BarView {
    fn new(mtm: MainThreadMarker, shared: Rc<Shared>, frame: NSRect) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(shared);
        // SAFETY: NSView's designated initialiser.
        unsafe { msg_send![super(this), initWithFrame: frame] }
    }

    /// The menu of what may take the plug-in's place, hanging from the name at `left`; the
    /// one in place ticked and not to be chosen. AppKit's own type-select finds a line.
    fn offer_replacements(&self, left: f64) {
        let mtm = self.mtm();
        let menu = NSMenu::initWithTitle(mtm.alloc(), &NSString::from_str("Replace"));
        menu.setAutoenablesItems(false);
        for (n, choice) in self.ivars().bar.borrow().replace.iter().enumerate() {
            let title = match choice.note.is_empty() {
                true => choice.title.clone(),
                false => format!("{} · {}", choice.title, choice.note),
            };
            // SAFETY: `chooseReplacement:` is a method of the target, which the item is given.
            let line = unsafe {
                let line = NSMenuItem::initWithTitle_action_keyEquivalent(
                    mtm.alloc(),
                    &NSString::from_str(&title),
                    Some(objc2::sel!(chooseReplacement:)),
                    &NSString::new(),
                );
                line.setTarget(Some(self));
                line
            };
            line.setTag(n as isize);
            line.setEnabled(!choice.current);
            menu.addItem(&line);
        }
        let below = NSPoint::new(left, self.bounds().size.height);
        menu.popUpMenuPositioningItem_atLocation_inView(None, below, Some(self));
    }

    fn switch(&self) -> NSRect {
        let h = self.bounds().size.height;
        NSRect::new(NSPoint::new(self.ivars().lead.get() + INSET, (h - PART) / 2.0), NSSize::new(PART, PART))
    }

    fn draw(&self) {
        let shared = self.ivars();
        let bar = shared.bar.borrow();
        colour(bar.ground).setFill();
        NSBezierPath::fillRect(self.bounds());
        // The switch: full while it works, a ring while it is bypassed.
        let switch = self.switch();
        let c = NSPoint::new(switch.origin.x + PART / 2.0, switch.origin.y + PART / 2.0);
        let dot = |r: f64| {
            NSBezierPath::bezierPathWithOvalInRect(NSRect::new(NSPoint::new(c.x - r, c.y - r), NSSize::new(2.0 * r, 2.0 * r)))
        };
        if bar.works {
            colour(bar.on).setFill();
            dot(4.5).fill();
        } else {
            colour(bar.dim).setStroke();
            let ring = dot(4.0);
            ring.setLineWidth(1.3);
            ring.stroke();
        }
        // The track at the right end, as a chip: its colour's dot and its name; the master's
        // and the monitor's have no dot.
        let b = self.bounds().size;
        let mid = b.height / 2.0;
        let (track_font, name_font) = (NSFont::systemFontOfSize(CHIP_SIZE), NSFont::boldSystemFontOfSize(NAME_SIZE));
        let lead = if bar.colour.is_some() { 2.0 * CHIP_DOT + CHIP_GAP } else { 0.0 };
        let track = Text::new(&track_font, bar.dim);
        let track_w = track.width(&bar.track).min(CHIP_MOST - 2.0 * CHIP_PAD - lead);
        let chip_w = 2.0 * CHIP_PAD + lead + track_w;
        let chip = NSRect::new(NSPoint::new(b.width - 2.0 * INSET - chip_w, mid - CHIP_H / 2.0), NSSize::new(chip_w, CHIP_H));
        if !bar.track.is_empty() {
            colour(bar.chip).setFill();
            NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(chip, CHIP_R, CHIP_R).fill();
            let mut x = chip.origin.x + CHIP_PAD;
            if let Some(dot) = bar.colour {
                colour(dot).setFill();
                let r = NSRect::new(NSPoint::new(x, mid - CHIP_DOT), NSSize::new(2.0 * CHIP_DOT, 2.0 * CHIP_DOT));
                NSBezierPath::bezierPathWithOvalInRect(r).fill();
                x += lead;
            }
            track.draw(&bar.track, x, mid, track_w);
        }
        // The plug-in's name after the switch, cut short with an ellipsis where it does not fit.
        let left = switch.origin.x + PART + 4.0;
        let right = if bar.track.is_empty() { b.width - 2.0 * INSET } else { chip.origin.x - 8.0 };
        // With what may replace it, the name is a button: an arrow after it opens the menu.
        let arrow = if bar.replace.is_empty() { 0.0 } else { ARROW_W };
        let name = Text::new(&name_font, bar.text);
        let shown = name.width(&bar.name).min(right - left - arrow);
        name.draw(&bar.name, left, mid, right - left - arrow);
        shared.name.set((left, left + shown + arrow));
        if arrow > 0.0 {
            // A small chevron down, in the dim ink.
            let x = left + shown + arrow / 2.0;
            let path = NSBezierPath::bezierPath();
            path.moveToPoint(NSPoint::new(x - 3.5, mid - 1.5));
            path.lineToPoint(NSPoint::new(x, mid + 2.0));
            path.lineToPoint(NSPoint::new(x + 3.5, mid - 1.5));
            path.setLineWidth(1.4);
            colour(bar.dim).setStroke();
            path.stroke();
        }
    }
}

/// A line of text in one font and colour, drawn in the bar.
struct Text<'a> {
    font: &'a NSFont,
    attrs: Retained<NSDictionary<objc2_foundation::NSAttributedStringKey, AnyObject>>,
}

impl<'a> Text<'a> {
    fn new(font: &'a NSFont, ink: [u8; 4]) -> Self {
        let ink = colour(ink);
        // SAFETY: AppKit's own attribute names, with a font and a colour as their values.
        let attrs = unsafe {
            NSDictionary::<objc2_foundation::NSAttributedStringKey, AnyObject>::from_slices(
                &[NSFontAttributeName, NSForegroundColorAttributeName],
                &[font as &AnyObject, &*ink as &AnyObject],
            )
        };
        Text { font, attrs }
    }

    fn width(&self, text: &str) -> f64 {
        // SAFETY: the attributes are a font and a colour, as `sizeWithAttributes:` takes.
        unsafe { NSString::from_str(text).sizeWithAttributes(Some(&self.attrs)) }.width
    }

    /// `text` from `left`, its middle at `mid`, cut short with an ellipsis to `room`.
    fn draw(&self, text: &str, left: f64, mid: f64, room: f64) {
        let mut shown = text.to_owned();
        if self.width(&shown) > room {
            let mut chars: Vec<char> = text.chars().collect();
            while !chars.is_empty() && self.width(&shown) > room {
                chars.pop();
                shown = chars.iter().collect::<String>().trim_end().to_owned() + "…";
            }
        }
        let h = self.font.ascender() - self.font.descender();
        // SAFETY: as in `width`.
        unsafe { NSString::from_str(&shown).drawAtPoint_withAttributes(NSPoint::new(left, mid - h / 2.0), Some(&self.attrs)) };
    }
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements, and `Delegate` has no Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "MoodyEditorWindowDelegate"]
    #[ivars = Rc<Shared>]
    struct Delegate;

    unsafe impl NSObjectProtocol for Delegate {}

    unsafe impl NSWindowDelegate for Delegate {
        /// The user closed it. The window is kept (not released on close) with the
        /// plug-in's view in it until the handle destroys the editor in its next `tick`.
        /// Moody's own `close` comes without a delegate, so it is never this.
        #[unsafe(method(windowWillClose:))]
        fn window_will_close(&self, notification: &NSNotification) {
            let shared = self.ivars();
            let window = notification.object().and_then(|o| o.downcast::<NSWindow>().ok());
            shared.was_key.set(window.is_some_and(|w| w.isKeyWindow()));
            shared.close_asked.set(true);
            shared.wake();
        }

        /// A size the user drags to, made one the plug-in can take.
        #[unsafe(method(windowWillResize:toSize:))]
        fn window_will_resize(&self, window: &NSWindow, frame: NSSize) -> NSSize {
            let shared = self.ivars();
            let Some(view) = shared.view().filter(|_| shared.resizable.get()) else { return frame };
            let content = window.contentRectForFrameRect(NSRect::new(NSPoint::ZERO, frame)).size;
            let adjusted = view.adjust(round(content));
            window.frameRectForContentRect(NSRect::new(NSPoint::ZERO, size(adjusted))).size
        }

        #[unsafe(method(windowDidResize:))]
        fn window_did_resize(&self, notification: &NSNotification) {
            let shared = self.ivars();
            let Some(view) = shared.view().filter(|_| shared.resizable.get() && !shared.ours.get()) else { return };
            let Some(window) = notification.object().and_then(|o| o.downcast::<NSWindow>().ok()) else { return };
            view.set_size(round(window.contentRectForFrameRect(window.frame()).size));
        }
    }
);

impl Delegate {
    fn new(mtm: MainThreadMarker, shared: Rc<Shared>) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(shared);
        // SAFETY: NSObject's `init` is all there is to initialise.
        unsafe { msg_send![super(this), init] }
    }
}

/// Once an editor's window is gone. In a helper, which became the active app to give its
/// window the keyboard: AppKit leaves an app active when its last window closes, so nothing
/// would have the keyboard until the user clicked Moody's window. The helper hands being the
/// active app back to Moody, the process that started it, whose key window gets it again. In
/// Moody's own process AppKit makes another window key, which may be another editor
/// rather than the main window: the main window takes it when the closed one had it.
fn give_back_keys(mtm: MainThreadMarker, had_keys: bool) {
    let app = NSApplication::sharedApplication(mtm);
    if !in_helper() {
        if let Some(main) = app.mainWindow().filter(|w| had_keys && !w.isKeyWindow()) {
            main.makeKeyWindow();
        }
        return;
    }
    if app.isActive() {
        hand_to_moody(mtm);
    }
}

/// In a helper that is the active app: makes Moody, the process that started it, the active
/// one.
fn hand_to_moody(mtm: MainThreadMarker) {
    let app = NSApplication::sharedApplication(mtm);
    // SAFETY: getppid has no preconditions.
    let moody = unsafe { libc::getppid() };
    // SAFETY: a class method that takes a process id and gives the app of it, or nil.
    let moody: Option<Retained<NSRunningApplication>> =
        unsafe { msg_send![objc2::class!(NSRunningApplication), runningApplicationWithProcessIdentifier: moody] };
    let Some(moody) = moody else { return };
    app.yieldActivationToApplication(&moody);
    // SAFETY: an app to activate as if this one asked, and no options (0): this is the active
    // app, so the system lets it.
    let _: bool =
        unsafe { msg_send![&*moody, activateFromApplication: &*NSRunningApplication::currentApplication(), options: 0usize] };
}

pub(crate) struct EditorWindow {
    panel: Retained<NSPanel>,
    /// The panel holds its delegate weakly.
    _delegate: Retained<Delegate>,
    /// In the panel's title bar; none where AppKit has no title bar to put it in.
    bar: Option<Retained<BarView>>,
    shared: Rc<Shared>,
}

impl EditorWindow {
    /// A panel whose content is `size` points, not shown yet. Its content view is the
    /// plug-in's parent.
    pub fn new(
        title: &str,
        content: (u32, u32),
        place: Option<Place>,
        view: Rc<dyn View>,
        waker: Option<Waker>,
    ) -> Result<Self, PluginError> {
        let mtm = MainThreadMarker::new().ok_or_else(|| PluginError("editors open only on the main thread".into()))?;
        // AppKit wants its application before any window.
        let _ = NSApplication::sharedApplication(mtm);
        let shared = Rc::new(Shared {
            view: RefCell::new(Some(view)),
            resizable: Cell::new(false),
            ours: Cell::new(false),
            close_asked: Cell::new(false),
            was_key: Cell::new(false),
            space: Cell::new(0),
            keys: RefCell::new(Vec::new()),
            bar: RefCell::new(EditorBar::default()),
            bypass: Cell::new(0),
            replace: RefCell::new(None),
            name: Cell::new((0.0, 0.0)),
            lead: Cell::new(0.0),
            waker,
        });
        let rect = NSRect::new(NSPoint::ZERO, size(content));
        // A document window's bar and lights, as Moody's main window has them, not a
        // utility panel's smaller ones.
        let style = NSWindowStyleMask::Titled | NSWindowStyleMask::Closable;
        // Deferred: nothing is made in the window server until it is shown.
        let panel =
            NSPanel::initWithContentRect_styleMask_backing_defer(mtm.alloc(), rect, style, NSBackingStoreType::Buffered, true);
        // SAFETY: the panel is held by a `Retained` here, so AppKit must not release it on
        // `close` as well.
        unsafe { panel.setReleasedWhenClosed(false) };
        // Not floating, and staying while Moody is in the background, as Moody's windows do.
        // In a helper the panel goes and comes when Moody says (`set_away`): its app is hardly
        // ever the active one, so the panel would stay behind other apps' windows.
        panel.setFloatingPanel(false);
        panel.setHidesOnDeactivate(false);
        if in_helper() {
            // Over a full-screen window too, and on the Space in use when it is shown, as
            // AppKit documents these; nobody has seen either yet.
            panel.setCollectionBehavior(
                NSWindowCollectionBehavior::FullScreenAuxiliary | NSWindowCollectionBehavior::MoveToActiveSpace,
            );
        }
        panel.setTitle(&NSString::from_str(title));
        let view = ContentView::new(mtm, shared.clone(), rect);
        panel.setContentView(Some(&view));
        panel.makeFirstResponder(Some(&view));
        let delegate = Delegate::new(mtm, shared.clone());
        panel.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
        let bar = host_bar(&panel, mtm, &shared);
        grey_zoom(&panel);
        match place {
            Some((x, y)) => panel.setFrameTopLeftPoint(NSPoint::new(x, y)),
            None => panel.center(),
        }
        Ok(EditorWindow { panel, _delegate: delegate, bar, shared })
    }

    /// What the host bar shows from now on.
    pub fn set_bar(&self, bar: &EditorBar) {
        if *self.shared.bar.borrow() == *bar {
            return;
        }
        self.shared.bar.replace(bar.clone());
        self.panel.setBackgroundColor(Some(&colour(bar.ground)));
        if let Some(view) = &self.bar {
            view.setNeedsDisplay(true);
        }
    }

    /// Presses of the bar's switch since the last call.
    pub fn take_bypass(&self) -> u32 {
        self.shared.bypass.replace(0)
    }

    /// What was chosen under the bar's name to take the plug-in's place, since the last call.
    pub fn take_replace(&self) -> Option<String> {
        self.shared.replace.take()
    }

    /// The `NSView*` the plug-in's view goes into.
    pub fn parent(&self) -> *mut c_void {
        self.panel.contentView().map_or(std::ptr::null_mut(), |v| Retained::as_ptr(&v) as *mut c_void)
    }

    pub fn set_title(&self, title: &str) {
        self.panel.setTitle(&NSString::from_str(title));
    }

    /// In front of the other editors, and the key window. In a helper: in front whichever
    /// app is active, and its app active too where the system lets it be (Moody yields to it
    /// when it asks for an editor); not while Moody and its helpers are all in the background.
    pub fn show(&self) {
        if off_screen() {
            return;
        }
        if !in_helper() {
            self.panel.makeKeyAndOrderFront(None);
        } else if !away() {
            self.panel.orderFrontRegardless();
            self.panel.makeKeyWindow();
            NSApplication::sharedApplication(self.panel.mtm()).activate();
        }
    }

    pub fn hide(&self) {
        self.panel.orderOut(None);
    }

    /// Whether the user can resize it, and the ratio of width to height it keeps if any.
    pub fn set_resizable(&self, resizable: bool, aspect: Option<(u32, u32)>) {
        self.shared.resizable.set(resizable);
        let mut style = self.panel.styleMask();
        style.set(NSWindowStyleMask::Resizable, resizable);
        self.panel.setStyleMask(style);
        grey_zoom(&self.panel);
        match aspect {
            Some(ratio) => self.panel.setContentAspectRatio(size(ratio)),
            // Setting increments is what clears an aspect ratio.
            None => self.panel.setContentResizeIncrements(NSSize::new(1.0, 1.0)),
        }
    }

    pub fn resizable(&self) -> bool {
        self.shared.resizable.get()
    }

    /// Resizes the content to what the plug-in asked for, keeping the top-left corner where
    /// it is. The plug-in is not told: it asked.
    pub fn resize(&self, content: (u32, u32)) {
        let top_left = self.place();
        self.shared.ours.set(true);
        self.panel.setContentSize(size(content));
        self.panel.setFrameTopLeftPoint(NSPoint::new(top_left.0, top_left.1));
        self.shared.ours.set(false);
    }

    pub fn place(&self) -> Place {
        let frame = self.panel.frame();
        (frame.origin.x, frame.origin.y + frame.size.height)
    }

    pub fn take_close_asked(&self) -> bool {
        self.shared.close_asked.replace(false)
    }

    pub fn take_space(&self) -> u32 {
        self.shared.space.replace(0)
    }

    pub fn take_keys(&self) -> Vec<String> {
        self.shared.keys.take()
    }

    /// From now on the window does not call the plug-in: its editor is going.
    pub fn detach(&self) {
        self.shared.view.replace(None);
    }

    /// Gone, and the keyboard back with Moody's window if the panel had it.
    pub fn close(self) {
        let had_keys = self.panel.isKeyWindow() || self.shared.was_key.get();
        self.detach();
        self.panel.setDelegate(None);
        self.panel.close();
        if !off_screen() {
            give_back_keys(self.panel.mtm(), had_keys);
        }
    }

    pub fn ns_window(&self) -> Retained<NSWindow> {
        Retained::into_super(self.panel.clone())
    }
}

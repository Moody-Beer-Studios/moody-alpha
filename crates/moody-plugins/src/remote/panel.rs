//! What a helper does with its editor's window beyond what in-process hosting does
//! (`window/mac.rs` dresses it): taking it off the screen and back as Moody says, and, for
//! tests and for looking, saying what it is like and doing to it what hands would. Moody
//! cannot reach the window itself: it is another process's.

use moody_model::base64;
use objc2::rc::Retained;
use objc2_app_kit::{
    NSBitmapImageFileType, NSColor, NSEvent, NSEventModifierFlags, NSEventType, NSView, NSWindow, NSWindowCollectionBehavior,
    NSWindowDelegate, NSWindowStyleMask,
};
use objc2_foundation::{NSDictionary, NSPoint, NSRect, NSSize, NSString};

use super::{EditorLook, EditorTry};
use crate::PluginHandle;

/// Takes the editor's window off the screen, or puts it back without taking the keyboard.
pub fn set_away(handle: &PluginHandle, away: bool) {
    crate::window::set_away(away);
    let Some(window) = handle.editor_window().filter(|_| handle.editor_is_open()) else { return };
    if away {
        window.orderOut(None);
    } else if !crate::window::off_screen() {
        window.orderFrontRegardless();
    }
}

fn size(size: NSSize) -> (f64, f64) {
    (size.width, size.height)
}

/// The views in the window's content view: the plug-in's.
fn views(window: &NSWindow) -> Vec<Retained<NSView>> {
    window.contentView().map(|v| v.subviews().to_vec()).unwrap_or_default()
}

/// What the editor's window is like and holds; none while there is no window.
pub fn look(handle: &PluginHandle, picture: bool, colour: Option<(f64, f64, f64)>) -> Option<EditorLook> {
    let window = handle.editor_window()?;
    let view = window.contentView()?;
    let frame = window.frame();
    let bounds = view.bounds();
    // The view draws into a bitmap whether or not its window is on the screen.
    let rep = view.bitmapImageRepForCachingDisplayInRect(bounds)?;
    view.cacheDisplayInRect_toBitmapImageRep(bounds, &rep);
    let (w, h) = (rep.pixelsWide().max(0), rep.pixelsHigh().max(0));
    let parts = |c: Retained<NSColor>| (c.redComponent(), c.greenComponent(), c.blueComponent());
    let at = |x: isize, y: isize| rep.colorAtX_y(x.clamp(0, (w - 1).max(0)), y.clamp(0, (h - 1).max(0))).map(parts);
    let colours = [at(1, 1), at(w / 2, h / 2), at(w - 2, h - 2)].map(|c| c.unwrap_or((-1.0, -1.0, -1.0)));
    // The pixels are in the colour space of the screen the window would be on, though
    // `colorAtX_y` labels them generic RGB: a colour to compare them with is taken there.
    let wanted = colour.and_then(|(r, g, b)| {
        NSColor::colorWithSRGBRed_green_blue_alpha(r, g, b, 1.0).colorUsingColorSpace(&rep.colorSpace()).map(parts)
    });
    let png = picture
        // SAFETY: an empty dictionary of properties is what PNG takes.
        .then(|| unsafe { rep.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new()) })
        .flatten()
        .map(|png| base64::encode(&png.to_vec()));
    let behaviour = window.collectionBehavior();
    Some(EditorLook {
        title: window.title().to_string(),
        content: size(window.contentRectForFrameRect(frame).size),
        place: (frame.origin.x, frame.origin.y + frame.size.height),
        views: views(&window).iter().map(|v| size(v.frame().size)).collect(),
        resizable: window.styleMask().contains(NSWindowStyleMask::Resizable),
        visible: window.isVisible(),
        away: crate::window::away(),
        stays: !window.hidesOnDeactivate(),
        // 0 is the normal level, Moody's windows'.
        floats: window.level() != 0,
        over_full_screen: behaviour.contains(NSWindowCollectionBehavior::FullScreenAuxiliary),
        follows_space: behaviour.contains(NSWindowCollectionBehavior::MoveToActiveSpace),
        pixels: (w as usize, h as usize),
        colours,
        wanted,
        bar: (handle.editor_bar().track.clone(), handle.editor_bar().works),
        picture: png.unwrap_or_default(),
    })
}

/// Does to the editor's window what a user's hands would. `Active` is the helper's own to
/// pretend.
pub fn try_it(handle: &PluginHandle, what: &EditorTry) -> Option<(f64, f64)> {
    let window = handle.editor_window()?;
    match what {
        EditorTry::Close => window.performClose(None),
        EditorTry::Bypass => {
            // Pressed where a hand would: the view under the switch's place in the title bar.
            let frame = window.frame().size;
            let title_h = frame.height - window.contentRectForFrameRect(window.frame()).size.height;
            // SAFETY: the content view's superview is the window's frame view, held by it.
            let whole = unsafe { window.contentView()?.superview()? };
            // The switch comes after the system's lights: 6 points on, 4 in, 9 to its middle.
            let zoom = window.standardWindowButton(objc2_app_kit::NSWindowButton::ZoomButton)?.frame();
            let at = NSPoint::new(zoom.origin.x + zoom.size.width + 19.0, frame.height - title_h / 2.0);
            let event = NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
                NSEventType::LeftMouseDown,
                at,
                NSEventModifierFlags::empty(),
                0.0,
                window.windowNumber(),
                None,
                0,
                1,
                1.0,
            )?;
            whole.hitTest(at)?.mouseDown(&event);
        }
        EditorTry::WouldResize(w, h) => {
            let frame = window.delegate()?.windowWillResize_toSize(&window, NSSize::new(*w, *h));
            return Some(size(window.contentRectForFrameRect(NSRect::new(NSPoint::ZERO, frame)).size));
        }
        EditorTry::Resize(w, h) => window.setContentSize(NSSize::new(*w, *h)),
        EditorTry::MoveTo(x, y) => window.setFrameTopLeftPoint(NSPoint::new(*x, *y)),
        EditorTry::Key { text, command, shift, repeat } => {
            let mut held = NSEventModifierFlags::empty();
            held.set(NSEventModifierFlags::Command, *command);
            held.set(NSEventModifierFlags::Shift, *shift);
            let text = NSString::from_str(text);
            let event = NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
                NSEventType::KeyDown,
                NSPoint::ZERO,
                held,
                0.0,
                window.windowNumber(),
                None,
                &text,
                &text,
                *repeat,
                0,
            )?;
            if *command {
                window.performKeyEquivalent(&event);
            } else {
                // To the plug-in's view, from where a key nothing uses goes up to the window's.
                match views(&window).first() {
                    Some(view) => view.keyDown(&event),
                    None => window.contentView()?.keyDown(&event),
                }
            }
        }
        EditorTry::Active(_) => {}
    }
    None
}

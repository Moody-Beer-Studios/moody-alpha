//! The system's chooser for a file or a folder, on macOS: modeless, so the window goes on
//! drawing and playing while it is open. What is chosen is handed over through `into` and
//! taken on the next frame. Tests never get here: they run with `Options::finder` off.

use eframe::egui;
use objc2::MainThreadMarker;
use objc2::rc::Weak;
use objc2_app_kit::{NSApplication, NSEvent, NSModalResponse, NSModalResponseOK, NSOpenPanel, NSSavePanel, NSWindow};
use objc2_foundation::{NSArray, NSString, NSURL};
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

/// Opens the chooser for a file or a folder to relink with, `message` over it. False when
/// it cannot be opened here.
pub(crate) fn choose(ctx: &egui::Context, message: &str, into: Rc<RefCell<Option<PathBuf>>>) -> bool {
    let Some(panel) = panel(message, "Relink", None) else { return false };
    panel.setCanChooseFiles(true);
    panel.setCanChooseDirectories(true);
    begin(ctx, panel, move |mut paths| *into.borrow_mut() = Some(paths.remove(0)))
}

/// Opens the chooser for a folder, in `start` when it is there, `message` over it and
/// `prompt` on its button. False when it cannot be opened here.
pub(crate) fn choose_folder(
    ctx: &egui::Context,
    message: &str,
    prompt: &str,
    start: &std::path::Path,
    into: Rc<RefCell<Option<PathBuf>>>,
) -> bool {
    let Some(panel) = panel(message, prompt, Some(start)) else { return false };
    panel.setCanChooseFiles(false);
    panel.setCanChooseDirectories(true);
    begin(ctx, panel, move |mut paths| *into.borrow_mut() = Some(paths.remove(0)))
}

/// Opens the chooser for one or more files of the `extensions`, `message` over it and
/// `prompt` on its button. False when it cannot be opened here.
pub(crate) fn choose_files(
    ctx: &egui::Context,
    message: &str,
    prompt: &str,
    extensions: &[&str],
    into: Rc<RefCell<Vec<PathBuf>>>,
) -> bool {
    let Some(panel) = panel(message, prompt, None) else { return false };
    panel.setCanChooseFiles(true);
    panel.setCanChooseDirectories(false);
    panel.setAllowsMultipleSelection(true);
    let types: Vec<_> = extensions.iter().map(|e| NSString::from_str(e)).collect();
    // By extension: its successor, by content type, needs a framework the crate does not link.
    #[allow(deprecated)]
    panel.setAllowedFileTypes(Some(&NSArray::from_retained_slice(&types)));
    begin(ctx, panel, move |paths| into.borrow_mut().extend(paths))
}

/// Opens the chooser for a project: its folder or its document, or a REAPER project, in
/// `start` when it is there. False when it cannot be opened here.
pub(crate) fn choose_project(ctx: &egui::Context, start: &std::path::Path, into: Rc<RefCell<Option<PathBuf>>>) -> bool {
    let message = "Choose a project, its folder or its document, or a REAPER project";
    let Some(panel) = panel(message, "Open", Some(start)) else { return false };
    panel.setCanChooseFiles(true);
    panel.setCanChooseDirectories(true);
    let types = [NSString::from_str(moody_core::EXTENSION), NSString::from_str("rpp")];
    // By extension, as `choose_files`; folders can be chosen all the same.
    #[allow(deprecated)]
    panel.setAllowedFileTypes(Some(&NSArray::from_retained_slice(&types)));
    begin(ctx, panel, move |mut paths| *into.borrow_mut() = Some(paths.remove(0)))
}

/// Asks where a new folder named `name` is to be, in `start` when it is there, `message`
/// over it and `prompt` on its button; `into` gets the folder's path, which is not made.
/// False when it cannot be opened here.
pub(crate) fn choose_place(
    ctx: &egui::Context,
    message: &str,
    prompt: &str,
    name: &str,
    start: &std::path::Path,
    into: Rc<RefCell<Option<PathBuf>>>,
) -> bool {
    let Some(mtm) = MainThreadMarker::new() else { return false };
    let panel = NSSavePanel::savePanel(mtm);
    if start.is_dir() {
        panel.setDirectoryURL(Some(&NSURL::fileURLWithPath(&NSString::from_str(&start.to_string_lossy()))));
    }
    panel.setCanCreateDirectories(true);
    panel.setNameFieldStringValue(&NSString::from_str(name));
    panel.setMessage(Some(&NSString::from_str(message)));
    panel.setPrompt(Some(&NSString::from_str(prompt)));
    let weak = Weak::from_retained(&panel);
    let ctx = ctx.clone();
    let handler = block2::RcBlock::new(move |response: NSModalResponse| {
        if response == NSModalResponseOK
            && let Some(panel) = weak.load()
            && let Some(path) = panel.URL().and_then(|url| url.path())
        {
            *into.borrow_mut() = Some(PathBuf::from(path.to_string()));
        }
        ctx.request_repaint();
    });
    panel.beginWithCompletionHandler(&handler);
    true
}

fn panel(message: &str, prompt: &str, start: Option<&std::path::Path>) -> Option<objc2::rc::Retained<NSOpenPanel>> {
    let mtm = MainThreadMarker::new()?;
    let panel = NSOpenPanel::openPanel(mtm);
    if let Some(start) = start.filter(|s| s.is_dir()) {
        let url = NSURL::fileURLWithPath(&NSString::from_str(&start.to_string_lossy()));
        panel.setDirectoryURL(Some(&url));
    }
    panel.setCanCreateDirectories(true);
    panel.setAllowsMultipleSelection(false);
    panel.setMessage(Some(&NSString::from_str(message)));
    panel.setPrompt(Some(&NSString::from_str(prompt)));
    Some(panel)
}

/// Shows `panel`; `chosen` gets what was chosen, never nothing.
fn begin(ctx: &egui::Context, panel: objc2::rc::Retained<NSOpenPanel>, chosen: impl Fn(Vec<PathBuf>) + 'static) -> bool {
    // Weak: the panel keeps the block, so the block must not keep the panel.
    let weak = Weak::from_retained(&panel);
    let ctx = ctx.clone();
    let handler = block2::RcBlock::new(move |response: NSModalResponse| {
        if response == NSModalResponseOK
            && let Some(panel) = weak.load()
        {
            let paths: Vec<PathBuf> =
                panel.URLs().iter().filter_map(|url| url.path()).map(|p| PathBuf::from(p.to_string())).collect();
            if !paths.is_empty() {
                chosen(paths);
            }
        }
        ctx.request_repaint();
    });
    panel.beginWithCompletionHandler(&handler);
    true
}

/// Where the pointer is over the window, in egui's points, while files are dragged from
/// the Finder: winit sends no pointer moves during such a drag (it has no
/// `draggingUpdated:`), so egui's pointer stays where it was before. Nothing when the
/// pointer is over another window, of Moody's or not.
pub(crate) fn pointer_in_window(ctx: &egui::Context) -> Option<egui::Pos2> {
    let mtm = MainThreadMarker::new()?;
    let at = NSEvent::mouseLocation();
    let number = NSWindow::windowNumberAtPoint_belowWindowWithWindowNumber(at, 0, mtm);
    let window = NSApplication::sharedApplication(mtm).windowWithWindowNumber(number)?;
    let size = window.contentView()?.frame().size;
    // A window's own points run up from its bottom left; egui's down from its top left.
    let p = window.convertPointFromScreen(at);
    let zoom = ctx.zoom_factor();
    // Only the window egui draws in, not a plug-in's editor: the one of egui's size.
    let screen = ctx.viewport_rect();
    let ours =
        (screen.width() - size.width as f32 / zoom).abs() < 2.0 && (screen.height() - size.height as f32 / zoom).abs() < 2.0;
    ours.then(|| egui::pos2(p.x as f32 / zoom, (size.height - p.y) as f32 / zoom))
}

//! moody-plugins' integration tests, in one binary: each file a module. The editor tests
//! need the main thread and are a binary of their own (`tests/editor.rs`).

// Any allocation inside `assert_no_alloc` aborts the test run: see `no_alloc` and
// `engine_no_alloc`. The check is per thread, so other tests allocate freely.
#[global_allocator]
static ALLOC: assert_no_alloc::AllocDisabler = assert_no_alloc::AllocDisabler;

mod board;
mod common;

mod automation;
mod engine_no_alloc;
mod formats;
// Plug-ins are hosted in helper processes on macOS only so far.
#[cfg(target_os = "macos")]
mod helper;
#[cfg(target_os = "macos")]
mod helper_editor;
#[cfg(target_os = "macos")]
mod helper_reload;
#[cfg(target_os = "macos")]
mod helper_render;
#[cfg(target_os = "macos")]
mod helper_workgroup;
mod host;
mod inplace;
mod instruments;
mod loading;
mod no_alloc;
mod project;
mod render;
mod scan;
mod strict;
mod vst3;

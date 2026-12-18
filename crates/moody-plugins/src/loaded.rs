//! A plug-in library loaded once per process and shared by every plug-in made from it.
//! CLAP's `init`/`deinit` and VST3's entry and exit must not overlap: a second plug-in of a
//! library being unloaded must wait for the unload and then load it afresh. So the last
//! user lets go under the same lock a load is made under, and the unload runs there.

use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// The libraries loaded, with the path each was loaded from.
pub(crate) type Cache<T> = Mutex<Vec<(PathBuf, Arc<T>)>>;

/// A user of a loaded library. The library's own `Drop` (its deinit or exit) runs when the
/// last one is dropped, under the cache's lock.
pub(crate) struct Loaded<T: 'static> {
    held: Option<Arc<T>>,
    cache: &'static Cache<T>,
}

impl<T> Loaded<T> {
    /// The library at `path` as loaded already, or loaded now by `load`.
    pub fn open<E>(cache: &'static Cache<T>, path: &Path, load: impl FnOnce(&Path) -> Result<T, E>) -> Result<Self, E> {
        let mut loaded = cache.lock().unwrap_or_else(|e| e.into_inner());
        let held = match loaded.iter().find(|(p, _)| p == path) {
            Some((_, held)) => held.clone(),
            None => {
                let held = Arc::new(load(path)?);
                loaded.push((path.to_owned(), held.clone()));
                held
            }
        };
        Ok(Loaded { held: Some(held), cache })
    }

    /// Whether the library at `path` is loaded.
    #[cfg(test)]
    pub fn is_loaded(cache: &'static Cache<T>, path: &Path) -> bool {
        cache.lock().unwrap_or_else(|e| e.into_inner()).iter().any(|(p, _)| p == path)
    }
}

impl<T> Clone for Loaded<T> {
    fn clone(&self) -> Self {
        // No lock: a clone is made from a user, so the library is not being let go.
        Loaded { held: self.held.clone(), cache: self.cache }
    }
}

impl<T> Deref for Loaded<T> {
    type Target = T;
    fn deref(&self) -> &T {
        self.held.as_ref().expect("held until dropped")
    }
}

impl<T> Drop for Loaded<T> {
    fn drop(&mut self) {
        let Some(held) = self.held.take() else { return };
        let mut loaded = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        // This user and the cache: the last user is letting go.
        if Arc::strong_count(&held) == 2 {
            loaded.retain(|(_, other)| !Arc::ptr_eq(other, &held));
        }
        // The unload, when it is one, runs here under the lock.
        drop(held);
        drop(loaded);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

    static LOADS: AtomicUsize = AtomicUsize::new(0);
    static UNLOADS: AtomicUsize = AtomicUsize::new(0);
    static CACHE: Cache<Lib> = Mutex::new(Vec::new());

    struct Lib;

    impl Drop for Lib {
        fn drop(&mut self) {
            // A load must not start while this runs: it waits on the lock held here.
            std::thread::sleep(std::time::Duration::from_millis(20));
            UNLOADS.fetch_add(1, SeqCst);
        }
    }

    fn load(_: &Path) -> Result<Lib, ()> {
        assert_eq!(LOADS.load(SeqCst), UNLOADS.load(SeqCst), "loaded while an earlier load was still loaded");
        LOADS.fetch_add(1, SeqCst);
        Ok(Lib)
    }

    #[test]
    fn a_library_is_loaded_once_while_used_and_never_again_before_its_unload_is_done() {
        let path = Path::new("/plug-ins/one.clap");
        let first = Loaded::open(&CACHE, path, load).unwrap();
        let second = Loaded::open(&CACHE, path, load).unwrap();
        assert_eq!(LOADS.load(SeqCst), 1, "the second shares the first's");
        drop(first);
        assert!(Loaded::is_loaded(&CACHE, path));
        // The last user lets go on one thread while another opens it again.
        let letting_go = std::thread::spawn(move || drop(second));
        for _ in 0..20 {
            let again = Loaded::open(&CACHE, path, load).unwrap();
            drop(again);
        }
        letting_go.join().unwrap();
        assert_eq!(LOADS.load(SeqCst), UNLOADS.load(SeqCst));
        assert!(!Loaded::is_loaded(&CACHE, path));
    }
}

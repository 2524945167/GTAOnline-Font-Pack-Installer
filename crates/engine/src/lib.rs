//! Kit configuration, virtual file system, and archive composition.
//! May depend on fontkit.

pub mod baseline;
pub mod compose;
pub mod kit;
pub mod ops;
pub mod vfs;

mod cache {
    //! Content-addressed disk cache.
}

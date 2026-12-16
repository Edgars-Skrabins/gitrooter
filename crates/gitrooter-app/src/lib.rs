mod clone_destination;
mod clone_error;
mod clone_service;
mod clone_source;
pub mod diff_view;
pub mod gallery;
pub mod logging;
pub mod tasks;
mod window_geometry;
pub mod window_state_store;

pub use clone_destination::unique_destination;
pub use clone_error::CloneError;
pub use clone_service::{CloneRequest, CloneService};
pub use clone_source::CloneSource;

slint::include_modules!();

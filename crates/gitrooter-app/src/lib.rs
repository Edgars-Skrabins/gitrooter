pub mod accounts;
pub mod app_context;
mod clone_destination;
mod clone_error;
mod clone_service;
mod clone_source;
mod code_fonts;
pub mod diff_view;
pub mod gallery;
mod github_address;
mod initials;
pub mod launch_arguments;
pub mod logging;
mod markdown;
mod model_index;
mod natural_order;
mod path_display;
mod relative_time;
mod requests;
#[cfg(windows)]
pub mod search_path;
pub mod single_instance;
mod tab_window;
pub mod tasks;
pub mod theme;
mod trust_question;
mod updates;
mod window_geometry;
mod window_registry;
pub mod window_state_store;
pub mod windows;

pub use app_context::AppContext;
pub use clone_destination::{create_destination, unique_destination};
pub use clone_error::CloneError;
pub use clone_service::{CloneRequest, CloneService, ClonedRepository};
pub use clone_source::CloneSource;

slint::include_modules!();

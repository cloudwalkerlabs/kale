//! iOS backend built on UIKit.
//!
//! Rust owns real `UIView`s and signals call their setters directly. The app
//! uses the scene-based lifecycle with two Rust-defined Objective-C classes,
//! `KaleAppDelegate` and `KaleSceneDelegate`; see [`run_app`].

mod app;
mod inter_app;
mod ui;

pub use app::{run_app, run_app_reconnectable, run_app_with_state};
#[cfg(feature = "test-utils")]
#[doc(hidden)]
pub use inter_app::build_subject_activity_items as __build_subject_activity_items;
pub use inter_app::{SubjectShareActivity, share_with_subject};
pub use ui::window::{MountedView, mount_view};
pub use ui::*;

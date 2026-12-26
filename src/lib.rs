//! Portable inventory, analysis and change tracking. Platform adapters own
//! OS access. Inventory collection never changes services or scheduled work.
pub mod analysis;
pub mod changes;
pub mod dependency;
pub mod interaction;
pub mod investigation;
pub mod launch;
pub mod model;
pub mod settings;
pub mod store;
pub mod task_xml;
pub mod updates;
pub mod usage;

#[cfg(target_os = "linux")]
pub mod linux;
#[cfg(windows)]
pub mod native;

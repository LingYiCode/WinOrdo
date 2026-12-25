//! Portable inventory, analysis and change tracking. Only the Windows adapter
//! owns OS handles. No operation is executed when an inventory is constructed.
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

#[cfg(windows)]
pub mod native;

//! What the Nextcloud service and its clients share: the model (folder
//! pairs, per-path states, the account), the config, the socket protocol,
//! conflict names, paths and how the service is started. nextcloudcmd and
//! the server's APIs are the service's business.

pub mod config;
pub mod conflict;
pub mod launch;
pub mod model;
pub mod paths;
pub mod protocol;

pub use config::Config;
pub use model::{FolderState, NextcloudState, PairState, PathState};

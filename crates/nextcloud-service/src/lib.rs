//! The Nextcloud service: the sync engine driving nextcloudcmd (`engine`),
//! the server's APIs (`nc`, over the `http` port), the shared account
//! (`account`), the socket service (`service`) and the CLI (`cli`).

pub mod account;
pub mod cli;
pub mod engine;
pub mod http;
pub mod nc;
pub mod push;
pub mod service;
pub mod store;
pub mod tls;
pub mod trash;

#[cfg(test)]
mod tests;

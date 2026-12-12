//! `/v1` API surface (SPEC §6.5): render, catalogue, keys, account, OAuth,
//! webhooks. One module per resource below; this file exposes them.

pub mod account;
pub mod analytics;
pub mod audit;
pub mod dashboard;
pub mod images;
pub mod keys;
pub mod oauth;
pub mod pack;
pub mod render;
pub mod renders;
pub mod templates;
pub mod webhooks;

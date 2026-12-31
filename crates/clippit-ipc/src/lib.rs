pub mod client;
pub mod protocol;
pub mod secret;
pub mod server;
mod transport;

pub use client::IpcClient;
pub use protocol::{
    vault_code, ContentType, HistoryEntry, IpcMessage, IpcResponse, VaultCandidate, VaultFailure,
    VaultItemMeta, VaultState,
};
pub use secret::Secret;
pub use server::IpcServer;

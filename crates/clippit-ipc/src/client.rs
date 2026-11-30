use anyhow::{Context, Result};
use interprocess::local_socket::prelude::LocalSocketStream;
use interprocess::local_socket::traits::Stream;
use interprocess::local_socket::{GenericNamespaced, ToNsName};
use std::io::{BufRead, BufReader, Write};
use zeroize::Zeroizing;

use crate::protocol::{
    socket_path, IpcMessage, IpcResponse, VaultCandidate, VaultFailure, VaultItemMeta, VaultState,
};
use crate::secret::Secret;

pub struct IpcClient;

impl IpcClient {
    pub fn send_message(message: IpcMessage) -> Result<IpcResponse> {
        Self::send_message_to(&socket_path(), message)
    }

    /// Como `send_message`, mas num socket escolhido (os testes usam um nome só deles).
    pub fn send_message_to(path: &str, message: IpcMessage) -> Result<IpcResponse> {
        let name = path
            .to_ns_name::<GenericNamespaced>()
            .context("socket path inválido para IPC")?;
        let mut stream = LocalSocketStream::connect(name)
            .context("Failed to connect to daemon. Is clippit-daemon running?")?;

        // O pedido e a resposta podem carregar senha/segredo: as cópias em texto são zeradas ao sair de escopo.
        let message_json = Zeroizing::new(serde_json::to_string(&message)?);
        writeln!(stream, "{}", message_json.as_str())?;
        stream.flush()?;

        let mut reader = BufReader::new(&stream);
        let mut response_line = Zeroizing::new(String::new());
        reader.read_line(&mut response_line)?;

        let response: IpcResponse =
            serde_json::from_str(&response_line).context("Failed to deserialize response")?;

        Ok(response)
    }

    pub fn ping() -> Result<()> {
        match Self::send_message(IpcMessage::Ping)? {
            IpcResponse::Pong => Ok(()),
            _ => Err(anyhow::anyhow!("Unexpected response to ping")),
        }
    }

    pub fn query_history(limit: usize) -> Result<Vec<crate::protocol::HistoryEntry>> {
        match Self::send_message(IpcMessage::QueryHistory { limit })? {
            IpcResponse::HistoryResponse { entries } => Ok(entries),
            IpcResponse::Error { message } => Err(anyhow::anyhow!("Server error: {}", message)),
            _ => Err(anyhow::anyhow!("Unexpected response")),
        }
    }

    /// Query history metadata without loading image data (optimized for listing)
    pub fn query_history_metadata(limit: usize) -> Result<Vec<crate::protocol::HistoryEntry>> {
        match Self::send_message(IpcMessage::QueryHistoryMetadata { limit, offset: 0 })? {
            IpcResponse::HistoryMetadataResponse { entries } => Ok(entries),
            IpcResponse::Error { message } => Err(anyhow::anyhow!("Server error: {}", message)),
            _ => Err(anyhow::anyhow!("Unexpected response")),
        }
    }

    /// Query history metadata with offset (for infinite scroll)
    pub fn query_history_metadata_with_offset(
        limit: usize,
        offset: usize,
    ) -> Result<Vec<crate::protocol::HistoryEntry>> {
        match Self::send_message(IpcMessage::QueryHistoryMetadata { limit, offset })? {
            IpcResponse::HistoryMetadataResponse { entries } => Ok(entries),
            IpcResponse::Error { message } => Err(anyhow::anyhow!("Server error: {}", message)),
            _ => Err(anyhow::anyhow!("Unexpected response")),
        }
    }

    /// Search history (NO LIMIT - searches ALL entries in database)
    pub fn search_history(query: String) -> Result<Vec<crate::protocol::HistoryEntry>> {
        match Self::send_message(IpcMessage::SearchHistory { query })? {
            IpcResponse::SearchHistoryResponse { entries } => Ok(entries),
            IpcResponse::Error { message } => Err(anyhow::anyhow!("Server error: {}", message)),
            _ => Err(anyhow::anyhow!("Unexpected response")),
        }
    }

    /// Search history with limit (optimized for UI)
    pub fn search_history_with_limit(
        query: String,
        limit: usize,
    ) -> Result<Vec<crate::protocol::HistoryEntry>> {
        match Self::send_message(IpcMessage::SearchHistoryWithLimit { query, limit })? {
            IpcResponse::SearchHistoryWithLimitResponse { entries } => Ok(entries),
            IpcResponse::Error { message } => Err(anyhow::anyhow!("Server error: {}", message)),
            _ => Err(anyhow::anyhow!("Unexpected response")),
        }
    }

    /// Get full data for a specific entry by ID (loads image data on-demand)
    pub fn get_entry_data(id: i64) -> Result<crate::protocol::HistoryEntry> {
        match Self::send_message(IpcMessage::GetEntryData { id })? {
            IpcResponse::EntryDataResponse { entry } => Ok(entry),
            IpcResponse::Error { message } => Err(anyhow::anyhow!("Server error: {}", message)),
            _ => Err(anyhow::anyhow!("Unexpected response")),
        }
    }

    pub fn select_item(id: i64) -> Result<()> {
        match Self::send_message(IpcMessage::SelectItem { id })? {
            IpcResponse::Ok => Ok(()),
            IpcResponse::Error { message } => Err(anyhow::anyhow!("Server error: {}", message)),
            _ => Err(anyhow::anyhow!("Unexpected response")),
        }
    }

    // ========== AUTOCOMPLETE GLOBAL METHODS ==========

    /// Request autocomplete suggestions
    pub fn request_autocomplete_suggestions(
        partial_word: String,
        context: crate::protocol::AppContext,
        max_results: usize,
    ) -> Result<Vec<crate::protocol::Suggestion>> {
        match Self::send_message(IpcMessage::RequestAutocompleteSuggestions {
            partial_word,
            context,
            max_results,
        })? {
            IpcResponse::AutocompleteSuggestions { suggestions, .. } => Ok(suggestions),
            IpcResponse::Error { message } => Err(anyhow::anyhow!("Server error: {}", message)),
            _ => Err(anyhow::anyhow!("Unexpected response")),
        }
    }

    /// Accept a suggestion (for tracking/learning)
    pub fn accept_suggestion(suggestion: String, partial_word: String) -> Result<()> {
        match Self::send_message(IpcMessage::AcceptSuggestion {
            suggestion,
            partial_word,
        })? {
            IpcResponse::SuggestionAccepted => Ok(()),
            IpcResponse::Ok => Ok(()),
            IpcResponse::Error { message } => Err(anyhow::anyhow!("Server error: {}", message)),
            _ => Err(anyhow::anyhow!("Unexpected response")),
        }
    }

    // ========== COFRE (PR E) ==========
    // Erros do cofre voltam como `VaultFailure` dentro do `anyhow::Error`: `err.downcast_ref::<VaultFailure>()`.

    fn vault_pedido(message: IpcMessage) -> Result<IpcResponse> {
        match Self::send_message(message)? {
            IpcResponse::VaultError { code, message } => Err(VaultFailure { code, message }.into()),
            IpcResponse::Error { message } => Err(anyhow::anyhow!("Server error: {}", message)),
            outra => Ok(outra),
        }
    }

    fn vault_estado(resposta: IpcResponse) -> Result<VaultState> {
        VaultState::from_response(resposta).ok_or_else(|| anyhow::anyhow!("Unexpected response"))
    }

    pub fn vault_status() -> Result<VaultState> {
        Self::vault_estado(Self::vault_pedido(IpcMessage::VaultStatus)?)
    }

    pub fn vault_create(passphrase: Secret) -> Result<VaultState> {
        Self::vault_estado(Self::vault_pedido(IpcMessage::VaultCreate { passphrase })?)
    }

    pub fn vault_unlock(passphrase: Secret) -> Result<VaultState> {
        Self::vault_estado(Self::vault_pedido(IpcMessage::VaultUnlock { passphrase })?)
    }

    pub fn vault_lock() -> Result<VaultState> {
        Self::vault_estado(Self::vault_pedido(IpcMessage::VaultLock)?)
    }

    pub fn vault_list() -> Result<Vec<VaultItemMeta>> {
        match Self::vault_pedido(IpcMessage::VaultList)? {
            IpcResponse::VaultItems { items } => Ok(items),
            _ => Err(anyhow::anyhow!("Unexpected response")),
        }
    }

    /// Devolve (rótulo, texto) do item.
    pub fn vault_get(id: &str) -> Result<(String, Secret)> {
        match Self::vault_pedido(IpcMessage::VaultGet { id: id.to_string() })? {
            IpcResponse::VaultItem { label, text, .. } => Ok((label, text)),
            _ => Err(anyhow::anyhow!("Unexpected response")),
        }
    }

    /// Devolve (id, já existia).
    pub fn vault_add_text(text: Secret, label: &str, origin: &str) -> Result<(String, bool)> {
        match Self::vault_pedido(IpcMessage::VaultAddText {
            text,
            label: label.to_string(),
            origin: origin.to_string(),
        })? {
            IpcResponse::VaultAdded { id, duplicate } => Ok((id, duplicate)),
            _ => Err(anyhow::anyhow!("Unexpected response")),
        }
    }

    fn vault_feito(message: IpcMessage) -> Result<()> {
        match Self::vault_pedido(message)? {
            IpcResponse::VaultDone | IpcResponse::Ok => Ok(()),
            _ => Err(anyhow::anyhow!("Unexpected response")),
        }
    }

    pub fn vault_remove(id: &str) -> Result<()> {
        Self::vault_feito(IpcMessage::VaultRemove { id: id.to_string() })
    }

    pub fn vault_rename(id: &str, label: &str) -> Result<()> {
        Self::vault_feito(IpcMessage::VaultRename {
            id: id.to_string(),
            label: label.to_string(),
        })
    }

    pub fn vault_change_passphrase(current: Secret, new: Secret) -> Result<()> {
        Self::vault_feito(IpcMessage::VaultChangePassphrase { current, new })
    }

    pub fn vault_export(path: &str, passphrase: Secret) -> Result<()> {
        Self::vault_feito(IpcMessage::VaultExport {
            path: path.to_string(),
            passphrase,
        })
    }

    /// Itens do histórico e dos fixados que parecem segredo (só prévia mascarada). Não precisa de senha.
    pub fn vault_candidates() -> Result<Vec<VaultCandidate>> {
        match Self::vault_pedido(IpcMessage::VaultCandidates)? {
            IpcResponse::VaultCandidatesResponse { items } => Ok(items),
            _ => Err(anyhow::anyhow!("Unexpected response")),
        }
    }

    /// Devolve (adicionados, ignorados por já existirem).
    pub fn vault_import(path: &str, passphrase: Secret) -> Result<(usize, usize)> {
        match Self::vault_pedido(IpcMessage::VaultImport {
            path: path.to_string(),
            passphrase,
        })? {
            IpcResponse::VaultImported { added, skipped } => Ok((added, skipped)),
            _ => Err(anyhow::anyhow!("Unexpected response")),
        }
    }
}

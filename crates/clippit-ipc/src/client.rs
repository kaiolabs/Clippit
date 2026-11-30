use anyhow::{anyhow, Context, Result};
use interprocess::local_socket::prelude::LocalSocketStream;
use interprocess::local_socket::traits::{Stream, StreamCommon as _};
use interprocess::local_socket::{GenericNamespaced, ToNsName};
use std::io::{BufRead, BufReader, Read, Write};
use std::time::Duration;
use zeroize::Zeroizing;

use crate::protocol::{
    socket_path, IpcMessage, IpcResponse, VaultCandidate, VaultFailure, VaultItemMeta, VaultState,
};
use crate::secret::Secret;

/// Quanto esperamos o daemon calado. Destravar o cofre leva segundos (Argon2id), mas um daemon parado não pode
/// prender para sempre a janela ou a thread que fez o pedido.
const RESPOSTA_TIMEOUT: Duration = Duration::from_secs(60);

/// Quanto esperamos para entregar o pedido.
const ENVIO_TIMEOUT: Duration = Duration::from_secs(10);

/// Maior resposta aceita. Uma lista do histórico com imagens é grande, mas uma linha sem fim (par defeituoso ou
/// malicioso) não pode encher a memória do cliente.
pub const MAX_RESPONSE_BYTES: u64 = 256 * 1024 * 1024;

pub struct IpcClient;

/// Confere de quem é o processo que atende o socket (Linux: as credenciais de quem fez o `listen`).
fn conferir_dono(stream: &LocalSocketStream, esperado: u32) -> Result<()> {
    let creds = stream
        .peer_creds()
        .context("Não consegui conferir quem atende o socket do Clippit; não enviei nada")?;
    match creds.euid() {
        Some(uid) if uid == esperado => Ok(()),
        Some(_) => Err(anyhow!(
            "O socket do Clippit está nas mãos de outro usuário; não enviei nada"
        )),
        None => Err(anyhow!(
            "O sistema não disse quem atende o socket do Clippit; não enviei nada"
        )),
    }
}

impl IpcClient {
    pub fn send_message(message: IpcMessage) -> Result<IpcResponse> {
        Self::send_message_to(&socket_path(), message)
    }

    /// Como `send_message`, mas num socket escolhido (os testes usam um nome só deles).
    pub fn send_message_to(path: &str, message: IpcMessage) -> Result<IpcResponse> {
        // SAFETY: geteuid não tem pré-condições nem falha.
        let eu = unsafe { libc::geteuid() };
        Self::enviar(path, message, eu, RESPOSTA_TIMEOUT, MAX_RESPONSE_BYTES)
    }

    /// `send_message_to` com o que normalmente é fixo: quem precisa estar do outro lado, quanto esperar e o tamanho
    /// máximo da resposta. Os testes mudam esses valores (não dá para subir um processo de outro usuário, nem esperar
    /// um minuto, nem receber 256 MiB).
    fn enviar(
        path: &str,
        message: IpcMessage,
        dono_esperado: u32,
        espera_resposta: Duration,
        max_resposta: u64,
    ) -> Result<IpcResponse> {
        let name = path
            .to_ns_name::<GenericNamespaced>()
            .context("socket path inválido para IPC")?;
        let mut stream = LocalSocketStream::connect(name)
            .context("Failed to connect to daemon. Is clippit-daemon running?")?;

        // O nome do socket é "abstrato" e não tem permissão de arquivo: qualquer usuário da máquina pode ocupá-lo
        // antes do daemon. O pedido carrega senha e segredo, então só segue se do outro lado estiver o mesmo usuário.
        conferir_dono(&stream, dono_esperado)?;

        stream.set_send_timeout(Some(ENVIO_TIMEOUT))?;
        stream.set_recv_timeout(Some(espera_resposta))?;

        // O pedido e a resposta podem carregar senha/segredo: as cópias em texto são zeradas ao sair de escopo.
        let message_json = Zeroizing::new(serde_json::to_string(&message)?);
        writeln!(stream, "{}", message_json.as_str())?;
        stream.flush()?;

        let mut response_line = Zeroizing::new(String::new());
        {
            let mut reader = BufReader::new((&stream).take(max_resposta));
            reader
                .read_line(&mut response_line)
                .context("O daemon não respondeu (tempo esgotado ou conexão interrompida)")?;
        }
        if !response_line.ends_with('\n') && response_line.len() as u64 >= max_resposta {
            return Err(anyhow!("A resposta do daemon passou do limite aceito"));
        }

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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::IpcServer;
    use interprocess::local_socket::traits::Listener as _;
    use interprocess::local_socket::ListenerOptions;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    use std::time::Instant;

    static CONTADOR: AtomicUsize = AtomicUsize::new(0);

    /// Nome único por teste: nunca o socket de verdade do daemon do usuário.
    fn nome_unico() -> String {
        format!(
            "/tmp/clippit-teste-ipc-cliente-{}-{}.sock",
            std::process::id(),
            CONTADOR.fetch_add(1, Ordering::SeqCst)
        )
    }

    fn eu() -> u32 {
        // SAFETY: geteuid não tem pré-condições nem falha.
        unsafe { libc::geteuid() }
    }

    /// Servidor de verdade que conta quantos pedidos chegaram até a função de atendimento.
    fn subir_contando(nome: &str) -> Arc<AtomicUsize> {
        let chegaram = Arc::new(AtomicUsize::new(0));
        let contador = Arc::clone(&chegaram);
        let server = IpcServer::new(Box::new(move |_| {
            contador.fetch_add(1, Ordering::SeqCst);
            IpcResponse::Pong
        }))
        .with_path(nome);
        let listener = server.bind().expect("bind");
        std::thread::spawn(move || {
            let _ = server.serve(listener);
        });
        chegaram
    }

    /// Socket que atende UMA conexão como o teste mandar (daemon travado, defeituoso ou malicioso).
    fn servidor_falso(nome: &str, atender: impl FnOnce(LocalSocketStream) + Send + 'static) {
        let name = nome.to_ns_name::<GenericNamespaced>().expect("nome");
        let listener = ListenerOptions::new()
            .name(name)
            .create_sync()
            .expect("bind do servidor falso");
        std::thread::spawn(move || {
            if let Ok(stream) = listener.accept() {
                atender(stream);
            }
        });
    }

    #[test]
    fn nao_manda_nada_a_quem_nao_e_o_dono() {
        let nome = nome_unico();
        let chegaram = subir_contando(&nome);

        let r = IpcClient::enviar(
            &nome,
            IpcMessage::Ping,
            eu().wrapping_add(1),
            RESPOSTA_TIMEOUT,
            MAX_RESPONSE_BYTES,
        );
        let msg = format!("{:#}", r.expect_err("devia recusar"));
        assert!(msg.contains("não enviei nada"), "{msg}");

        // O servidor atende uma conexão por vez, na ordem: quando o pedido legítimo volta, a recusada já foi vista.
        assert!(matches!(
            IpcClient::send_message_to(&nome, IpcMessage::Ping),
            Ok(IpcResponse::Pong)
        ));
        assert_eq!(
            chegaram.load(Ordering::SeqCst),
            1,
            "o pedido da conexão recusada não podia ter chegado ao servidor"
        );
    }

    #[test]
    fn daemon_calado_estoura_o_tempo() {
        let nome = nome_unico();
        servidor_falso(&nome, |stream| {
            // Aceita e não diz nada, como um daemon travado.
            std::thread::sleep(Duration::from_secs(5));
            drop(stream);
        });

        let inicio = Instant::now();
        let r = IpcClient::enviar(
            &nome,
            IpcMessage::Ping,
            eu(),
            Duration::from_millis(300),
            MAX_RESPONSE_BYTES,
        );
        assert!(r.is_err(), "um daemon calado não pode dar resposta");
        assert!(
            inicio.elapsed() < Duration::from_secs(4),
            "esperou {:?}",
            inicio.elapsed()
        );
    }

    #[test]
    fn resposta_sem_fim_e_cortada_no_limite() {
        let nome = nome_unico();
        servidor_falso(&nome, |mut stream| {
            // Lê o pedido e responde só com lixo, sem quebra de linha e muito acima do limite do teste.
            let mut pedido = String::new();
            let _ = BufReader::new(&stream).read_line(&mut pedido);
            let lixo = vec![b'a'; 64 * 1024];
            for _ in 0..64 {
                if stream.write_all(&lixo).is_err() {
                    break;
                }
            }
            // Segue com a conexão aberta: quem só desiste no fim da linha (ou do tempo) fica esperando aqui.
            std::thread::sleep(Duration::from_secs(3));
        });

        let r = IpcClient::enviar(
            &nome,
            IpcMessage::Ping,
            eu(),
            Duration::from_secs(1),
            100 * 1024,
        );
        let msg = format!("{:#}", r.expect_err("devia recusar a resposta"));
        assert!(msg.contains("passou do limite"), "{msg}");
    }

    // Conferido na compilação: destravar o cofre leva segundos e uma lista com imagens passa de dezenas de MiB.
    // Baixar estes valores sem querer quebraria o uso normal.
    const _: () = {
        assert!(RESPOSTA_TIMEOUT.as_secs() >= 30);
        assert!(MAX_RESPONSE_BYTES >= 64 * 1024 * 1024);
    };
}

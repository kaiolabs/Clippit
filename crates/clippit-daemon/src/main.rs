mod capture;
#[cfg(target_os = "linux")]
mod clipboard_meta;
mod cofre;
mod config_cache;
#[cfg(target_os = "linux")]
mod hotkey;
#[cfg(target_os = "linux")]
mod image_seen;
#[cfg(target_os = "linux")]
mod monitor;
#[cfg(target_os = "linux")]
mod ocr_processor;
mod privacy_gate;
mod retention;
#[cfg(target_os = "linux")]
mod retry;
mod rules_cache;
#[cfg(target_os = "linux")]
mod x11_selection;

use anyhow::Result;
use clippit_core::HistoryManager;
use clippit_ipc::{ContentType, HistoryEntry, IpcMessage, IpcResponse, IpcServer};
use std::sync::{Arc, Mutex};
use tracing::{error, info};

#[tokio::main]
async fn main() -> Result<()> {
    // Check for --version flag
    let args: Vec<String> = std::env::args().collect();
    if args.len() > 1 && (args[1] == "--version" || args[1] == "-v") {
        println!("clippit-daemon {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }

    // Initialize logging
    tracing_subscriber::fmt()
        .with_env_filter("clippit_daemon=info")
        .init();

    // Aplica a proteção disponível na plataforma antes de carregar dados sensíveis.
    cofre::proteger_memoria_do_processo();

    info!("Starting Clippit daemon v{}...", env!("CARGO_PKG_VERSION"));

    if let Err(e) = retention::aplicar_auto_delete() {
        error!("Retenção na inicialização: {}", e);
    }

    let _retention_hourly = tokio::spawn(async {
        let mut interval = tokio::time::interval(std::time::Duration::from_secs(3600));
        interval.tick().await;
        loop {
            interval.tick().await;
            if let Err(e) = retention::aplicar_auto_delete() {
                error!("Retenção periódica: {}", e);
            }
        }
    });

    let cfg = clippit_core::Config::load()?;
    let data_dir = clippit_core::paths::data_dir();
    clippit_core::privacy::criar_pasta_privada(&data_dir)?;
    let db_path = data_dir.join("history.db");
    let history_manager = Arc::new(Mutex::new(HistoryManager::new(
        db_path.clone(),
        cfg.general.max_history_items,
    )?));
    restringir_permissoes_dos_dados(&db_path);

    tokio::spawn(async move {
        use tokio::signal::unix::{signal, SignalKind};
        let mut term = signal(SignalKind::terminate()).expect("SIGTERM handler");
        let mut int = signal(SignalKind::interrupt()).expect("SIGINT handler");
        tokio::select! {
            _ = term.recv() => {}
            _ = int.recv() => {}
        }
        if let Err(e) = retention::limpar_historico_nao_fixado() {
            error!("Limpeza ao sair: {}", e);
        }
        std::process::exit(0);
    });

    #[cfg(target_os = "linux")]
    iniciar_integracao_linux(&history_manager);
    #[cfg(target_os = "macos")]
    info!("macOS: clipboard e atalhos pertencem ao aplicativo nativo");

    // Clone for IPC server
    let history_clone = Arc::clone(&history_manager);

    // Cofre do histórico: a chave só existe na memória deste processo e some ao travar.
    let cofre = Arc::new(cofre::CofreServico::novo(Arc::clone(&history_manager)));
    cofre::iniciar_trava_automatica(Arc::clone(&cofre));
    let capture = Mutex::new(capture::CaptureService::new(
        Arc::clone(&history_manager),
        data_dir.join("images"),
    ));

    // Start IPC server
    let server = IpcServer::new(Box::new(move |message| {
        handle_ipc_message(message, &history_clone, &cofre, &capture)
    }));

    // Sem o socket o painel, o cofre e o launcher ficam sem daemon, e quem ocupou o nome (outra instância ou um
    // programa de outro usuário) passa a receber os pedidos deles. Seguir só com o monitor do clipboard esconderia o
    // problema: sai com erro e deixa o systemd tentar de novo, como o monitor faz.
    let listener = match server.bind() {
        Ok(listener) => listener,
        Err(e) => {
            error!("FATAL: IPC server could not start: {:#}", e);
            error!("Another process may be using the Clippit socket; exiting so systemd can restart the service");
            std::process::exit(1);
        }
    };

    info!("All components started successfully");

    // Run IPC server (blocks)
    if let Err(e) = server.serve(listener) {
        error!("IPC server error: {}", e);
    }

    Ok(())
}

#[cfg(target_os = "linux")]
fn iniciar_integracao_linux(history_manager: &Arc<Mutex<HistoryManager>>) {
    let history = Arc::clone(history_manager);
    tokio::spawn(async move {
        if let Err(e) = monitor::start_monitor(history).await {
            error!("FATAL: Clipboard monitor failed: {}", e);
            std::process::exit(1);
        }
    });
    let history = Arc::clone(history_manager);
    tokio::spawn(async move {
        if let Err(e) = hotkey::start_hotkey_handler(history).await {
            error!("Hotkey handler error: {}", e);
        }
    });
}

fn handle_ipc_message(
    message: IpcMessage,
    history_manager: &Arc<Mutex<HistoryManager>>,
    cofre: &Arc<cofre::CofreServico>,
    capture: &Mutex<capture::CaptureService>,
) -> IpcResponse {
    match message {
        mensagem if mensagem.is_vault() => cofre.tratar(mensagem),

        IpcMessage::Ping => IpcResponse::Pong,
        IpcMessage::CaptureClipboard { capture: snapshot } => match capture.lock() {
            Ok(mut service) => service.capture(snapshot),
            Err(_) => IpcResponse::Error {
                message: "Serviço de captura indisponível.".into(),
            },
        },
        IpcMessage::GetCaptureOptions => match capture.lock() {
            Ok(mut service) => service.options(),
            Err(_) => IpcResponse::Error {
                message: "Serviço de captura indisponível.".into(),
            },
        },
        IpcMessage::DeleteHistoryItem { id } => {
            if id <= 0 {
                return IpcResponse::Error {
                    message: "Item inválido.".into(),
                };
            }
            let result = history_manager
                .lock()
                .map_err(|_| ())
                .and_then(|history| history.delete_by_id(id).map_err(|_| ()));
            match result {
                Ok(_) => {
                    if retention::reconciliar_vetores_derivados().is_err() {
                        error!("Não consegui reconciliar índice após exclusão");
                    }
                    IpcResponse::Ok
                }
                Err(_) => IpcResponse::Error {
                    message: "Não consegui excluir item.".into(),
                },
            }
        }

        IpcMessage::QueryHistory { limit } => {
            let manager = history_manager.lock().unwrap();
            match manager.get_recent(limit) {
                Ok(entries) => {
                    let ipc_entries: Vec<HistoryEntry> = entries
                        .into_iter()
                        .map(|e| HistoryEntry {
                            id: e.id,
                            content_type: match e.content_type {
                                clippit_core::ContentType::Text => ContentType::Text,
                                clippit_core::ContentType::Image => ContentType::Image,
                            },
                            content_text: e.content_text,
                            content_data: e.content_data,
                            image_path: e.image_path,
                            thumbnail_data: e.thumbnail_data,
                            image_width: e.image_width,
                            image_height: e.image_height,
                            ocr_text: e.ocr_text,
                            timestamp: e.timestamp,
                        })
                        .collect();
                    IpcResponse::HistoryResponse {
                        entries: ipc_entries,
                    }
                }
                Err(e) => IpcResponse::Error {
                    message: format!("Failed to get history: {}", e),
                },
            }
        }

        IpcMessage::QueryHistoryMetadata { limit, offset } => {
            let manager = history_manager.lock().unwrap();
            match manager.get_recent_metadata_with_offset(limit, offset) {
                Ok(entries) => {
                    let ipc_entries: Vec<HistoryEntry> = entries
                        .into_iter()
                        .map(|e| HistoryEntry {
                            id: e.id,
                            content_type: match e.content_type {
                                clippit_core::ContentType::Text => ContentType::Text,
                                clippit_core::ContentType::Image => ContentType::Image,
                            },
                            content_text: e.content_text,
                            content_data: e.content_data, // Already None for images from get_recent_metadata
                            image_path: e.image_path,     // Include image path
                            thumbnail_data: e.thumbnail_data, // Include thumbnail data
                            image_width: e.image_width,
                            image_height: e.image_height,
                            ocr_text: e.ocr_text,
                            timestamp: e.timestamp,
                        })
                        .collect();
                    info!(
                        "Returned {} metadata entries (images without data)",
                        ipc_entries.len()
                    );
                    IpcResponse::HistoryMetadataResponse {
                        entries: ipc_entries,
                    }
                }
                Err(e) => IpcResponse::Error {
                    message: format!("Failed to get history metadata: {}", e),
                },
            }
        }

        IpcMessage::SearchHistory { query } => {
            let manager = history_manager.lock().unwrap();
            // If query is empty, return recent entries (1000 = effectively all)
            let result = if query.trim().is_empty() {
                manager.get_recent(1000)
            } else {
                manager.search(&query)
            };

            match result {
                Ok(entries) => {
                    let ipc_entries: Vec<HistoryEntry> = entries
                        .into_iter()
                        .map(|e| HistoryEntry {
                            id: e.id,
                            content_type: match e.content_type {
                                clippit_core::ContentType::Text => ContentType::Text,
                                clippit_core::ContentType::Image => ContentType::Image,
                            },
                            content_text: e.content_text,
                            content_data: e.content_data,
                            image_path: e.image_path,
                            thumbnail_data: e.thumbnail_data,
                            image_width: e.image_width,
                            image_height: e.image_height,
                            ocr_text: e.ocr_text,
                            timestamp: e.timestamp,
                        })
                        .collect();
                    // Só a quantidade: o que foi buscado não vai para o log (o journal guarda mais que o histórico).
                    info!("Search returned {} results (NO LIMIT)", ipc_entries.len());
                    IpcResponse::SearchHistoryResponse {
                        entries: ipc_entries,
                    }
                }
                Err(e) => IpcResponse::Error {
                    message: format!("Failed to search history: {}", e),
                },
            }
        }

        IpcMessage::SearchHistoryWithLimit { query, limit } => {
            let manager = history_manager.lock().unwrap();
            // If query is empty, return recent entries
            let result = if query.trim().is_empty() {
                manager.get_recent(limit)
            } else {
                manager.search(&query)
            };

            match result {
                Ok(entries) => {
                    let ipc_entries: Vec<HistoryEntry> = entries
                        .into_iter()
                        .take(limit) // Limit results (for search case)
                        .map(|e| HistoryEntry {
                            id: e.id,
                            content_type: match e.content_type {
                                clippit_core::ContentType::Text => ContentType::Text,
                                clippit_core::ContentType::Image => ContentType::Image,
                            },
                            content_text: e.content_text,
                            content_data: e.content_data,
                            image_path: e.image_path,
                            thumbnail_data: e.thumbnail_data,
                            image_width: e.image_width,
                            image_height: e.image_height,
                            ocr_text: e.ocr_text,
                            timestamp: e.timestamp,
                        })
                        .collect();
                    info!(
                        "Search returned {} results (limited to {})",
                        ipc_entries.len(),
                        limit
                    );
                    IpcResponse::SearchHistoryWithLimitResponse {
                        entries: ipc_entries,
                    }
                }
                Err(e) => IpcResponse::Error {
                    message: format!("Failed to search history: {}", e),
                },
            }
        }

        IpcMessage::GetEntryData { id } => {
            let manager = history_manager.lock().unwrap();
            match manager.get_by_id(id) {
                Ok(Some(mut entry)) => {
                    info!("📦 Preparing response for entry {}", id);
                    info!("   Content type: {:?}", entry.content_type);

                    // If it's an image with a file path, read from disk
                    if matches!(entry.content_type, clippit_core::ContentType::Image) {
                        if let Some(ref path) = entry.image_path {
                            info!("📂 Reading image from file: {}", path);
                            match std::fs::read(path) {
                                Ok(data) => {
                                    info!(
                                        "✅ Read {} bytes ({:.2} MB) from disk",
                                        data.len(),
                                        data.len() as f64 / (1024.0 * 1024.0)
                                    );
                                    entry.content_data = Some(data);
                                }
                                Err(e) => {
                                    error!("❌ Failed to read image file: {}", e);
                                    // Return error if we can't read the file
                                    return IpcResponse::Error {
                                        message: format!("Failed to read image file: {}", e),
                                    };
                                }
                            }
                        }
                    }

                    if let Some(ref data) = entry.content_data {
                        info!(
                            "   Data size: {} bytes ({:.2} MB)",
                            data.len(),
                            data.len() as f64 / (1024.0 * 1024.0)
                        );
                    }

                    let ipc_entry = HistoryEntry {
                        id: entry.id,
                        content_type: match entry.content_type {
                            clippit_core::ContentType::Text => ContentType::Text,
                            clippit_core::ContentType::Image => ContentType::Image,
                        },
                        content_text: entry.content_text,
                        content_data: entry.content_data, // Full data included (backwards compat)
                        image_path: entry.image_path,     // Include image path
                        thumbnail_data: entry.thumbnail_data, // Include thumbnail data
                        image_width: entry.image_width,
                        image_height: entry.image_height,
                        ocr_text: entry.ocr_text,
                        timestamp: entry.timestamp,
                    };
                    info!("✅ Returned full data for entry {}", id);
                    IpcResponse::EntryDataResponse { entry: ipc_entry }
                }
                Ok(None) => IpcResponse::Error {
                    message: format!("Entry with id {} not found", id),
                },
                Err(e) => IpcResponse::Error {
                    message: format!("Failed to get entry: {}", e),
                },
            }
        }

        IpcMessage::SelectItem { id } => {
            let manager = history_manager.lock().unwrap();
            match manager.get_by_id(id) {
                Ok(Some(_entry)) => {
                    // Clipboard copy is handled by popup with arboard
                    info!("Item {} selected (clipboard copy handled by popup)", id);
                    IpcResponse::Ok
                }
                Ok(None) => IpcResponse::Error {
                    message: format!("Entry with id {} not found", id),
                },
                Err(e) => IpcResponse::Error {
                    message: format!("Failed to get entry: {}", e),
                },
            }
        }

        IpcMessage::ShowPopup => {
            // This is handled by the UI, daemon just acknowledges
            IpcResponse::Ok
        }

        // ========== AUTOCOMPLETE GLOBAL MESSAGES ==========
        IpcMessage::KeystrokeEvent { .. } => {
            // TODO: Processar keystroke event
            IpcResponse::Ok
        }

        IpcMessage::RequestAutocompleteSuggestions {
            partial_word,
            context,
            max_results,
        } => {
            // TODO: Usar typing_monitor para gerar sugestões
            // A palavra que está sendo digitada não vai para o log.
            info!(
                "Autocomplete request in {} (max: {})",
                context.app_name, max_results
            );
            IpcResponse::AutocompleteSuggestions {
                suggestions: vec![],
                query: partial_word,
            }
        }

        IpcMessage::AcceptSuggestion { .. } => {
            info!("Suggestion accepted");
            IpcResponse::SuggestionAccepted
        }

        IpcMessage::ShowAutocompletePopup { .. } => IpcResponse::Ok,
        IpcMessage::HideAutocompletePopup => IpcResponse::Ok,

        // O cofre é atendido na guarda do topo (`is_vault`); estas linhas só deixam o compilador conferir que
        // nenhuma mensagem nova fica sem tratamento.
        IpcMessage::VaultStatus
        | IpcMessage::VaultCreate { .. }
        | IpcMessage::VaultUnlock { .. }
        | IpcMessage::VaultLock
        | IpcMessage::VaultList
        | IpcMessage::VaultGet { .. }
        | IpcMessage::VaultAddText { .. }
        | IpcMessage::VaultRemove { .. }
        | IpcMessage::VaultRename { .. }
        | IpcMessage::VaultChangePassphrase { .. }
        | IpcMessage::VaultExport { .. }
        | IpcMessage::VaultImport { .. }
        | IpcMessage::VaultCandidates => IpcResponse::Error {
            message: "vault message not routed".to_string(),
        },
    }
}

/// Fecha o que já existia aberto demais (instalações antigas deixavam a pasta em 0775 e o banco em 0644).
fn restringir_permissoes_dos_dados(db_path: &std::path::Path) {
    let Some(pasta) = db_path.parent() else {
        return;
    };
    let r = clippit_core::privacy::restringir_dados(pasta);
    if r.ajustados > 0 {
        info!(
            "Dados do histórico: {} item(ns) com permissão restrita ao seu usuário",
            r.ajustados
        );
    }
    if r.falhas > 0 {
        error!(
            "Dados do histórico: {} item(ns) não puderam ter a permissão restrita",
            r.falhas
        );
    }
}

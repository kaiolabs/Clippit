use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::secret::Secret;

/// Snapshot sem caminhos de arquivo. Conteúdo nunca aparece no Debug.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClipboardCapture {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<Secret>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image_png: Option<Secret>,
    #[serde(default)]
    pub source_app: String,
    #[serde(default)]
    pub sensitive: bool,
    #[serde(default)]
    pub own: bool,
}

impl std::fmt::Debug for ClipboardCapture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ClipboardCapture")
            .field("has_text", &self.text.is_some())
            .field("has_image", &self.image_png.is_some())
            .field("sensitive", &self.sensitive)
            .field("own", &self.own)
            .finish()
    }
}

pub const SOCKET_PATH: &str = "/tmp/clippit.sock";

/// Caminho do socket IPC (sobrescrevível com `CLIPPIT_IPC_PATH` em testes).
pub fn socket_path() -> String {
    std::env::var("CLIPPIT_IPC_PATH").unwrap_or_else(|_| {
        #[cfg(target_os = "macos")]
        {
            // Caminho curto: sockaddr_un no macOS aceita no máximo 103 bytes úteis.
            format!("/tmp/clippit-{}/ipc.sock", unsafe { libc::geteuid() })
        }
        #[cfg(not(target_os = "macos"))]
        {
            SOCKET_PATH.to_string()
        }
    })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum ContentType {
    Text,
    Image,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HistoryEntry {
    pub id: i64,
    pub content_type: ContentType,
    pub content_text: Option<String>,
    pub content_data: Option<Vec<u8>>, // Backwards compatibility
    pub image_path: Option<String>,    // Path to image file on disk
    pub thumbnail_data: Option<Vec<u8>>,
    pub image_width: Option<u32>, // Image dimensions (avoid loading full image)
    pub image_height: Option<u32>,
    pub ocr_text: Option<String>, // OCR extracted text from images
    pub timestamp: DateTime<Utc>,
}

/// Contexto da aplicação onde a digitação está ocorrendo
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppContext {
    pub app_name: String,
    pub window_title: String,
    pub input_field_type: Option<String>, // password, email, text, etc.
}

/// Sugestão de autocompletar
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Suggestion {
    pub word: String,
    pub score: i64,
    pub source: SuggestionSource,
}

/// Origem da sugestão
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum SuggestionSource {
    History,   // Do histórico do clipboard
    Frequency, // Palavras frequentes
    AI,        // Gerado por IA (futuro)
}

#[derive(Debug, Serialize, Deserialize)]
pub enum IpcMessage {
    ShowPopup,
    QueryHistory {
        limit: usize,
    }, // Existing - kept for compatibility
    QueryHistoryMetadata {
        limit: usize,
        offset: usize,
    }, // Get metadata without image data
    SearchHistory {
        query: String,
    }, // Search in ALL history (no limit)
    SearchHistoryWithLimit {
        query: String,
        limit: usize,
    }, // Search with limit
    GetEntryData {
        id: i64,
    }, // Get full data for specific entry
    SelectItem {
        id: i64,
    },
    Ping,
    CaptureClipboard {
        capture: ClipboardCapture,
    },
    GetCaptureOptions,
    DeleteHistoryItem {
        id: i64,
    },

    // ========== AUTOCOMPLETE GLOBAL ==========
    /// Evento de keystroke do IBus engine
    KeystrokeEvent {
        key: String,
        timestamp: DateTime<Utc>,
        app_context: AppContext,
    },
    /// Solicita sugestões de autocomplete
    RequestAutocompleteSuggestions {
        partial_word: String,
        context: AppContext,
        max_results: usize,
    },
    /// Usuário aceitou uma sugestão
    AcceptSuggestion {
        suggestion: String,
        partial_word: String,
    },
    /// Mostra o popup de autocomplete flutuante
    ShowAutocompletePopup {
        suggestions: Vec<Suggestion>,
        cursor_x: i32,
        cursor_y: i32,
    },
    /// Fecha o popup de autocomplete
    HideAutocompletePopup,

    // ========== COFRE (PR E) ==========
    // Os segredos viajam em `Secret` (nunca aparecem em `Debug`/logs). Respostas de erro: `VaultError`.
    /// Estado do cofre (existe? destravado? quantos itens?). Não precisa de senha.
    VaultStatus,
    /// Cria o cofre com a senha dada e o deixa destravado.
    VaultCreate {
        passphrase: Secret,
    },
    /// Destrava o cofre (a chave fica só na memória do daemon, até travar).
    VaultUnlock {
        passphrase: Secret,
    },
    /// Trava o cofre agora: a chave e os itens saem da memória.
    VaultLock,
    /// Lista os itens SEM o conteúdo (rótulo, origem, data, tamanho). Exige cofre destravado.
    VaultList,
    /// Devolve o conteúdo de um item. Exige cofre destravado.
    VaultGet {
        id: String,
    },
    /// Guarda um texto no cofre. `origin`: "manual" | "historico" | "fixado" | "importado".
    VaultAddText {
        text: Secret,
        label: String,
        origin: String,
    },
    /// Apaga um item do cofre.
    VaultRemove {
        id: String,
    },
    /// Troca o rótulo de um item.
    VaultRename {
        id: String,
        label: String,
    },
    /// Troca a senha do cofre (a atual é conferida de novo).
    VaultChangePassphrase {
        current: Secret,
        new: Secret,
    },
    /// Grava uma cópia do cofre, cifrada com `passphrase`, em `path` (pode ser outra senha).
    VaultExport {
        path: String,
        passphrase: Secret,
    },
    /// Junta ao cofre os itens de um arquivo exportado (itens iguais não duplicam).
    VaultImport {
        path: String,
        passphrase: Secret,
    },
    /// Itens do histórico e dos fixados que PARECEM segredo (chave de API, token, chave privada...), sem o
    /// conteúdo: só uma prévia mascarada. Não precisa de senha nem de cofre. Ajuda a decidir o que mover.
    VaultCandidates,
}

impl IpcMessage {
    /// É uma mensagem do cofre (atendida pelo serviço do cofre do daemon)?
    pub fn is_vault(&self) -> bool {
        matches!(
            self,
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
                | IpcMessage::VaultCandidates
        )
    }

    /// Nome do tipo da mensagem, SEM o conteúdo: é a única coisa que pode ir para log.
    pub fn kind(&self) -> &'static str {
        match self {
            IpcMessage::ShowPopup => "ShowPopup",
            IpcMessage::QueryHistory { .. } => "QueryHistory",
            IpcMessage::QueryHistoryMetadata { .. } => "QueryHistoryMetadata",
            IpcMessage::SearchHistory { .. } => "SearchHistory",
            IpcMessage::SearchHistoryWithLimit { .. } => "SearchHistoryWithLimit",
            IpcMessage::GetEntryData { .. } => "GetEntryData",
            IpcMessage::SelectItem { .. } => "SelectItem",
            IpcMessage::Ping => "Ping",
            IpcMessage::CaptureClipboard { .. } => "CaptureClipboard",
            IpcMessage::GetCaptureOptions => "GetCaptureOptions",
            IpcMessage::DeleteHistoryItem { .. } => "DeleteHistoryItem",
            IpcMessage::KeystrokeEvent { .. } => "KeystrokeEvent",
            IpcMessage::RequestAutocompleteSuggestions { .. } => "RequestAutocompleteSuggestions",
            IpcMessage::AcceptSuggestion { .. } => "AcceptSuggestion",
            IpcMessage::ShowAutocompletePopup { .. } => "ShowAutocompletePopup",
            IpcMessage::HideAutocompletePopup => "HideAutocompletePopup",
            IpcMessage::VaultStatus => "VaultStatus",
            IpcMessage::VaultCreate { .. } => "VaultCreate",
            IpcMessage::VaultUnlock { .. } => "VaultUnlock",
            IpcMessage::VaultLock => "VaultLock",
            IpcMessage::VaultList => "VaultList",
            IpcMessage::VaultGet { .. } => "VaultGet",
            IpcMessage::VaultAddText { .. } => "VaultAddText",
            IpcMessage::VaultRemove { .. } => "VaultRemove",
            IpcMessage::VaultRename { .. } => "VaultRename",
            IpcMessage::VaultChangePassphrase { .. } => "VaultChangePassphrase",
            IpcMessage::VaultExport { .. } => "VaultExport",
            IpcMessage::VaultImport { .. } => "VaultImport",
            IpcMessage::VaultCandidates => "VaultCandidates",
        }
    }
}

/// Um item do cofre sem o conteúdo (é o que a listagem devolve).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct VaultItemMeta {
    pub id: String,
    pub label: String,
    /// "manual" | "historico" | "fixado" | "importado"
    pub origin: String,
    /// Quando entrou no cofre (ms desde 1970).
    pub created_ms: i64,
    /// Tamanho do texto em caracteres (o texto em si nunca vai na listagem).
    pub chars: usize,
}

/// Um item do histórico/fixados que parece segredo (sem o conteúdo: só uma prévia mascarada).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct VaultCandidate {
    /// "p<id>" para fixados (como em `clippit-busca`) ou "h<id>" para uma entrada do histórico.
    pub reference: String,
    /// "fixado" | "historico"
    pub origin: String,
    pub chars: usize,
    /// Começo e fim do texto com o meio escondido ("sk••••9f"); nunca o texto inteiro.
    pub preview: String,
    /// Por que parece segredo, em português ("parece chave de API", "parece chave privada"...).
    pub reason: String,
}

/// Estado do cofre como o cliente enxerga (campos de `IpcResponse::VaultStatusResponse`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VaultState {
    pub exists: bool,
    pub unlocked: bool,
    pub items: Option<usize>,
    pub auto_lock_minutes: u32,
    pub locks_in_secs: Option<u64>,
}

impl VaultState {
    pub fn from_response(resposta: IpcResponse) -> Option<Self> {
        match resposta {
            IpcResponse::VaultStatusResponse {
                exists,
                unlocked,
                items,
                auto_lock_minutes,
                locks_in_secs,
            } => Some(Self {
                exists,
                unlocked,
                items,
                auto_lock_minutes,
                locks_in_secs,
            }),
            _ => None,
        }
    }
}

/// Erro do cofre devolvido pelo daemon (`code` é um de `vault_code`; `message` já vem em português).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VaultFailure {
    pub code: String,
    pub message: String,
}

impl std::fmt::Display for VaultFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} ({})", self.message, self.code)
    }
}

impl std::error::Error for VaultFailure {}

/// Códigos de erro estáveis do cofre (campo `code` de `IpcResponse::VaultError`).
pub mod vault_code {
    pub const NO_VAULT: &str = "no_vault";
    pub const VAULT_EXISTS: &str = "vault_exists";
    pub const LOCKED: &str = "locked";
    pub const WRONG_PASSPHRASE: &str = "wrong_passphrase";
    pub const WEAK_PASSPHRASE: &str = "weak_passphrase";
    pub const NOT_FOUND: &str = "not_found";
    pub const TOO_LARGE: &str = "too_large";
    pub const VAULT_FULL: &str = "vault_full";
    pub const CORRUPT: &str = "corrupt";
    pub const UNSUPPORTED_VERSION: &str = "unsupported_version";
    pub const BAD_REQUEST: &str = "bad_request";
    pub const RATE_LIMITED: &str = "rate_limited";
    pub const IO: &str = "io";
}

#[derive(Debug, Serialize, Deserialize)]
pub enum IpcResponse {
    CaptureResult {
        id: Option<i64>,
        status: String,
    },
    CaptureOptions {
        max_text_bytes: usize,
        max_image_bytes: usize,
        capture_images: bool,
        ignored_apps: Vec<String>,
    },
    Ok,
    HistoryResponse {
        entries: Vec<HistoryEntry>,
    }, // Existing
    HistoryMetadataResponse {
        entries: Vec<HistoryEntry>,
    }, // Metadata without image data
    SearchHistoryResponse {
        entries: Vec<HistoryEntry>,
    }, // Search results (no limit)
    SearchHistoryWithLimitResponse {
        entries: Vec<HistoryEntry>,
    }, // Search results with limit
    EntryDataResponse {
        entry: HistoryEntry,
    }, // Single entry with full data
    ItemContent {
        entry: HistoryEntry,
    },
    Error {
        message: String,
    },
    Pong,

    // ========== AUTOCOMPLETE GLOBAL ==========
    /// Resposta com sugestões de autocomplete
    AutocompleteSuggestions {
        suggestions: Vec<Suggestion>,
        query: String,
    },
    /// Confirmação de que sugestão foi aceita
    SuggestionAccepted,

    // ========== COFRE (PR E) ==========
    /// Estado do cofre (resposta de `VaultStatus`, `VaultCreate`, `VaultUnlock` e `VaultLock`).
    VaultStatusResponse {
        /// Já existe um arquivo de cofre?
        exists: bool,
        unlocked: bool,
        /// Quantidade de itens (só com o cofre destravado).
        items: Option<usize>,
        /// Minutos sem uso até travar sozinho (0 = nunca).
        auto_lock_minutes: u32,
        /// Segundos até a trava automática (só destravado e com trava automática ligada).
        locks_in_secs: Option<u64>,
    },
    VaultItems {
        items: Vec<VaultItemMeta>,
    },
    VaultItem {
        id: String,
        label: String,
        text: Secret,
    },
    VaultAdded {
        id: String,
        /// Já havia um item com o mesmo texto: nada foi duplicado e `id` é o do item que já existia.
        duplicate: bool,
    },
    VaultImported {
        added: usize,
        skipped: usize,
    },
    /// Remover, renomear, trocar senha e exportar deram certo.
    VaultDone,
    VaultCandidatesResponse {
        items: Vec<VaultCandidate>,
    },
    VaultError {
        /// Um dos códigos de `vault_code`.
        code: String,
        message: String,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capture_rejects_arbitrary_file_paths() {
        let request = r#"{"CaptureClipboard":{"capture":{"text":"ok","image_path":"/private/not-for-capture"}}}"#;
        assert!(serde_json::from_str::<IpcMessage>(request).is_err());
    }

    #[test]
    fn swift_and_rust_share_the_wire_contract() {
        let fixture: serde_json::Value = serde_json::from_str(include_str!(
            "../../../apps/macos/Tests/ClippitIPCTests/Fixtures/ipc-contract.json"
        ))
        .unwrap();
        for (key, message) in [
            ("ping_request", IpcMessage::Ping),
            (
                "history_request",
                IpcMessage::QueryHistoryMetadata {
                    limit: 50,
                    offset: 0,
                },
            ),
        ] {
            assert_eq!(serde_json::to_value(message).unwrap(), fixture[key]);
        }
        let response: IpcResponse =
            serde_json::from_value(fixture["history_response"].clone()).unwrap();
        match response {
            IpcResponse::HistoryMetadataResponse { entries } => {
                assert_eq!(entries.len(), 1);
                assert_eq!(entries[0].id, 7);
            }
            _ => panic!("expected history metadata"),
        }
        assert_eq!(
            serde_json::to_value(IpcResponse::Pong).unwrap(),
            fixture["ping_response"]
        );
        assert!(matches!(
            serde_json::from_value::<IpcResponse>(fixture["error_response"].clone()).unwrap(),
            IpcResponse::Error { .. }
        ));
        let capture: IpcMessage =
            serde_json::from_value(fixture["capture_request"].clone()).unwrap();
        assert_eq!(capture.kind(), "CaptureClipboard");
        assert!(!format!("{capture:?}").contains("Native contract fixture"));
        assert_eq!(
            serde_json::to_value(capture).unwrap(),
            fixture["capture_request"]
        );
        assert!(matches!(
            serde_json::from_value::<IpcResponse>(fixture["capture_response"].clone()).unwrap(),
            IpcResponse::CaptureResult { id: Some(8), .. }
        ));
        assert!(matches!(
            serde_json::from_value::<IpcResponse>(fixture["options_response"].clone()).unwrap(),
            IpcResponse::CaptureOptions {
                max_image_bytes: 2097152,
                ..
            }
        ));
    }

    fn json(m: &IpcMessage) -> String {
        serde_json::to_string(m).unwrap()
    }

    /// A forma JSON do cofre é contrato com o cliente Python (`scripts/clippit-cofre`) e com a extensão:
    /// se um destes testes quebra, os clientes quebram junto.
    #[test]
    fn forma_dos_pedidos_do_cofre_na_rede() {
        assert_eq!(json(&IpcMessage::VaultStatus), r#""VaultStatus""#);
        assert_eq!(json(&IpcMessage::VaultLock), r#""VaultLock""#);
        assert_eq!(json(&IpcMessage::VaultList), r#""VaultList""#);
        assert_eq!(
            json(&IpcMessage::VaultCreate {
                passphrase: Secret::new("frase")
            }),
            r#"{"VaultCreate":{"passphrase":"frase"}}"#
        );
        assert_eq!(
            json(&IpcMessage::VaultUnlock {
                passphrase: Secret::new("frase")
            }),
            r#"{"VaultUnlock":{"passphrase":"frase"}}"#
        );
        assert_eq!(
            json(&IpcMessage::VaultGet { id: "abc".into() }),
            r#"{"VaultGet":{"id":"abc"}}"#
        );
        assert_eq!(
            json(&IpcMessage::VaultAddText {
                text: Secret::new("t"),
                label: "l".into(),
                origin: "manual".into()
            }),
            r#"{"VaultAddText":{"text":"t","label":"l","origin":"manual"}}"#
        );
        assert_eq!(
            json(&IpcMessage::VaultRemove { id: "abc".into() }),
            r#"{"VaultRemove":{"id":"abc"}}"#
        );
        assert_eq!(
            json(&IpcMessage::VaultRename {
                id: "abc".into(),
                label: "novo".into()
            }),
            r#"{"VaultRename":{"id":"abc","label":"novo"}}"#
        );
        assert_eq!(
            json(&IpcMessage::VaultChangePassphrase {
                current: Secret::new("a"),
                new: Secret::new("b")
            }),
            r#"{"VaultChangePassphrase":{"current":"a","new":"b"}}"#
        );
        assert_eq!(
            json(&IpcMessage::VaultExport {
                path: "/tmp/x.cofre".into(),
                passphrase: Secret::new("p")
            }),
            r#"{"VaultExport":{"path":"/tmp/x.cofre","passphrase":"p"}}"#
        );
        assert_eq!(
            json(&IpcMessage::VaultImport {
                path: "/tmp/x.cofre".into(),
                passphrase: Secret::new("p")
            }),
            r#"{"VaultImport":{"path":"/tmp/x.cofre","passphrase":"p"}}"#
        );
    }

    #[test]
    fn forma_das_respostas_do_cofre_na_rede() {
        let r: IpcResponse = serde_json::from_str(
            r#"{"VaultStatusResponse":{"exists":true,"unlocked":false,"items":null,"auto_lock_minutes":5,"locks_in_secs":null}}"#,
        )
        .unwrap();
        let estado = VaultState::from_response(r).unwrap();
        assert!(estado.exists && !estado.unlocked);
        assert_eq!(estado.auto_lock_minutes, 5);

        let r: IpcResponse = serde_json::from_str(
            r#"{"VaultItems":{"items":[{"id":"a1","label":"Chave","origin":"manual","created_ms":1700000000000,"chars":12}]}}"#,
        )
        .unwrap();
        match r {
            IpcResponse::VaultItems { items } => {
                assert_eq!(items[0].label, "Chave");
                assert_eq!(items[0].chars, 12);
            }
            outra => panic!("{outra:?}"),
        }

        let r: IpcResponse =
            serde_json::from_str(r#"{"VaultItem":{"id":"a1","label":"Chave","text":"segredo"}}"#)
                .unwrap();
        match r {
            IpcResponse::VaultItem { text, .. } => assert_eq!(text.expose(), "segredo"),
            outra => panic!("{outra:?}"),
        }
        // O Debug da resposta com o texto não pode vazar o segredo.
        let r: IpcResponse =
            serde_json::from_str(r#"{"VaultItem":{"id":"a1","label":"x","text":"nao-vaza"}}"#)
                .unwrap();
        assert!(!format!("{:?}", r).contains("nao-vaza"));

        let r: IpcResponse = serde_json::from_str(
            r#"{"VaultCandidatesResponse":{"items":[{"reference":"p12","origin":"fixado","chars":40,"preview":"sk••••9f","reason":"parece chave de API"}]}}"#,
        )
        .unwrap();
        match r {
            IpcResponse::VaultCandidatesResponse { items } => {
                assert_eq!(items[0].reference, "p12");
                assert_eq!(items[0].origin, "fixado");
            }
            outra => panic!("{outra:?}"),
        }
        assert_eq!(json(&IpcMessage::VaultCandidates), r#""VaultCandidates""#);

        let r: IpcResponse = serde_json::from_str(r#""VaultDone""#).unwrap();
        assert!(matches!(r, IpcResponse::VaultDone));
        let r: IpcResponse =
            serde_json::from_str(r#"{"VaultAdded":{"id":"a1","duplicate":true}}"#).unwrap();
        assert!(matches!(
            r,
            IpcResponse::VaultAdded {
                duplicate: true,
                ..
            }
        ));
        let r: IpcResponse =
            serde_json::from_str(r#"{"VaultImported":{"added":3,"skipped":1}}"#).unwrap();
        assert!(matches!(
            r,
            IpcResponse::VaultImported {
                added: 3,
                skipped: 1
            }
        ));
        let r: IpcResponse = serde_json::from_str(
            r#"{"VaultError":{"code":"wrong_passphrase","message":"Senha incorreta."}}"#,
        )
        .unwrap();
        assert!(matches!(r, IpcResponse::VaultError { .. }));
    }

    #[test]
    fn kind_nunca_traz_o_conteudo() {
        let m = IpcMessage::SearchHistory {
            query: "minha busca privada".into(),
        };
        assert_eq!(m.kind(), "SearchHistory");
        let m = IpcMessage::VaultUnlock {
            passphrase: Secret::new("frase-secreta"),
        };
        assert_eq!(m.kind(), "VaultUnlock");
        assert!(m.is_vault());
        assert!(!IpcMessage::Ping.is_vault());
    }
}

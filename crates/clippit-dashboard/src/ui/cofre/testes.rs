//! Daemon falso em memória para testes da página (nunca o socket real).

use clippit_ipc::protocol::{vault_code, IpcMessage, IpcResponse, VaultCandidate, VaultItemMeta};
use clippit_ipc::secret::Secret;
use clippit_ipc::server::IpcServer;
use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

static CONTADOR: AtomicUsize = AtomicUsize::new(0);

#[derive(Default)]
struct Estado {
    existe: bool,
    destravado: bool,
    senha: Option<String>,
    auto_lock: u32,
    locks_in: Option<u64>,
    itens: HashMap<String, (String, String, String, i64)>,
    proximo: usize,
}

impl Estado {
    fn status(&self) -> IpcResponse {
        IpcResponse::VaultStatusResponse {
            exists: self.existe,
            unlocked: self.destravado,
            items: if self.destravado {
                Some(self.itens.len())
            } else {
                None
            },
            auto_lock_minutes: self.auto_lock,
            locks_in_secs: if self.destravado { self.locks_in } else { None },
        }
    }

    fn erro(code: &str, msg: &str) -> IpcResponse {
        IpcResponse::VaultError {
            code: code.into(),
            message: msg.into(),
        }
    }
}

fn novo_id(est: &mut Estado) -> String {
    est.proximo += 1;
    format!("i{}", est.proximo)
}

fn callback(est: Arc<Mutex<Estado>>) -> impl Fn(IpcMessage) -> IpcResponse + Send + Sync + 'static {
    move |m| {
        let mut g = est.lock().unwrap();
        match m {
            IpcMessage::VaultStatus | IpcMessage::VaultLock => {
                if matches!(m, IpcMessage::VaultLock) {
                    g.destravado = false;
                    g.locks_in = None;
                }
                g.status()
            }
            IpcMessage::VaultCreate { passphrase } => {
                if g.existe {
                    return Estado::erro(vault_code::VAULT_EXISTS, "Cofre já existe.");
                }
                if passphrase.expose().chars().count() < 8 {
                    return Estado::erro(vault_code::WEAK_PASSPHRASE, "Senha muito curta.");
                }
                g.existe = true;
                g.senha = Some(passphrase.expose().to_string());
                g.destravado = true;
                g.status()
            }
            IpcMessage::VaultUnlock { passphrase } => {
                if !g.existe {
                    return Estado::erro(vault_code::NO_VAULT, "Sem cofre.");
                }
                if g.senha.as_deref() != Some(passphrase.expose()) {
                    return Estado::erro(vault_code::WRONG_PASSPHRASE, "Senha incorreta.");
                }
                g.destravado = true;
                g.locks_in = Some(300);
                g.status()
            }
            IpcMessage::VaultList => {
                if !g.destravado {
                    return Estado::erro(vault_code::LOCKED, "Cofre travado.");
                }
                let items: Vec<VaultItemMeta> = g
                    .itens
                    .iter()
                    .map(|(id, (rotulo, origem, texto, criado))| VaultItemMeta {
                        id: id.clone(),
                        label: rotulo.clone(),
                        origin: origem.clone(),
                        created_ms: *criado,
                        chars: texto.chars().count(),
                    })
                    .collect();
                IpcResponse::VaultItems { items }
            }
            IpcMessage::VaultGet { id } => {
                if !g.destravado {
                    return Estado::erro(vault_code::LOCKED, "Cofre travado.");
                }
                match g.itens.get(&id) {
                    Some((rotulo, _, texto, _)) => IpcResponse::VaultItem {
                        id: id.clone(),
                        label: rotulo.clone(),
                        text: Secret::new(texto.clone()),
                    },
                    None => Estado::erro(vault_code::NOT_FOUND, "Item não encontrado."),
                }
            }
            IpcMessage::VaultAddText {
                text,
                label,
                origin,
            } => {
                if !g.destravado {
                    return Estado::erro(vault_code::LOCKED, "Cofre travado.");
                }
                let t = text.expose();
                if let Some((id, _)) = g.itens.iter().find(|(_, (_, _, tx, _))| tx == t) {
                    return IpcResponse::VaultAdded {
                        id: id.clone(),
                        duplicate: true,
                    };
                }
                let id = novo_id(&mut g);
                let agora = chrono::Utc::now().timestamp_millis();
                g.itens
                    .insert(id.clone(), (label, origin, t.to_string(), agora));
                IpcResponse::VaultAdded {
                    id,
                    duplicate: false,
                }
            }
            IpcMessage::VaultRemove { id } => {
                if !g.destravado {
                    return Estado::erro(vault_code::LOCKED, "Cofre travado.");
                }
                if g.itens.remove(&id).is_some() {
                    IpcResponse::VaultDone
                } else {
                    Estado::erro(vault_code::NOT_FOUND, "Item não encontrado.")
                }
            }
            IpcMessage::VaultRename { id, label } => {
                if !g.destravado {
                    return Estado::erro(vault_code::LOCKED, "Cofre travado.");
                }
                if let Some(v) = g.itens.get_mut(&id) {
                    v.0 = label;
                    IpcResponse::VaultDone
                } else {
                    Estado::erro(vault_code::NOT_FOUND, "Item não encontrado.")
                }
            }
            IpcMessage::VaultChangePassphrase { current, new } => {
                if g.senha.as_deref() != Some(current.expose()) {
                    return Estado::erro(vault_code::WRONG_PASSPHRASE, "Senha atual incorreta.");
                }
                if new.expose().chars().count() < 8 {
                    return Estado::erro(vault_code::WEAK_PASSPHRASE, "Nova senha curta.");
                }
                g.senha = Some(new.expose().to_string());
                IpcResponse::VaultDone
            }
            IpcMessage::VaultExport { .. } | IpcMessage::VaultImport { .. } => {
                IpcResponse::VaultDone
            }
            IpcMessage::VaultCandidates => IpcResponse::VaultCandidatesResponse {
                items: vec![
                    VaultCandidate {
                        reference: "h42".into(),
                        origin: "historico".into(),
                        chars: 12,
                        preview: "sk-demo".into(),
                        reason: "parece uma chave de API".into(),
                    },
                    VaultCandidate {
                        reference: "h43".into(),
                        origin: "historico".into(),
                        chars: 16,
                        preview: "ghp_demo".into(),
                        reason: "parece um token do GitHub".into(),
                    },
                ],
            },
            _ => IpcResponse::Error {
                message: "mensagem desconhecida".into(),
            },
        }
    }
}

pub struct DaemonFalso {
    pub nome: String,
    _estado: Arc<Mutex<Estado>>,
}

impl DaemonFalso {
    pub fn subir() -> Self {
        let nome = format!(
            "/tmp/clippit-teste-cofre-dash-{}-{}.sock",
            std::process::id(),
            CONTADOR.fetch_add(1, Ordering::SeqCst)
        );
        let estado = Arc::new(Mutex::new(Estado {
            auto_lock: 5,
            ..Default::default()
        }));
        let server = IpcServer::new(Box::new(callback(Arc::clone(&estado)))).with_path(&nome);
        let listener = server.bind().expect("bind falso");
        std::thread::spawn(move || {
            let _ = server.serve(listener);
        });
        Self {
            nome,
            _estado: estado,
        }
    }
}

#[cfg(test)]
mod fluxo {
    use super::*;
    use crate::ui::cofre::ipc::ClienteCofre;
    use clippit_ipc::secret::Secret;

    #[test]
    fn criar_destravar_listar_e_apagar_no_daemon_falso() {
        let d = DaemonFalso::subir();
        let c = ClienteCofre::com_caminho(&d.nome);
        let s = c.status().unwrap();
        assert!(!s.exists);
        let criado = c.criar(Secret::new("senha-teste-8")).unwrap();
        assert!(criado.unlocked);
        let (_id, _) = c
            .adicionar_texto(Secret::new("texto-secreto"), "Chave", "manual")
            .unwrap();
        let itens = c.listar().unwrap();
        assert_eq!(itens.len(), 1);
        c.travar().unwrap();
        assert!(c.listar().is_err());
        let ab = c.destravar(Secret::new("senha-teste-8")).unwrap();
        assert!(ab.unlocked);
        let id = itens[0].id.clone();
        c.remover(&id).unwrap();
        assert!(c.listar().unwrap().is_empty());
    }

    #[test]
    fn erros_do_daemon_chegam_com_a_mensagem_dele() {
        use crate::ui::cofre::logic::mensagem_erro;
        let d = DaemonFalso::subir();
        let c = ClienteCofre::com_caminho(&d.nome);
        let e = c.destravar(Secret::new("qualquer-senha")).unwrap_err();
        assert_eq!(mensagem_erro(&e), "Sem cofre.");
        c.criar(Secret::new("senha-teste-8")).unwrap();
        let e = c.criar(Secret::new("senha-teste-8")).unwrap_err();
        assert_eq!(mensagem_erro(&e), "Cofre já existe.");
        c.travar().unwrap();
        let e = c.destravar(Secret::new("senha-errada-8")).unwrap_err();
        assert_eq!(mensagem_erro(&e), "Senha incorreta.");
        let e = c.listar().unwrap_err();
        assert_eq!(mensagem_erro(&e), "Cofre travado.");
    }

    #[test]
    fn daemon_fora_do_ar_vira_erro_e_nao_trava() {
        // Nome que ninguém escuta: o cliente tem que devolver erro, não esperar para sempre.
        let c = ClienteCofre::com_caminho(format!(
            "/tmp/clippit-teste-cofre-dash-ninguem-{}.sock",
            std::process::id()
        ));
        let t0 = std::time::Instant::now();
        assert!(c.status().is_err());
        assert!(t0.elapsed() < std::time::Duration::from_secs(10));
    }
}

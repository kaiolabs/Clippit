//! Serviço do cofre do histórico (PR E). Esqueleto: a implementação de verdade vem na sequência.

use clippit_ipc::{vault_code, IpcMessage, IpcResponse};

pub struct CofreServico;

impl CofreServico {
    pub fn new() -> Self {
        Self
    }

    pub fn tratar(&self, _mensagem: IpcMessage) -> IpcResponse {
        IpcResponse::VaultError {
            code: vault_code::IO.to_string(),
            message: "O cofre ainda não está disponível nesta versão do daemon.".to_string(),
        }
    }
}

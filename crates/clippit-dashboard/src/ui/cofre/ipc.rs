//! Cliente IPC do cofre com caminho explícito (testes não usam o socket global).

use anyhow::{anyhow, Result};
use clippit_ipc::client::IpcClient;
use clippit_ipc::protocol::{IpcMessage, IpcResponse, VaultCandidate, VaultItemMeta, VaultState};
use clippit_ipc::secret::Secret;
use clippit_ipc::VaultFailure;

#[derive(Clone)]
pub struct ClienteCofre {
    caminho: String,
}

impl ClienteCofre {
    pub fn padrao() -> Self {
        Self {
            caminho: clippit_ipc::protocol::socket_path(),
        }
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub fn com_caminho(caminho: impl Into<String>) -> Self {
        Self {
            caminho: caminho.into(),
        }
    }

    fn pedido(&self, message: IpcMessage) -> Result<IpcResponse> {
        match IpcClient::send_message_to(&self.caminho, message)? {
            IpcResponse::VaultError { code, message } => Err(VaultFailure { code, message }.into()),
            r => Ok(r),
        }
    }

    fn estado(resposta: IpcResponse) -> Result<VaultState> {
        VaultState::from_response(resposta).ok_or_else(|| anyhow!("Resposta inesperada do cofre"))
    }

    fn feito(resposta: IpcResponse) -> Result<()> {
        match resposta {
            IpcResponse::VaultDone | IpcResponse::Ok => Ok(()),
            _ => Err(anyhow!("Resposta inesperada do cofre")),
        }
    }

    pub fn status(&self) -> Result<VaultState> {
        Self::estado(self.pedido(IpcMessage::VaultStatus)?)
    }

    pub fn criar(&self, senha: Secret) -> Result<VaultState> {
        Self::estado(self.pedido(IpcMessage::VaultCreate { passphrase: senha })?)
    }

    pub fn destravar(&self, senha: Secret) -> Result<VaultState> {
        Self::estado(self.pedido(IpcMessage::VaultUnlock { passphrase: senha })?)
    }

    pub fn travar(&self) -> Result<VaultState> {
        Self::estado(self.pedido(IpcMessage::VaultLock)?)
    }

    pub fn listar(&self) -> Result<Vec<VaultItemMeta>> {
        match self.pedido(IpcMessage::VaultList)? {
            IpcResponse::VaultItems { items } => Ok(items),
            _ => Err(anyhow!("Resposta inesperada ao listar")),
        }
    }

    pub fn obter(&self, id: &str) -> Result<(String, Secret)> {
        match self.pedido(IpcMessage::VaultGet { id: id.to_string() })? {
            IpcResponse::VaultItem { label, text, .. } => Ok((label, text)),
            _ => Err(anyhow!("Resposta inesperada ao obter")),
        }
    }

    pub fn adicionar_texto(
        &self,
        texto: Secret,
        rotulo: &str,
        origem: &str,
    ) -> Result<(String, bool)> {
        match self.pedido(IpcMessage::VaultAddText {
            text: texto,
            label: rotulo.to_string(),
            origin: origem.to_string(),
        })? {
            IpcResponse::VaultAdded { id, duplicate } => Ok((id, duplicate)),
            _ => Err(anyhow!("Resposta inesperada ao adicionar")),
        }
    }

    pub fn remover(&self, id: &str) -> Result<()> {
        Self::feito(self.pedido(IpcMessage::VaultRemove { id: id.to_string() })?)
    }

    pub fn renomear(&self, id: &str, rotulo: &str) -> Result<()> {
        Self::feito(self.pedido(IpcMessage::VaultRename {
            id: id.to_string(),
            label: rotulo.to_string(),
        })?)
    }

    pub fn trocar_senha(&self, atual: Secret, nova: Secret) -> Result<()> {
        Self::feito(self.pedido(IpcMessage::VaultChangePassphrase {
            current: atual,
            new: nova,
        })?)
    }

    pub fn exportar(&self, path: &str, senha_arquivo: Secret) -> Result<()> {
        Self::feito(self.pedido(IpcMessage::VaultExport {
            path: path.to_string(),
            passphrase: senha_arquivo,
        })?)
    }

    pub fn importar(&self, path: &str, senha_arquivo: Secret) -> Result<(usize, usize)> {
        match self.pedido(IpcMessage::VaultImport {
            path: path.to_string(),
            passphrase: senha_arquivo,
        })? {
            IpcResponse::VaultImported { added, skipped } => Ok((added, skipped)),
            _ => Err(anyhow!("Resposta inesperada ao importar")),
        }
    }

    pub fn candidatos(&self) -> Result<Vec<VaultCandidate>> {
        match self.pedido(IpcMessage::VaultCandidates)? {
            IpcResponse::VaultCandidatesResponse { items } => Ok(items),
            _ => Err(anyhow!("Resposta inesperada aos candidatos")),
        }
    }
}

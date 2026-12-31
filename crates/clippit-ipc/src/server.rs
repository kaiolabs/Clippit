use anyhow::{Context, Result};
use interprocess::local_socket::prelude::LocalSocketStream;
use interprocess::local_socket::traits::{Listener as _, Stream as _, StreamCommon as _};
use interprocess::local_socket::{Listener, ListenerOptions};
use std::io::{BufRead, BufReader, Read, Write};
#[cfg(not(target_os = "macos"))]
use std::path::Path;
use std::time::Duration;
use tracing::{debug, error, warn};
use zeroize::Zeroizing;

use crate::protocol::{socket_path, IpcMessage, IpcResponse};

pub type ServerCallback = Box<dyn Fn(IpcMessage) -> IpcResponse + Send + Sync>;

/// Maior pedido aceito (um pedido normal tem poucos KB; o maior é guardar um texto no cofre).
pub const MAX_REQUEST_BYTES: u64 = 4 * 1024 * 1024;

/// Quanto esperamos um cliente: um programa parado no meio do pedido não pode travar o daemon.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);

pub struct IpcServer {
    callback: ServerCallback,
    path: Option<String>,
    allowed_uid: u32,
    #[cfg(target_os = "macos")]
    socket_lock: std::sync::Mutex<Option<std::fs::File>>,
}

impl IpcServer {
    pub fn new(callback: ServerCallback) -> Self {
        Self {
            callback,
            path: None,
            // SAFETY: geteuid não tem pré-condições nem falha.
            allowed_uid: unsafe { libc::geteuid() },
            #[cfg(target_os = "macos")]
            socket_lock: std::sync::Mutex::new(None),
        }
    }

    /// Usa este nome de socket em vez do padrão (`CLIPPIT_IPC_PATH` ou `/tmp/clippit.sock`).
    pub fn with_path(mut self, path: impl Into<String>) -> Self {
        self.path = Some(path.into());
        self
    }

    /// Só aceita conexões deste usuário (o padrão é o dono do processo). Existe para os testes
    /// provarem que outro usuário é recusado.
    pub fn with_allowed_uid(mut self, uid: u32) -> Self {
        self.allowed_uid = uid;
        self
    }

    fn path(&self) -> String {
        self.path.clone().unwrap_or_else(socket_path)
    }

    /// Cria o socket. O Linux guarda o nome no espaço "abstrato", que NÃO tem permissão de arquivo: qualquer
    /// usuário da máquina consegue conectar. Por isso `serve` confere de quem é cada conexão.
    pub fn bind(&self) -> Result<Listener> {
        // Remove um socket em arquivo deixado por versões antigas
        let path = self.path();
        #[cfg(not(target_os = "macos"))]
        {
            let socket_file = Path::new(&path);
            if socket_file.exists() {
                std::fs::remove_file(socket_file)
                    .context("Failed to remove existing socket file")?;
            }
        }
        #[cfg(target_os = "macos")]
        let lock = crate::transport::lock_socket(&path).context("Failed to lock IPC socket")?;

        let name = crate::transport::socket_name(&path).context("socket path inválido para IPC")?;
        let options = ListenerOptions::new().name(name);
        let listener = options
            .create_sync()
            .context("Failed to create socket listener")?;
        #[cfg(target_os = "macos")]
        {
            // Darwin não suporta fchmod no descritor do socket; a pasta 0700 já protege o bind.
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))
                .context("Failed to restrict IPC socket permissions")?;
            *self
                .socket_lock
                .lock()
                .map_err(|_| anyhow::anyhow!("IPC lock poisoned"))? = Some(lock);
        }

        debug!("IPC server listening on {}", path);
        Ok(listener)
    }

    /// Atende as conexões, uma de cada vez, até o processo acabar.
    pub fn serve(&self, listener: Listener) -> Result<()> {
        loop {
            match listener.accept() {
                Ok(stream) => {
                    if !self.mesmo_usuario(&stream) {
                        continue;
                    }
                    if let Err(e) = self.handle_connection(stream, &self.callback) {
                        error!("Error handling connection: {}", e);
                    }
                }
                Err(e) => {
                    error!("Error accepting connection: {}", e);
                }
            }
        }
    }

    pub async fn start(&self) -> Result<()> {
        let listener = self.bind()?;
        self.serve(listener)
    }

    /// Recusa quem não é o dono do daemon. Na dúvida (não conseguiu ler as credenciais), recusa.
    fn mesmo_usuario(&self, stream: &LocalSocketStream) -> bool {
        match stream.peer_creds() {
            Ok(creds) => match creds.euid() {
                Some(uid) if uid == self.allowed_uid => true,
                Some(uid) => {
                    warn!(
                        "IPC: conexão recusada (usuário {} não é o dono do daemon)",
                        uid
                    );
                    false
                }
                None => {
                    warn!("IPC: conexão recusada (o sistema não informou o usuário do outro lado)");
                    false
                }
            },
            Err(e) => {
                warn!(
                    "IPC: conexão recusada (não consegui conferir o usuário: {})",
                    e
                );
                false
            }
        }
    }

    fn handle_connection(
        &self,
        mut stream: LocalSocketStream,
        callback: &ServerCallback,
    ) -> Result<()> {
        stream.set_recv_timeout(Some(REQUEST_TIMEOUT))?;
        stream.set_send_timeout(Some(REQUEST_TIMEOUT))?;

        // O pedido pode ter uma senha: a cópia em texto é zerada quando sai de escopo.
        let mut line = Zeroizing::new(String::new());
        {
            let mut reader = BufReader::new((&stream).take(MAX_REQUEST_BYTES));
            reader.read_line(&mut line)?;
        }

        if line.is_empty() {
            return Ok(());
        }

        if !line.ends_with('\n') && line.len() as u64 >= MAX_REQUEST_BYTES {
            let resposta = serde_json::to_string(&IpcResponse::Error {
                message: "request too large".to_string(),
            })?;
            writeln!(stream, "{}", resposta)?;
            return Ok(());
        }

        // Pedido que não é um `IpcMessage`: quem chamou recebe um erro curto (em vez de ficar esperando até o tempo
        // limite) e nada do que ele mandou vai para a resposta nem para o log (o erro do serde pode repetir o valor).
        let message: IpcMessage = match serde_json::from_str(&line) {
            Ok(message) => message,
            Err(_) => {
                warn!("IPC: pedido inválido recusado");
                let resposta = serde_json::to_string(&IpcResponse::Error {
                    message: "invalid request".to_string(),
                })?;
                writeln!(stream, "{}", resposta)?;
                return Ok(());
            }
        };

        // Só o tipo: o conteúdo (busca, texto digitado, senha) nunca vai para o log.
        debug!("Received message: {}", message.kind());

        let response = callback(message);
        let response_json = Zeroizing::new(serde_json::to_string(&response)?);

        writeln!(stream, "{}", response_json.as_str())?;
        stream.flush()?;

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::IpcClient;
    use crate::protocol::vault_code;
    use crate::secret::Secret;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};

    static CONTADOR: AtomicUsize = AtomicUsize::new(0);

    /// Nome único por teste: os testes rodam em paralelo e nunca podem usar o socket de verdade do daemon.
    fn nome_unico() -> String {
        crate::transport::test_socket_path("servidor", CONTADOR.fetch_add(1, Ordering::SeqCst))
    }

    fn subir(server: IpcServer) {
        let listener = server.bind().expect("bind");
        std::thread::spawn(move || {
            let _ = server.serve(listener);
        });
    }

    #[test]
    fn pedido_e_resposta_de_ponta_a_ponta() {
        let nome = nome_unico();
        subir(
            IpcServer::new(Box::new(|m| match m {
                IpcMessage::Ping => IpcResponse::Pong,
                _ => IpcResponse::Ok,
            }))
            .with_path(&nome),
        );

        let r = IpcClient::send_message_to(&nome, IpcMessage::Ping).unwrap();
        assert!(matches!(r, IpcResponse::Pong));
    }

    #[test]
    fn mensagens_do_cofre_chegam_inteiras_e_a_senha_nao_aparece_no_debug() {
        let nome = nome_unico();
        let visto = Arc::new(Mutex::new(String::new()));
        let visto2 = Arc::clone(&visto);
        subir(
            IpcServer::new(Box::new(move |m| {
                if let IpcMessage::VaultUnlock { passphrase } = &m {
                    *visto2.lock().unwrap() = passphrase.expose().to_string();
                    // O Debug da mensagem inteira nunca pode trazer a senha.
                    assert!(!format!("{:?}", m).contains("frase-longa-de-teste"));
                    return IpcResponse::VaultError {
                        code: vault_code::WRONG_PASSPHRASE.into(),
                        message: "senha incorreta".into(),
                    };
                }
                IpcResponse::Ok
            }))
            .with_path(&nome),
        );

        let r = IpcClient::send_message_to(
            &nome,
            IpcMessage::VaultUnlock {
                passphrase: Secret::new("frase-longa-de-teste"),
            },
        )
        .unwrap();
        assert_eq!(*visto.lock().unwrap(), "frase-longa-de-teste");
        match r {
            IpcResponse::VaultError { code, .. } => assert_eq!(code, vault_code::WRONG_PASSPHRASE),
            outro => panic!("resposta inesperada: {:?}", outro),
        }
    }

    #[test]
    fn outro_usuario_e_recusado_sem_chamar_o_daemon() {
        let nome = nome_unico();
        let chamadas = Arc::new(AtomicUsize::new(0));
        let chamadas2 = Arc::clone(&chamadas);
        // O "dono" do daemon, para este teste, é um usuário que não é quem está conectando.
        let outro_uid = unsafe { libc::geteuid() }.wrapping_add(1);
        subir(
            IpcServer::new(Box::new(move |_| {
                chamadas2.fetch_add(1, Ordering::SeqCst);
                IpcResponse::Pong
            }))
            .with_path(&nome)
            .with_allowed_uid(outro_uid),
        );

        let r = IpcClient::send_message_to(&nome, IpcMessage::Ping);
        assert!(r.is_err(), "a conexão de outro usuário devia ser recusada");
        assert_eq!(chamadas.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn pedido_maior_que_o_limite_e_recusado() {
        let nome = nome_unico();
        subir(IpcServer::new(Box::new(|_| IpcResponse::Pong)).with_path(&nome));

        let grande = "a".repeat(MAX_REQUEST_BYTES as usize + 10);
        let r = IpcClient::send_message_to(&nome, IpcMessage::SearchHistory { query: grande });
        match r {
            Ok(IpcResponse::Error { message }) => assert!(message.contains("too large")),
            // O servidor pode fechar a conexão antes de o cliente terminar de enviar: também é uma recusa.
            Err(_) => {}
            Ok(outra) => panic!("pedido enorme aceito: {:?}", outra),
        }
    }

    #[test]
    fn json_invalido_nao_derruba_o_servidor() {
        use interprocess::local_socket::traits::Stream as _;
        let nome = nome_unico();
        subir(IpcServer::new(Box::new(|_| IpcResponse::Pong)).with_path(&nome));

        {
            let name = crate::transport::socket_name(&nome).unwrap();
            let mut s = LocalSocketStream::connect(name).unwrap();
            writeln!(s, "isto nao e json").unwrap();
            let mut resp = String::new();
            BufReader::new(&s).read_line(&mut resp).unwrap();
            // Quem mandou lixo recebe um erro curto e que não repete o que mandou.
            let resposta: IpcResponse =
                serde_json::from_str(&resp).expect("a resposta é um IpcResponse");
            match resposta {
                IpcResponse::Error { message } => {
                    assert_eq!(message, "invalid request");
                    assert!(!message.contains("json"));
                }
                _ => panic!("esperava um erro"),
            }
        }
        // O servidor continua vivo para o próximo cliente.
        let r = IpcClient::send_message_to(&nome, IpcMessage::Ping).unwrap();
        assert!(matches!(r, IpcResponse::Pong));
    }

    #[test]
    fn nome_ocupado_nao_deixa_subir_outro_servidor() {
        // É isto que faz o daemon sair com erro (main.rs) em vez de seguir sem IPC quando outra instância - ou um
        // impostor - já ocupa o nome.
        let nome = nome_unico();
        let primeiro = IpcServer::new(Box::new(|_| IpcResponse::Pong)).with_path(&nome);
        let _listener = primeiro.bind().expect("o primeiro bind funciona");

        let segundo = IpcServer::new(Box::new(|_| IpcResponse::Pong)).with_path(&nome);
        assert!(segundo.bind().is_err(), "o nome já está ocupado");
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn socket_macos_e_privado() {
        use std::os::unix::fs::PermissionsExt;
        let nome = nome_unico();
        let server = IpcServer::new(Box::new(|_| IpcResponse::Pong)).with_path(&nome);
        let _listener = server.bind().unwrap();
        assert_eq!(
            std::fs::metadata(&nome).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn bind_macos_nao_apaga_arquivo_comum() {
        let nome = nome_unico();
        std::fs::write(&nome, "preservar").unwrap();
        let server = IpcServer::new(Box::new(|_| IpcResponse::Pong)).with_path(&nome);
        assert!(server.bind().is_err());
        assert_eq!(std::fs::read_to_string(&nome).unwrap(), "preservar");
        std::fs::remove_file(&nome).unwrap();
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn bind_macos_recusa_pasta_publica() {
        let nome = format!("/tmp/clippit-public-{}.sock", std::process::id());
        let server = IpcServer::new(Box::new(|_| IpcResponse::Pong)).with_path(nome);
        assert!(server.bind().is_err());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn bind_macos_recusa_link_sem_alterar_destino() {
        let nome = nome_unico();
        let target = format!("{nome}.target");
        std::fs::write(&target, "preservar").unwrap();
        std::os::unix::fs::symlink(&target, &nome).unwrap();
        let server = IpcServer::new(Box::new(|_| IpcResponse::Pong)).with_path(&nome);
        assert!(server.bind().is_err());
        assert!(std::fs::symlink_metadata(&nome)
            .unwrap()
            .file_type()
            .is_symlink());
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "preservar");
        std::fs::remove_file(nome).unwrap();
        std::fs::remove_file(target).unwrap();
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn bind_macos_recupera_socket_abandonado() {
        let nome = nome_unico();
        let stale = std::os::unix::net::UnixListener::bind(&nome).unwrap();
        drop(stale);
        let server = IpcServer::new(Box::new(|_| IpcResponse::Pong)).with_path(&nome);
        let _listener = server
            .bind()
            .expect("socket abandonado pode ser substituído");
    }
}

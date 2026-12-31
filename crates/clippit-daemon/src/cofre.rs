//! Serviço do cofre do histórico no daemon.
//!
//! A chave e os segredos só existem na memória deste processo, e só enquanto o cofre está destravado: ele
//! trava sozinho depois de `[vault] auto_lock_minutes` sem uso e a pedido (`VaultLock`). O arquivo cifrado
//! (`clippit_core::vault`) é regravado a cada alteração. Nada aqui escreve o conteúdo em log.

use clippit_core::privacy::{fixados_de_texto, motivo_de_segredo, FixadoTexto};
use clippit_core::vault::{Cofre, ErroCofre, ParamsKdf};
use clippit_core::HistoryManager;
use clippit_ipc::{vault_code, IpcMessage, IpcResponse, Secret, VaultCandidate, VaultItemMeta};
use std::collections::hash_map::DefaultHasher;
use std::collections::HashSet;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tracing::{debug, info, warn};

use crate::config_cache::ConfigCache;

/// Senhas erradas seguidas antes de o cofre começar a fazer esperar.
const TENTATIVAS_LIVRES: u32 = 3;
/// Espera depois da primeira tentativa além do limite (dobra a cada nova senha errada).
const ESPERA_INICIAL_S: u64 = 5;
/// A espera nunca passa disto.
const ESPERA_MAXIMA_S: u64 = 300;
/// Quantas entradas recentes do histórico entram na busca por segredos.
const MAX_VARRIDOS: usize = 2000;
/// Teto de sugestões devolvidas.
const MAX_CANDIDATOS: usize = 200;
/// Tamanho máximo aceito para o caminho de exportar/importar.
const MAX_CAMINHO: usize = 4096;

type Relogio = Arc<dyn Fn() -> Instant + Send + Sync>;
type LeitorMinutos = Box<dyn Fn() -> u32 + Send + Sync>;
type FonteCandidatos = Box<dyn Fn() -> Vec<VaultCandidate> + Send + Sync>;

struct Sessao {
    cofre: Cofre,
    ultimo_uso: Instant,
}

/// Controle das senhas erradas (separado da sessão para as duas poderem ser emprestadas juntas).
#[derive(Default)]
struct Limite {
    /// Senhas erradas seguidas (zera ao destravar).
    falhas: u32,
    /// Enquanto não passar desta hora, o cofre nem tenta a senha.
    bloqueado_ate: Option<Instant>,
}

#[derive(Default)]
struct Estado {
    sessao: Option<Sessao>,
    limite: Limite,
}

/// Resposta de erro já pronta, para as operações poderem sair com `?` (erros do cofre viram resposta).
struct Falha(IpcResponse);

impl From<ErroCofre> for Falha {
    fn from(e: ErroCofre) -> Self {
        Self(resposta_de_erro(&e))
    }
}

pub struct CofreServico {
    caminho: PathBuf,
    kdf: ParamsKdf,
    estado: Mutex<Estado>,
    minutos_auto_trava: LeitorMinutos,
    candidatos: FonteCandidatos,
    relogio: Relogio,
}

fn caminho_padrao() -> PathBuf {
    clippit_core::paths::data_dir().join("cofre.bin")
}

impl CofreServico {
    /// Serviço de produção: arquivo em `~/.local/share/clippit/cofre.bin`, tempo de trava lido da configuração
    /// e sugestões vindas do histórico e dos fixados.
    pub fn novo(historico: Arc<Mutex<HistoryManager>>) -> Self {
        let config = Mutex::new(ConfigCache::new());
        Self::com(
            caminho_padrao(),
            ParamsKdf::PADRAO,
            Box::new(move || {
                config
                    .lock()
                    .map(|mut c| c.get().vault.auto_lock_minutes)
                    .unwrap_or(5)
            }),
            Box::new(move || listar_candidatos(&historico)),
            Arc::new(Instant::now),
        )
    }

    /// Construtor injetável (produção e testes).
    pub fn com(
        caminho: PathBuf,
        kdf: ParamsKdf,
        minutos_auto_trava: LeitorMinutos,
        candidatos: FonteCandidatos,
        relogio: Relogio,
    ) -> Self {
        Self {
            caminho,
            kdf,
            estado: Mutex::new(Estado::default()),
            minutos_auto_trava,
            candidatos,
            relogio,
        }
    }

    fn agora(&self) -> Instant {
        (self.relogio)()
    }

    fn travar(&self) -> MutexGuard<'_, Estado> {
        self.estado.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Trava o cofre se passou do tempo sem uso. Devolve `true` se travou agora.
    pub fn trava_se_inativo(&self) -> bool {
        let minutos = (self.minutos_auto_trava)();
        let mut est = self.travar();
        if self.expirou(&est, minutos) {
            est.sessao = None;
            info!("Cofre travado por inatividade");
            return true;
        }
        false
    }

    fn expirou(&self, est: &Estado, minutos: u32) -> bool {
        let Some(sessao) = &est.sessao else {
            return false;
        };
        if minutos == 0 {
            return false;
        }
        self.agora().saturating_duration_since(sessao.ultimo_uso)
            >= Duration::from_secs(u64::from(minutos) * 60)
    }

    /// Atende um pedido do cofre.
    pub fn tratar(&self, mensagem: IpcMessage) -> IpcResponse {
        let tipo = mensagem.kind();
        let resposta = match mensagem {
            IpcMessage::VaultStatus => self.estado_atual(),
            IpcMessage::VaultCreate { passphrase } => self.criar(&passphrase),
            IpcMessage::VaultUnlock { passphrase } => self.destravar(&passphrase),
            IpcMessage::VaultLock => self.travar_agora(),
            IpcMessage::VaultList => self.listar(),
            IpcMessage::VaultGet { id } => self.obter(&id),
            IpcMessage::VaultAddText {
                text,
                label,
                origin,
            } => self.adicionar(&text, &label, &origin),
            IpcMessage::VaultRemove { id } => self.remover(&id),
            IpcMessage::VaultRename { id, label } => self.renomear(&id, &label),
            IpcMessage::VaultChangePassphrase { current, new } => self.trocar_senha(&current, &new),
            IpcMessage::VaultExport { path, passphrase } => self.exportar(&path, &passphrase),
            IpcMessage::VaultImport { path, passphrase } => self.importar(&path, &passphrase),
            IpcMessage::VaultCandidates => IpcResponse::VaultCandidatesResponse {
                items: (self.candidatos)(),
            },
            _ => erro_simples(vault_code::BAD_REQUEST, "Pedido que não é do cofre."),
        };
        // Só o tipo do pedido e o código do erro vão para o log, nunca o conteúdo.
        if let IpcResponse::VaultError { code, .. } = &resposta {
            debug!("Cofre: {tipo} falhou ({code})");
        }
        resposta
    }

    fn resposta_de_estado(&self, est: &Estado) -> IpcResponse {
        let minutos = (self.minutos_auto_trava)();
        let (unlocked, items, locks_in_secs) = match &est.sessao {
            Some(sessao) => {
                let faltam = if minutos == 0 {
                    None
                } else {
                    let total = Duration::from_secs(u64::from(minutos) * 60);
                    let passou = self.agora().saturating_duration_since(sessao.ultimo_uso);
                    Some(total.saturating_sub(passou).as_secs())
                };
                (true, Some(sessao.cofre.quantidade()), faltam)
            }
            None => (false, None, None),
        };
        IpcResponse::VaultStatusResponse {
            exists: Cofre::existe(&self.caminho),
            unlocked,
            items,
            auto_lock_minutes: minutos,
            locks_in_secs,
        }
    }

    fn estado_atual(&self) -> IpcResponse {
        let minutos = (self.minutos_auto_trava)();
        let mut est = self.travar();
        // O estado nunca pode dizer "destravado" para um cofre que já passou do tempo.
        if self.expirou(&est, minutos) {
            est.sessao = None;
            info!("Cofre travado por inatividade");
        }
        self.resposta_de_estado(&est)
    }

    fn criar(&self, senha: &Secret) -> IpcResponse {
        let mut est = self.travar();
        match Cofre::criar(&self.caminho, senha.expose(), self.kdf) {
            Ok(cofre) => {
                est.sessao = Some(Sessao {
                    cofre,
                    ultimo_uso: self.agora(),
                });
                est.limite = Limite::default();
                info!("Cofre criado");
                self.resposta_de_estado(&est)
            }
            Err(e) => resposta_de_erro(&e),
        }
    }

    fn destravar(&self, senha: &Secret) -> IpcResponse {
        let mut est = self.travar();
        // Tentativa, contagem de falhas e espera acontecem sob a mesma trava: pedidos em paralelo não
        // furam o limite.
        if let Some(resposta) = self.esperar_se_necessario(&est.limite) {
            return resposta;
        }
        match Cofre::abrir(&self.caminho, senha.expose()) {
            Ok(cofre) => {
                est.sessao = Some(Sessao {
                    cofre,
                    ultimo_uso: self.agora(),
                });
                est.limite = Limite::default();
                info!("Cofre destravado");
                self.resposta_de_estado(&est)
            }
            Err(e) => {
                if matches!(e, ErroCofre::SenhaIncorreta) {
                    self.registrar_falha(&mut est.limite);
                }
                resposta_de_erro(&e)
            }
        }
    }

    fn travar_agora(&self) -> IpcResponse {
        let mut est = self.travar();
        if est.sessao.take().is_some() {
            info!("Cofre travado");
        }
        self.resposta_de_estado(&est)
    }

    fn esperar_se_necessario(&self, limite: &Limite) -> Option<IpcResponse> {
        let ate = limite.bloqueado_ate?;
        let agora = self.agora();
        if agora >= ate {
            return None;
        }
        // Arredonda para cima: "tente em 0 s" seria mentira.
        let resto = ate.saturating_duration_since(agora);
        let faltam = resto.as_secs() + u64::from(resto.subsec_nanos() > 0);
        Some(erro_simples(
            vault_code::RATE_LIMITED,
            &format!("Muitas tentativas com senha errada. Tente de novo em {faltam} s."),
        ))
    }

    fn registrar_falha(&self, limite: &mut Limite) {
        limite.falhas = limite.falhas.saturating_add(1);
        if limite.falhas > TENTATIVAS_LIVRES {
            let passos = (limite.falhas - TENTATIVAS_LIVRES - 1).min(16);
            let espera = ESPERA_INICIAL_S
                .saturating_mul(1u64 << passos)
                .min(ESPERA_MAXIMA_S);
            limite.bloqueado_ate = Some(self.agora() + Duration::from_secs(espera));
        }
        warn!("Cofre: senha incorreta ({} seguidas)", limite.falhas);
    }

    /// Roda `f` com o cofre aberto. Sem sessão (ou com a sessão vencida) devolve `locked`/`no_vault`.
    fn com_sessao(
        &self,
        f: impl FnOnce(&mut Cofre, &mut Limite) -> Result<IpcResponse, Falha>,
    ) -> IpcResponse {
        let minutos = (self.minutos_auto_trava)();
        let mut est = self.travar();
        if self.expirou(&est, minutos) {
            est.sessao = None;
            info!("Cofre travado por inatividade");
        }
        let agora = self.agora();
        let Estado { sessao, limite } = &mut *est;
        let Some(sessao) = sessao.as_mut() else {
            return if Cofre::existe(&self.caminho) {
                erro_simples(
                    vault_code::LOCKED,
                    "O cofre está travado. Destrave-o com a senha.",
                )
            } else {
                resposta_de_erro(&ErroCofre::NaoExiste)
            };
        };
        sessao.ultimo_uso = agora;
        match f(&mut sessao.cofre, limite) {
            Ok(resposta) | Err(Falha(resposta)) => resposta,
        }
    }

    fn listar(&self) -> IpcResponse {
        self.com_sessao(|cofre, _| {
            let items = cofre
                .listar()
                .into_iter()
                .map(|i| VaultItemMeta {
                    id: i.id,
                    label: i.rotulo,
                    origin: i.origem,
                    created_ms: i.criado_ms,
                    chars: i.caracteres,
                })
                .collect();
            Ok(IpcResponse::VaultItems { items })
        })
    }

    fn obter(&self, id: &str) -> IpcResponse {
        self.com_sessao(|cofre, _| {
            let item = cofre.obter(id)?;
            Ok(IpcResponse::VaultItem {
                id: item.id.clone(),
                label: item.rotulo.clone(),
                text: Secret::new(item.texto.clone()),
            })
        })
    }

    fn adicionar(&self, texto: &Secret, rotulo: &str, origem: &str) -> IpcResponse {
        self.com_sessao(|cofre, _| {
            let (id, duplicado) = cofre.adicionar(texto.expose(), rotulo, origem)?;
            if !duplicado {
                info!("Cofre: item guardado ({origem})");
            }
            Ok(IpcResponse::VaultAdded {
                id,
                duplicate: duplicado,
            })
        })
    }

    fn remover(&self, id: &str) -> IpcResponse {
        self.com_sessao(|cofre, _| {
            cofre.remover(id)?;
            info!("Cofre: item removido");
            Ok(IpcResponse::VaultDone)
        })
    }

    fn renomear(&self, id: &str, rotulo: &str) -> IpcResponse {
        self.com_sessao(|cofre, _| {
            cofre.renomear(id, rotulo)?;
            Ok(IpcResponse::VaultDone)
        })
    }

    fn trocar_senha(&self, atual: &Secret, nova: &Secret) -> IpcResponse {
        self.com_sessao(|cofre, limite| {
            if let Some(espera) = self.esperar_se_necessario(limite) {
                return Err(Falha(espera));
            }
            match cofre.trocar_senha(atual.expose(), nova.expose()) {
                Ok(()) => {
                    *limite = Limite::default();
                    info!("Cofre: senha trocada");
                    Ok(IpcResponse::VaultDone)
                }
                // A senha atual errada conta como tentativa errada (mesma regra de `VaultUnlock`).
                Err(ErroCofre::SenhaIncorreta) => {
                    self.registrar_falha(limite);
                    Err(ErroCofre::SenhaIncorreta.into())
                }
                Err(e) => Err(e.into()),
            }
        })
    }

    fn exportar(&self, caminho: &str, senha: &Secret) -> IpcResponse {
        let destino = match caminho_externo(caminho) {
            Ok(p) => p,
            Err(e) => return resposta_de_erro(&e),
        };
        self.com_sessao(|cofre, _| {
            let n = cofre.exportar(&destino, senha.expose())?;
            info!("Cofre: {n} itens exportados");
            Ok(IpcResponse::VaultDone)
        })
    }

    fn importar(&self, caminho: &str, senha: &Secret) -> IpcResponse {
        let origem = match caminho_externo(caminho) {
            Ok(p) => p,
            Err(e) => return resposta_de_erro(&e),
        };
        self.com_sessao(|cofre, _| {
            let (added, skipped) = cofre.importar(&origem, senha.expose())?;
            info!("Cofre: importação ({added} novos, {skipped} repetidos)");
            Ok(IpcResponse::VaultImported { added, skipped })
        })
    }
}

fn caminho_externo(caminho: &str) -> Result<PathBuf, ErroCofre> {
    if caminho.is_empty() || caminho.len() > MAX_CAMINHO {
        return Err(ErroCofre::Invalido("Caminho inválido."));
    }
    let p = Path::new(caminho);
    if !p.is_absolute() {
        return Err(ErroCofre::Invalido("O caminho precisa ser absoluto."));
    }
    Ok(p.to_path_buf())
}

fn erro_simples(code: &str, message: &str) -> IpcResponse {
    IpcResponse::VaultError {
        code: code.to_string(),
        message: message.to_string(),
    }
}

/// Converte o erro do cofre em resposta, com a mensagem em português (nunca com conteúdo do cofre).
fn resposta_de_erro(e: &ErroCofre) -> IpcResponse {
    let code = match e {
        ErroCofre::NaoExiste => vault_code::NO_VAULT,
        ErroCofre::JaExiste => vault_code::VAULT_EXISTS,
        ErroCofre::SenhaIncorreta => vault_code::WRONG_PASSPHRASE,
        ErroCofre::SenhaFraca => vault_code::WEAK_PASSPHRASE,
        ErroCofre::ItemNaoEncontrado => vault_code::NOT_FOUND,
        ErroCofre::GrandeDemais => vault_code::TOO_LARGE,
        ErroCofre::CofreCheio => vault_code::VAULT_FULL,
        ErroCofre::Invalido(_) => vault_code::BAD_REQUEST,
        ErroCofre::Corrompido(_) => vault_code::CORRUPT,
        ErroCofre::VersaoNaoSuportada(_) => vault_code::UNSUPPORTED_VERSION,
        ErroCofre::Io(_) => vault_code::IO,
    };
    erro_simples(code, &e.to_string())
}

// ───────────────────────────── sugestões de segredos ─────────────────────────────

/// Começo e fim do texto com o meio escondido. Textos curtos aparecem inteiros mascarados.
fn mascarar(texto: &str) -> String {
    let chars: Vec<char> = texto.trim().chars().collect();
    let n = chars.len();
    let (inicio, fim) = if n >= 12 {
        (2, 2)
    } else if n >= 8 {
        (1, 1)
    } else {
        (0, 0)
    };
    let head: String = chars[..inicio].iter().collect();
    let tail: String = chars[n - fim..].iter().collect();
    format!("{head}••••{tail}")
}

fn impressao(texto: &str) -> u64 {
    let mut h = DefaultHasher::new();
    texto.hash(&mut h);
    h.finish()
}

/// Junta fixados e histórico numa lista de sugestões: um item por texto, o fixado antes do histórico.
fn candidatos_de(fixados: &[FixadoTexto], historico: &[(i64, String)]) -> Vec<VaultCandidate> {
    let mut vistos: HashSet<u64> = HashSet::new();
    let mut saida = Vec::new();
    let mut considerar = |referencia: String, origem: &str, texto: &str| {
        if saida.len() >= MAX_CANDIDATOS {
            return;
        }
        let Some(motivo) = motivo_de_segredo(texto) else {
            return;
        };
        if !vistos.insert(impressao(texto.trim())) {
            return;
        }
        saida.push(VaultCandidate {
            reference: referencia,
            origin: origem.to_string(),
            chars: texto.chars().count(),
            preview: mascarar(texto),
            reason: motivo.to_string(),
        });
    };
    for f in fixados {
        considerar(f.id.clone(), "fixado", &f.texto);
    }
    for (id, texto) in historico {
        considerar(format!("h{id}"), "historico", texto);
    }
    saida
}

/// Sugestões a partir do histórico (as últimas entradas de texto) e dos fixados.
pub fn listar_candidatos(historico: &Mutex<HistoryManager>) -> Vec<VaultCandidate> {
    listar_candidatos_com(historico, &fixados_de_texto())
}

/// Como `listar_candidatos`, com os fixados já lidos (os testes não leem os fixados de quem está rodando).
fn listar_candidatos_com(
    historico: &Mutex<HistoryManager>,
    fixados: &[FixadoTexto],
) -> Vec<VaultCandidate> {
    let recentes: Vec<(i64, String)> = historico
        .lock()
        .ok()
        .and_then(|m| m.get_recent_metadata(MAX_VARRIDOS).ok())
        .unwrap_or_default()
        .into_iter()
        .filter_map(|e| e.content_text.map(|t| (e.id, t)))
        .collect();
    candidatos_de(fixados, &recentes)
}

/// Linux: impede anexação via ptrace e dumps. macOS: desliga core dumps; proteção contra depuração
/// depende de assinatura com hardened runtime, habilitada pelo empacotador macOS.
pub fn proteger_memoria_do_processo() {
    #[cfg(target_os = "linux")]
    {
        // SAFETY: `prctl` com `PR_SET_DUMPABLE` só muda uma flag do próprio processo.
        let r = unsafe { libc::prctl(libc::PR_SET_DUMPABLE, 0, 0, 0, 0) };
        if r != 0 {
            warn!("Não consegui proteger a memória do daemon contra leitura por outros programas");
        }
    }
    #[cfg(target_os = "macos")]
    {
        // O hardened runtime será habilitado na assinatura; não gerar dumps mesmo em builds de desenvolvimento.
        let limite = libc::rlimit {
            rlim_cur: 0,
            rlim_max: 0,
        };
        if unsafe { libc::setrlimit(libc::RLIMIT_CORE, &limite) } != 0 {
            warn!("Não consegui desativar core dumps do daemon");
        }
    }
}

/// Liga a trava automática: confere a cada poucos segundos se o cofre passou do tempo sem uso.
pub fn iniciar_trava_automatica(servico: Arc<CofreServico>) {
    tokio::spawn(async move {
        let mut intervalo = tokio::time::interval(Duration::from_secs(5));
        loop {
            intervalo.tick().await;
            // O trabalho é só trocar um `Option`, mas a configuração é lida do disco: fora do executor.
            let s = Arc::clone(&servico);
            let _ = tokio::task::spawn_blocking(move || s.trava_se_inativo()).await;
        }
    });
}

#[cfg(all(test, target_os = "linux"))]
mod cli_real;
#[cfg(test)]
mod tests;

//! Cofre do histórico: um arquivo cifrado com os segredos que a pessoa escolheu guardar.
//!
//! O que ele é: um arquivo (`~/.local/share/clippit/cofre.bin`) cifrado com XChaCha20-Poly1305, com a chave
//! derivada da senha por Argon2id. Só texto, com rótulo. Cada gravação reescreve o arquivo inteiro (arquivo
//! temporário 0600 + `fsync` + `rename`), então uma queda no meio nunca deixa o cofre pela metade.
//!
//! O que ele não é: não cifra o histórico inteiro, não protege contra outro programa rodando na mesma conta
//! enquanto o cofre está destravado (a chave e os textos ficam na memória do daemon até travar) e não tem
//! recuperação de senha: quem perde a senha perde o conteúdo.

mod formato;

pub use formato::ParamsKdf;

use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fmt;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use zeroize::{Zeroize, Zeroizing};

use crate::privacy::criar_pasta_privada;
use formato::{TAM_CHAVE, TAM_SAL};

/// Maior texto guardado por item.
pub const MAX_TEXTO: usize = 128 * 1024;
/// Maior rótulo (em caracteres).
pub const MAX_ROTULO: usize = 80;
/// Itens por cofre.
pub const MAX_ITENS: usize = 500;
/// Tamanho mínimo da senha (em caracteres).
pub const MIN_SENHA: usize = 8;
/// Tamanho máximo da senha (em caracteres).
pub const MAX_SENHA: usize = 256;

const ORIGENS: [&str; 4] = ["manual", "fixado", "historico", "importado"];
const ROTULO_PADRAO: &str = "Sem nome";

/// Tudo o que pode dar errado com o cofre. A mensagem de `Display` nunca contém o conteúdo.
#[derive(Debug)]
pub enum ErroCofre {
    /// Não existe cofre ainda.
    NaoExiste,
    /// Já existe um cofre.
    JaExiste,
    /// Senha errada (ou arquivo adulterado: de propósito não dá para distinguir).
    SenhaIncorreta,
    /// Senha curta demais.
    SenhaFraca,
    /// Item inexistente.
    ItemNaoEncontrado,
    /// Texto grande demais.
    GrandeDemais,
    /// Limite de itens atingido.
    CofreCheio,
    /// Pedido inválido (texto vazio, origem desconhecida, arquivo já existente…).
    Invalido(&'static str),
    /// Arquivo com estrutura inválida.
    Corrompido(&'static str),
    /// Arquivo criado por uma versão mais nova do Clippit.
    VersaoNaoSuportada(u8),
    /// Erro de disco.
    Io(io::Error),
}

impl fmt::Display for ErroCofre {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NaoExiste => f.write_str("Ainda não existe um cofre."),
            Self::JaExiste => f.write_str("Já existe um cofre."),
            Self::SenhaIncorreta => f.write_str("Senha incorreta."),
            Self::SenhaFraca => write!(f, "A senha precisa ter pelo menos {MIN_SENHA} caracteres."),
            Self::ItemNaoEncontrado => f.write_str("Item não encontrado no cofre."),
            Self::GrandeDemais => write!(f, "O texto passa do limite de {} KiB.", MAX_TEXTO / 1024),
            Self::CofreCheio => write!(f, "O cofre já tem {MAX_ITENS} itens."),
            Self::Invalido(m) => f.write_str(m),
            Self::Corrompido(m) => write!(f, "Arquivo do cofre inválido: {m}."),
            Self::VersaoNaoSuportada(v) => {
                write!(
                    f,
                    "O cofre foi criado por uma versão mais nova do Clippit (formato {v})."
                )
            }
            Self::Io(e) => write!(f, "Erro ao acessar o arquivo do cofre: {}", e.kind()),
        }
    }
}

impl std::error::Error for ErroCofre {}

impl From<io::Error> for ErroCofre {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}

/// Um segredo guardado.
#[derive(Clone, Serialize, Deserialize)]
pub struct ItemCofre {
    pub id: String,
    pub rotulo: String,
    pub origem: String,
    pub criado_ms: i64,
    pub texto: String,
}

impl Drop for ItemCofre {
    fn drop(&mut self) {
        self.texto.zeroize();
        self.rotulo.zeroize();
    }
}

impl fmt::Debug for ItemCofre {
    // Nunca imprime o texto (nem o rótulo): um `{:?}` esquecido num log não pode vazar o segredo.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ItemCofre")
            .field("id", &self.id)
            .field("origem", &self.origem)
            .field("caracteres", &self.texto.chars().count())
            .finish_non_exhaustive()
    }
}

/// Metadados de um item (sem o texto).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResumoItem {
    pub id: String,
    pub rotulo: String,
    pub origem: String,
    pub criado_ms: i64,
    pub caracteres: usize,
}

#[derive(Serialize, Deserialize)]
struct Dados {
    v: u32,
    itens: Vec<ItemCofre>,
}

const VERSAO_DADOS: u32 = 1;

impl Dados {
    fn vazio() -> Self {
        Self {
            v: VERSAO_DADOS,
            itens: Vec::new(),
        }
    }

    fn para_json(&self) -> Result<Zeroizing<Vec<u8>>, ErroCofre> {
        serde_json::to_vec(self)
            .map(Zeroizing::new)
            .map_err(|_| ErroCofre::Corrompido("não deu para serializar o conteúdo"))
    }

    fn de_json(bytes: &[u8]) -> Result<Self, ErroCofre> {
        let dados: Self = serde_json::from_slice(bytes)
            .map_err(|_| ErroCofre::Corrompido("conteúdo ilegível"))?;
        if dados.v > VERSAO_DADOS {
            return Err(ErroCofre::VersaoNaoSuportada(
                u8::try_from(dados.v).unwrap_or(u8::MAX),
            ));
        }
        if dados.itens.len() > MAX_ITENS {
            return Err(ErroCofre::Corrompido("itens demais"));
        }
        Ok(dados)
    }
}

/// Um cofre aberto: a chave e os textos ficam na memória até o `Cofre` ser descartado (tudo é zerado no `Drop`).
pub struct Cofre {
    caminho: PathBuf,
    chave: Zeroizing<[u8; TAM_CHAVE]>,
    sal: [u8; TAM_SAL],
    kdf: ParamsKdf,
    dados: Dados,
}

impl fmt::Debug for Cofre {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Cofre")
            .field("itens", &self.dados.itens.len())
            .finish_non_exhaustive()
    }
}

/// Confere a senha: tamanho mínimo/máximo em caracteres.
pub fn validar_senha(senha: &str) -> Result<(), ErroCofre> {
    let n = senha.chars().count();
    if n < MIN_SENHA || senha.trim().is_empty() {
        return Err(ErroCofre::SenhaFraca);
    }
    if n > MAX_SENHA {
        return Err(ErroCofre::Invalido("A senha passa de 256 caracteres."));
    }
    Ok(())
}

/// Limpa o rótulo: sem controles nem quebras de linha, aparado e no máximo `MAX_ROTULO` caracteres.
fn normalizar_rotulo(rotulo: &str) -> String {
    let limpo: String = rotulo
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let limpo = limpo.split_whitespace().collect::<Vec<_>>().join(" ");
    let limpo: String = limpo.chars().take(MAX_ROTULO).collect();
    if limpo.is_empty() {
        ROTULO_PADRAO.to_string()
    } else {
        limpo
    }
}

/// Comparação em tempo constante (a chave derivada nunca é comparada com `==`).
fn iguais(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

fn agora_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

fn novo_id() -> String {
    use chacha20poly1305::aead::rand_core::RngCore;
    let mut b = [0u8; 8];
    chacha20poly1305::aead::OsRng.fill_bytes(&mut b);
    let hex: String = b.iter().map(|x| format!("{x:02x}")).collect();
    format!("c{hex}")
}

/// Grava `bytes` sem nunca deixar o arquivo pela metade: temporário 0600 na mesma pasta, `fsync`, `rename`
/// e `fsync` da pasta. Com `substituir = false` recusa um destino que já existe.
fn gravar_atomico(destino: &Path, bytes: &[u8], substituir: bool) -> Result<(), ErroCofre> {
    let pasta = destino
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    criar_pasta_privada(pasta)?;
    if !substituir && destino.exists() {
        return Err(ErroCofre::Invalido("O arquivo de destino já existe."));
    }
    let nome = destino
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "cofre.bin".into());
    let tmp = pasta.join(format!(".{nome}.{}.tmp", std::process::id()));

    let resultado = (|| -> io::Result<()> {
        let mut opcoes = std::fs::OpenOptions::new();
        opcoes.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opcoes.mode(0o600);
        }
        let mut arquivo = opcoes.open(&tmp)?;
        arquivo.write_all(bytes)?;
        arquivo.sync_all()?;
        drop(arquivo);
        if substituir {
            std::fs::rename(&tmp, destino)?;
        } else {
            // `hard_link` falha se o destino já existe: não há corrida entre o teste e a criação.
            match std::fs::hard_link(&tmp, destino) {
                Ok(()) => std::fs::remove_file(&tmp)?,
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => return Err(e),
                // Sem suporte a link físico (FAT/exFAT de um pendrive, alguns FUSE): confere e renomeia.
                Err(_) => {
                    if destino.exists() {
                        return Err(io::Error::from(io::ErrorKind::AlreadyExists));
                    }
                    std::fs::rename(&tmp, destino)?;
                }
            }
        }
        if let Ok(dir) = std::fs::File::open(pasta) {
            let _ = dir.sync_all();
        }
        Ok(())
    })();
    if let Err(e) = resultado {
        let _ = std::fs::remove_file(&tmp);
        if e.kind() == io::ErrorKind::AlreadyExists {
            return Err(ErroCofre::Invalido("O arquivo de destino já existe."));
        }
        return Err(e.into());
    }
    Ok(())
}

fn ler_arquivo(caminho: &Path) -> Result<Zeroizing<Vec<u8>>, ErroCofre> {
    use std::io::Read;
    let arquivo = match std::fs::File::open(caminho) {
        Ok(a) => a,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Err(ErroCofre::NaoExiste),
        Err(e) => return Err(e.into()),
    };
    // Lê no máximo um byte além do limite: um arquivo gigante não vira alocação gigante.
    let mut dados = Zeroizing::new(Vec::new());
    arquivo
        .take(formato::MAX_ARQUIVO as u64 + 1)
        .read_to_end(&mut dados)?;
    if dados.len() > formato::MAX_ARQUIVO {
        return Err(ErroCofre::Corrompido("arquivo grande demais"));
    }
    Ok(dados)
}

impl Cofre {
    /// Já existe um cofre nesse caminho?
    pub fn existe(caminho: &Path) -> bool {
        caminho.is_file()
    }

    /// Cria um cofre vazio protegido pela senha.
    pub fn criar(caminho: &Path, senha: &str, kdf: ParamsKdf) -> Result<Self, ErroCofre> {
        validar_senha(senha)?;
        if Self::existe(caminho) {
            return Err(ErroCofre::JaExiste);
        }
        let sal = formato::novo_sal();
        let chave = formato::derivar_chave(senha.as_bytes(), &sal, &kdf)?;
        let cofre = Self {
            caminho: caminho.to_path_buf(),
            chave,
            sal,
            kdf,
            dados: Dados::vazio(),
        };
        // `substituir = false`: duas criações ao mesmo tempo não se atropelam.
        cofre.gravar(false)?;
        Ok(cofre)
    }

    /// Abre o cofre com a senha.
    pub fn abrir(caminho: &Path, senha: &str) -> Result<Self, ErroCofre> {
        let bytes = ler_arquivo(caminho)?;
        let (cab, _) = formato::ler_cabecalho(&bytes)?;
        let chave = formato::derivar_chave(senha.as_bytes(), &cab.sal, &cab.kdf)?;
        let json = formato::abrir_com_chave(&bytes, &chave)?;
        let dados = Dados::de_json(&json)?;
        Ok(Self {
            caminho: caminho.to_path_buf(),
            chave,
            sal: cab.sal,
            kdf: cab.kdf,
            dados,
        })
    }

    fn gravar(&self, substituir: bool) -> Result<(), ErroCofre> {
        let json = self.dados.para_json()?;
        let arquivo = formato::selar(&self.chave, &self.sal, &self.kdf, &json)?;
        gravar_atomico(&self.caminho, &arquivo, substituir)
    }

    fn salvar(&self) -> Result<(), ErroCofre> {
        self.gravar(true)
    }

    /// Quantos itens há.
    pub fn quantidade(&self) -> usize {
        self.dados.itens.len()
    }

    /// Itens (do mais novo para o mais antigo), sem o texto.
    pub fn listar(&self) -> Vec<ResumoItem> {
        let mut lista: Vec<ResumoItem> = self
            .dados
            .itens
            .iter()
            .map(|i| ResumoItem {
                id: i.id.clone(),
                rotulo: i.rotulo.clone(),
                origem: i.origem.clone(),
                criado_ms: i.criado_ms,
                caracteres: i.texto.chars().count(),
            })
            .collect();
        lista.sort_by_key(|i| std::cmp::Reverse(i.criado_ms));
        lista
    }

    /// Devolve um item com o texto.
    pub fn obter(&self, id: &str) -> Result<&ItemCofre, ErroCofre> {
        self.dados
            .itens
            .iter()
            .find(|i| i.id == id)
            .ok_or(ErroCofre::ItemNaoEncontrado)
    }

    /// Guarda um texto. Devolve o id e se já existia um item com exatamente o mesmo texto (nesse caso nada é duplicado).
    pub fn adicionar(
        &mut self,
        texto: &str,
        rotulo: &str,
        origem: &str,
    ) -> Result<(String, bool), ErroCofre> {
        if texto.is_empty() || texto.trim().is_empty() {
            return Err(ErroCofre::Invalido("O texto está vazio."));
        }
        if texto.len() > MAX_TEXTO {
            return Err(ErroCofre::GrandeDemais);
        }
        if !ORIGENS.contains(&origem) {
            return Err(ErroCofre::Invalido("Origem desconhecida."));
        }
        if let Some(existente) = self.dados.itens.iter().find(|i| i.texto == texto) {
            return Ok((existente.id.clone(), true));
        }
        if self.dados.itens.len() >= MAX_ITENS {
            return Err(ErroCofre::CofreCheio);
        }
        let item = ItemCofre {
            id: novo_id(),
            rotulo: normalizar_rotulo(rotulo),
            origem: origem.to_string(),
            criado_ms: agora_ms(),
            texto: texto.to_string(),
        };
        let id = item.id.clone();
        self.dados.itens.push(item);
        if let Err(e) = self.salvar() {
            // Não gravou: o cofre em memória volta ao que está no disco.
            self.dados.itens.pop();
            return Err(e);
        }
        Ok((id, false))
    }

    /// Remove um item de verdade (o arquivo é reescrito sem ele).
    pub fn remover(&mut self, id: &str) -> Result<(), ErroCofre> {
        let pos = self
            .dados
            .itens
            .iter()
            .position(|i| i.id == id)
            .ok_or(ErroCofre::ItemNaoEncontrado)?;
        let removido = self.dados.itens.remove(pos);
        if let Err(e) = self.salvar() {
            self.dados.itens.insert(pos, removido);
            return Err(e);
        }
        Ok(())
    }

    /// Troca o rótulo de um item.
    pub fn renomear(&mut self, id: &str, rotulo: &str) -> Result<(), ErroCofre> {
        let novo = normalizar_rotulo(rotulo);
        let item = self
            .dados
            .itens
            .iter_mut()
            .find(|i| i.id == id)
            .ok_or(ErroCofre::ItemNaoEncontrado)?;
        let antigo = std::mem::replace(&mut item.rotulo, novo);
        if let Err(e) = self.salvar() {
            if let Some(item) = self.dados.itens.iter_mut().find(|i| i.id == id) {
                item.rotulo = antigo;
            }
            return Err(e);
        }
        Ok(())
    }

    /// Confere se `senha` é a senha deste cofre (tempo constante).
    pub fn confere_senha(&self, senha: &str) -> bool {
        match formato::derivar_chave(senha.as_bytes(), &self.sal, &self.kdf) {
            Ok(k) => iguais(k.as_ref(), self.chave.as_ref()),
            Err(_) => false,
        }
    }

    /// Troca a senha: confere a atual, sorteia um sal novo e regrava tudo com a chave nova.
    pub fn trocar_senha(&mut self, atual: &str, nova: &str) -> Result<(), ErroCofre> {
        if !self.confere_senha(atual) {
            return Err(ErroCofre::SenhaIncorreta);
        }
        validar_senha(nova)?;
        let sal = formato::novo_sal();
        let chave = formato::derivar_chave(nova.as_bytes(), &sal, &self.kdf)?;
        let (sal_antigo, chave_antiga) = (
            std::mem::replace(&mut self.sal, sal),
            std::mem::replace(&mut self.chave, chave),
        );
        if let Err(e) = self.salvar() {
            self.sal = sal_antigo;
            self.chave = chave_antiga;
            return Err(e);
        }
        Ok(())
    }

    /// Grava uma cópia do cofre cifrada com a senha de exportação. Recusa sobrescrever um arquivo existente.
    pub fn exportar(&self, destino: &Path, senha_exportacao: &str) -> Result<usize, ErroCofre> {
        validar_senha(senha_exportacao)?;
        let sal = formato::novo_sal();
        let chave = formato::derivar_chave(senha_exportacao.as_bytes(), &sal, &self.kdf)?;
        let json = self.dados.para_json()?;
        let arquivo = formato::selar(&chave, &sal, &self.kdf, &json)?;
        gravar_atomico(destino, &arquivo, false)?;
        Ok(self.dados.itens.len())
    }

    /// Junta ao cofre os itens de um arquivo exportado. Devolve `(adicionados, ignorados)`.
    ///
    /// Cada item passa pelas mesmas regras de `adicionar` (um arquivo de fora não pode furar os limites do cofre):
    /// vazio, só espaços ou grande demais é ignorado, e o mesmo texto só entra uma vez, mesmo que apareça duas vezes
    /// no arquivo. Também é ignorado o que já existia no cofre. Se o que sobrar não couber, nada é importado: o
    /// limite de itens conta só o que de fato entraria.
    pub fn importar(&mut self, origem: &Path, senha: &str) -> Result<(usize, usize), ErroCofre> {
        let bytes = ler_arquivo(origem)?;
        let (cab, _) = formato::ler_cabecalho(&bytes)?;
        let chave = formato::derivar_chave(senha.as_bytes(), &cab.sal, &cab.kdf)?;
        let json = formato::abrir_com_chave(&bytes, &chave)?;
        let externos = Dados::de_json(&json)?;

        let mut vistos: HashSet<&str> = self.dados.itens.iter().map(|i| i.texto.as_str()).collect();
        let mut novos: Vec<ItemCofre> = Vec::new();
        for e in &externos.itens {
            let valido = !e.texto.trim().is_empty() && e.texto.len() <= MAX_TEXTO;
            if valido && vistos.insert(e.texto.as_str()) {
                novos.push(ItemCofre {
                    id: novo_id(),
                    rotulo: normalizar_rotulo(&e.rotulo),
                    origem: "importado".to_string(),
                    criado_ms: e.criado_ms,
                    texto: e.texto.clone(),
                });
            }
        }
        let ignorados = externos.itens.len() - novos.len();
        if self.dados.itens.len() + novos.len() > MAX_ITENS {
            return Err(ErroCofre::CofreCheio);
        }
        let antes = self.dados.itens.len();
        let adicionados = novos.len();
        self.dados.itens.extend(novos);
        if adicionados > 0 {
            if let Err(e) = self.salvar() {
                self.dados.itens.truncate(antes);
                return Err(e);
            }
        }
        Ok((adicionados, ignorados))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    const KDF: ParamsKdf = ParamsKdf::SO_PARA_TESTES;
    const SENHA: &str = "frase de teste 1";

    fn pasta() -> tempfile_like::Pasta {
        tempfile_like::Pasta::nova()
    }

    /// Pasta temporária sem depender de outra crate (apaga ao sair).
    mod tempfile_like {
        use std::path::{Path, PathBuf};
        use std::sync::atomic::{AtomicU32, Ordering};

        pub struct Pasta(PathBuf);
        static N: AtomicU32 = AtomicU32::new(0);

        impl Pasta {
            pub fn nova() -> Self {
                let p = std::env::temp_dir().join(format!(
                    "clippit-cofre-teste-{}-{}",
                    std::process::id(),
                    N.fetch_add(1, Ordering::SeqCst)
                ));
                std::fs::create_dir_all(&p).unwrap();
                Self(p)
            }
            pub fn caminho(&self) -> &Path {
                &self.0
            }
        }
        impl Drop for Pasta {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
    }

    #[test]
    fn criar_adicionar_fechar_e_abrir() {
        let dir = pasta();
        let arq = dir.caminho().join("cofre.bin");
        let mut c = Cofre::criar(&arq, SENHA, KDF).unwrap();
        let (id, repetido) = c
            .adicionar("minha chave secreta", "Chave de teste", "manual")
            .unwrap();
        assert!(!repetido);
        drop(c);

        let c = Cofre::abrir(&arq, SENHA).unwrap();
        assert_eq!(c.quantidade(), 1);
        let item = c.obter(&id).unwrap();
        assert_eq!(item.texto, "minha chave secreta");
        assert_eq!(item.rotulo, "Chave de teste");
        assert_eq!(item.origem, "manual");
    }

    #[test]
    fn arquivo_nao_contem_o_texto_nem_o_rotulo_em_claro() {
        let dir = pasta();
        let arq = dir.caminho().join("cofre.bin");
        let mut c = Cofre::criar(&arq, SENHA, KDF).unwrap();
        c.adicionar(
            "texto-unico-super-secreto-123",
            "rotulo-unico-456",
            "manual",
        )
        .unwrap();
        let bytes = fs::read(&arq).unwrap();
        let tem = |agulha: &str| bytes.windows(agulha.len()).any(|w| w == agulha.as_bytes());
        assert!(!tem("texto-unico-super-secreto-123"));
        assert!(!tem("rotulo-unico-456"));
        assert!(!tem("manual"));
    }

    #[test]
    fn permissoes_do_arquivo_e_da_pasta_sao_privadas() {
        let dir = pasta();
        let sub = dir.caminho().join("dados");
        let arq = sub.join("cofre.bin");
        let mut c = Cofre::criar(&arq, SENHA, KDF).unwrap();
        let modo_arq = fs::metadata(&arq).unwrap().permissions().mode() & 0o777;
        assert_eq!(modo_arq, 0o600);
        let modo_pasta = fs::metadata(&sub).unwrap().permissions().mode() & 0o777;
        assert_eq!(modo_pasta, 0o700);
        // Depois de regravar, continua 0600.
        c.adicionar("algo", "x", "manual").unwrap();
        let modo_arq = fs::metadata(&arq).unwrap().permissions().mode() & 0o777;
        assert_eq!(modo_arq, 0o600);
    }

    #[test]
    fn nao_sobra_arquivo_temporario() {
        let dir = pasta();
        let arq = dir.caminho().join("cofre.bin");
        let mut c = Cofre::criar(&arq, SENHA, KDF).unwrap();
        c.adicionar("algo", "x", "manual").unwrap();
        c.remover(&c.listar()[0].id.clone()).unwrap();
        let nomes: Vec<String> = fs::read_dir(dir.caminho())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            nomes,
            vec!["cofre.bin".to_string()],
            "sobrou lixo: {nomes:?}"
        );
    }

    #[test]
    fn senha_errada_nao_abre_e_nao_altera_o_arquivo() {
        let dir = pasta();
        let arq = dir.caminho().join("cofre.bin");
        Cofre::criar(&arq, SENHA, KDF).unwrap();
        let antes = fs::read(&arq).unwrap();
        assert!(matches!(
            Cofre::abrir(&arq, "frase errada 2"),
            Err(ErroCofre::SenhaIncorreta)
        ));
        assert_eq!(fs::read(&arq).unwrap(), antes);
    }

    #[test]
    fn senha_curta_e_recusada() {
        let dir = pasta();
        let arq = dir.caminho().join("cofre.bin");
        assert!(matches!(
            Cofre::criar(&arq, "curta", KDF),
            Err(ErroCofre::SenhaFraca)
        ));
        assert!(matches!(
            Cofre::criar(&arq, "        ", KDF),
            Err(ErroCofre::SenhaFraca)
        ));
        assert!(
            !arq.exists(),
            "não pode criar arquivo quando a senha é recusada"
        );
        let longa = "a".repeat(MAX_SENHA + 1);
        assert!(matches!(
            Cofre::criar(&arq, &longa, KDF),
            Err(ErroCofre::Invalido(_))
        ));
    }

    #[test]
    fn nao_cria_por_cima_de_um_cofre() {
        let dir = pasta();
        let arq = dir.caminho().join("cofre.bin");
        Cofre::criar(&arq, SENHA, KDF).unwrap();
        assert!(matches!(
            Cofre::criar(&arq, SENHA, KDF),
            Err(ErroCofre::JaExiste)
        ));
        // E o cofre antigo continua abrindo.
        assert!(Cofre::abrir(&arq, SENHA).is_ok());
    }

    #[test]
    fn abrir_sem_cofre_diz_que_nao_existe() {
        let dir = pasta();
        assert!(matches!(
            Cofre::abrir(&dir.caminho().join("nao-existe.bin"), SENHA),
            Err(ErroCofre::NaoExiste)
        ));
    }

    #[test]
    fn arquivo_corrompido_e_rejeitado_sem_panico() {
        let dir = pasta();
        let arq = dir.caminho().join("cofre.bin");
        Cofre::criar(&arq, SENHA, KDF).unwrap();
        let mut bytes = fs::read(&arq).unwrap();
        let meio = bytes.len() / 2;
        bytes[meio] ^= 0xff;
        fs::write(&arq, &bytes).unwrap();
        assert!(Cofre::abrir(&arq, SENHA).is_err());
        fs::write(&arq, b"isso nao e um cofre").unwrap();
        assert!(matches!(
            Cofre::abrir(&arq, SENHA),
            Err(ErroCofre::Corrompido(_))
        ));
        fs::write(&arq, b"").unwrap();
        assert!(matches!(
            Cofre::abrir(&arq, SENHA),
            Err(ErroCofre::Corrompido(_))
        ));
    }

    #[test]
    fn versao_futura_e_recusada_com_mensagem_propria() {
        let dir = pasta();
        let arq = dir.caminho().join("cofre.bin");
        Cofre::criar(&arq, SENHA, KDF).unwrap();
        let mut bytes = fs::read(&arq).unwrap();
        bytes[4] = 2;
        fs::write(&arq, &bytes).unwrap();
        assert!(matches!(
            Cofre::abrir(&arq, SENHA),
            Err(ErroCofre::VersaoNaoSuportada(2))
        ));
    }

    #[test]
    fn texto_repetido_nao_duplica() {
        let dir = pasta();
        let arq = dir.caminho().join("cofre.bin");
        let mut c = Cofre::criar(&arq, SENHA, KDF).unwrap();
        let (a, rep_a) = c.adicionar("mesmo texto", "um", "manual").unwrap();
        let (b, rep_b) = c.adicionar("mesmo texto", "dois", "fixado").unwrap();
        assert!(!rep_a);
        assert!(rep_b);
        assert_eq!(a, b);
        assert_eq!(c.quantidade(), 1);
        assert_eq!(c.obter(&a).unwrap().rotulo, "um");
    }

    #[test]
    fn limites_de_texto_rotulo_origem_e_itens() {
        let dir = pasta();
        let arq = dir.caminho().join("cofre.bin");
        let mut c = Cofre::criar(&arq, SENHA, KDF).unwrap();
        assert!(matches!(
            c.adicionar("", "x", "manual"),
            Err(ErroCofre::Invalido(_))
        ));
        assert!(matches!(
            c.adicionar("   \n ", "x", "manual"),
            Err(ErroCofre::Invalido(_))
        ));
        assert!(matches!(
            c.adicionar(&"a".repeat(MAX_TEXTO + 1), "x", "manual"),
            Err(ErroCofre::GrandeDemais)
        ));
        assert!(c
            .adicionar(&"a".repeat(MAX_TEXTO), "limite", "manual")
            .is_ok());
        assert!(matches!(
            c.adicionar("ok", "x", "inventada"),
            Err(ErroCofre::Invalido(_))
        ));
        // Rótulo comprido, com quebra de linha e controle.
        let (id, _) = c
            .adicionar(
                "outro",
                &format!("linha1\nlinha2\t{}\u{7}", "z".repeat(200)),
                "manual",
            )
            .unwrap();
        let rot = &c.obter(&id).unwrap().rotulo;
        assert!(rot.chars().count() <= MAX_ROTULO);
        assert!(!rot.contains('\n') && !rot.contains('\t') && !rot.contains('\u{7}'));
        // Rótulo vazio vira o padrão.
        let (id2, _) = c.adicionar("mais um", "   ", "manual").unwrap();
        assert_eq!(c.obter(&id2).unwrap().rotulo, ROTULO_PADRAO);
    }

    #[test]
    fn limite_de_itens() {
        let dir = pasta();
        let arq = dir.caminho().join("cofre.bin");
        let mut c = Cofre::criar(&arq, SENHA, KDF).unwrap();
        // Enche em memória (sem 500 gravações em disco) e testa a recusa do 501º.
        for i in 0..MAX_ITENS {
            c.dados.itens.push(ItemCofre {
                id: format!("c{i:04}"),
                rotulo: "x".into(),
                origem: "manual".into(),
                criado_ms: i as i64,
                texto: format!("texto {i}"),
            });
        }
        assert!(matches!(
            c.adicionar("mais um", "x", "manual"),
            Err(ErroCofre::CofreCheio)
        ));
        // Texto repetido de um item existente continua respondendo "já existe", não "cheio".
        assert!(c.adicionar("texto 3", "x", "manual").unwrap().1);
    }

    #[test]
    fn remover_reescreve_o_arquivo_sem_o_item() {
        let dir = pasta();
        let arq = dir.caminho().join("cofre.bin");
        let mut c = Cofre::criar(&arq, SENHA, KDF).unwrap();
        let (id, _) = c.adicionar("apagar isto", "a", "manual").unwrap();
        c.adicionar("manter isto", "b", "manual").unwrap();
        c.remover(&id).unwrap();
        assert!(matches!(c.obter(&id), Err(ErroCofre::ItemNaoEncontrado)));
        assert!(matches!(c.remover(&id), Err(ErroCofre::ItemNaoEncontrado)));
        let c2 = Cofre::abrir(&arq, SENHA).unwrap();
        assert_eq!(c2.quantidade(), 1);
        assert!(c2.dados.itens.iter().all(|i| i.texto != "apagar isto"));
    }

    #[test]
    fn renomear() {
        let dir = pasta();
        let arq = dir.caminho().join("cofre.bin");
        let mut c = Cofre::criar(&arq, SENHA, KDF).unwrap();
        let (id, _) = c.adicionar("texto", "antigo", "manual").unwrap();
        c.renomear(&id, "novo nome").unwrap();
        let c2 = Cofre::abrir(&arq, SENHA).unwrap();
        assert_eq!(c2.obter(&id).unwrap().rotulo, "novo nome");
        assert!(matches!(
            c.renomear("c-inexistente", "x"),
            Err(ErroCofre::ItemNaoEncontrado)
        ));
    }

    #[test]
    fn listar_nao_traz_texto_e_vem_do_mais_novo_para_o_mais_antigo() {
        let dir = pasta();
        let arq = dir.caminho().join("cofre.bin");
        let mut c = Cofre::criar(&arq, SENHA, KDF).unwrap();
        c.adicionar("primeiro", "p", "manual").unwrap();
        c.adicionar("segundo!!", "s", "manual").unwrap();
        c.dados.itens[0].criado_ms = 1_000;
        c.dados.itens[1].criado_ms = 2_000;
        let lista = c.listar();
        assert_eq!(lista[0].rotulo, "s");
        assert_eq!(lista[0].caracteres, 9);
        assert_eq!(lista[1].rotulo, "p");
    }

    #[test]
    fn trocar_senha() {
        let dir = pasta();
        let arq = dir.caminho().join("cofre.bin");
        let mut c = Cofre::criar(&arq, SENHA, KDF).unwrap();
        let (id, _) = c.adicionar("texto", "t", "manual").unwrap();
        let antes = fs::read(&arq).unwrap();

        // A atual precisa estar certa; a nova precisa ser forte.
        assert!(matches!(
            c.trocar_senha("errada errada", "senha nova 123"),
            Err(ErroCofre::SenhaIncorreta)
        ));
        assert!(matches!(
            c.trocar_senha(SENHA, "curta"),
            Err(ErroCofre::SenhaFraca)
        ));
        assert_eq!(
            fs::read(&arq).unwrap(),
            antes,
            "falhas não podem mexer no arquivo"
        );

        c.trocar_senha(SENHA, "senha nova 123").unwrap();
        // O sal mudou junto com a senha.
        let depois = fs::read(&arq).unwrap();
        assert_ne!(antes[15..31], depois[15..31]);
        assert!(matches!(
            Cofre::abrir(&arq, SENHA),
            Err(ErroCofre::SenhaIncorreta)
        ));
        let c2 = Cofre::abrir(&arq, "senha nova 123").unwrap();
        assert_eq!(c2.obter(&id).unwrap().texto, "texto");
        // A sessão aberta continua gravando com a chave nova.
        c.adicionar("depois da troca", "d", "manual").unwrap();
        assert_eq!(
            Cofre::abrir(&arq, "senha nova 123").unwrap().quantidade(),
            2
        );
    }

    #[test]
    fn confere_senha() {
        let dir = pasta();
        let arq = dir.caminho().join("cofre.bin");
        let c = Cofre::criar(&arq, SENHA, KDF).unwrap();
        assert!(c.confere_senha(SENHA));
        assert!(!c.confere_senha("outra senha 99"));
        assert!(!c.confere_senha(""));
    }

    #[test]
    fn exportar_e_importar_em_outro_cofre() {
        let dir = pasta();
        let a = dir.caminho().join("a.bin");
        let b = dir.caminho().join("b.bin");
        let ex = dir.caminho().join("export.clippitvault");
        let mut ca = Cofre::criar(&a, SENHA, KDF).unwrap();
        ca.adicionar("segredo um", "um", "manual").unwrap();
        ca.adicionar("segredo dois", "dois", "manual").unwrap();
        assert_eq!(ca.exportar(&ex, "senha da exportacao").unwrap(), 2);
        assert_eq!(
            fs::metadata(&ex).unwrap().permissions().mode() & 0o777,
            0o600
        );

        // Exportar não sobrescreve.
        assert!(matches!(
            ca.exportar(&ex, "senha da exportacao"),
            Err(ErroCofre::Invalido(_))
        ));

        let mut cb = Cofre::criar(&b, "outra frase 22", KDF).unwrap();
        cb.adicionar("segredo dois", "ja existia", "manual")
            .unwrap();
        assert!(matches!(
            cb.importar(&ex, "senha errada!!"),
            Err(ErroCofre::SenhaIncorreta)
        ));
        let (add, ign) = cb.importar(&ex, "senha da exportacao").unwrap();
        assert_eq!((add, ign), (1, 1));
        let cb2 = Cofre::abrir(&b, "outra frase 22").unwrap();
        assert_eq!(cb2.quantidade(), 2);
        let textos: Vec<&str> = cb2.dados.itens.iter().map(|i| i.texto.as_str()).collect();
        assert!(textos.contains(&"segredo um") && textos.contains(&"segredo dois"));
        let importado = cb2
            .dados
            .itens
            .iter()
            .find(|i| i.texto == "segredo um")
            .unwrap();
        assert_eq!(importado.origem, "importado");
        // Importar de novo não duplica.
        let (add, ign) = cb.importar(&ex, "senha da exportacao").unwrap();
        assert_eq!((add, ign), (0, 2));
    }

    #[test]
    fn importar_arquivo_que_nao_cabe_nao_importa_nada() {
        let dir = pasta();
        let a = dir.caminho().join("a.bin");
        let b = dir.caminho().join("b.bin");
        let ex = dir.caminho().join("export.clippitvault");
        let mut ca = Cofre::criar(&a, SENHA, KDF).unwrap();
        for i in 0..3 {
            ca.adicionar(&format!("de a {i}"), "x", "manual").unwrap();
        }
        ca.exportar(&ex, "senha da exportacao").unwrap();
        let mut cb = Cofre::criar(&b, SENHA, KDF).unwrap();
        for i in 0..(MAX_ITENS - 1) {
            cb.dados.itens.push(ItemCofre {
                id: format!("c{i:04}"),
                rotulo: "x".into(),
                origem: "manual".into(),
                criado_ms: 0,
                texto: format!("de b {i}"),
            });
        }
        assert!(matches!(
            cb.importar(&ex, "senha da exportacao"),
            Err(ErroCofre::CofreCheio)
        ));
        assert_eq!(cb.quantidade(), MAX_ITENS - 1);
    }

    /// Grava um arquivo de exportação "de fora", montado à mão: o próprio cofre nunca produziria itens inválidos.
    fn exportacao_de_fora(caminho: &Path, senha: &str, textos: &[&str]) {
        let itens = textos
            .iter()
            .enumerate()
            .map(|(i, t)| ItemCofre {
                id: format!("f{i:03}"),
                rotulo: format!("item {i}"),
                origem: "manual".into(),
                criado_ms: 1,
                texto: (*t).to_string(),
            })
            .collect();
        let dados = Dados {
            v: VERSAO_DADOS,
            itens,
        };
        let sal = formato::novo_sal();
        let chave = formato::derivar_chave(senha.as_bytes(), &sal, &KDF).unwrap();
        let arquivo = formato::selar(&chave, &sal, &KDF, &dados.para_json().unwrap()).unwrap();
        gravar_atomico(caminho, &arquivo, false).unwrap();
    }

    #[test]
    fn importar_ignora_o_que_adicionar_nunca_aceitaria_e_o_repetido_no_proprio_arquivo() {
        let dir = pasta();
        let fora = dir.caminho().join("fora.clippitvault");
        let enorme = "x".repeat(MAX_TEXTO + 1);
        exportacao_de_fora(
            &fora,
            "senha da exportacao",
            &["bom", "bom", "   ", "", &enorme, "outro", "ja tinha"],
        );
        let arq = dir.caminho().join("cofre.bin");
        let mut c = Cofre::criar(&arq, SENHA, KDF).unwrap();
        c.adicionar("ja tinha", "x", "manual").unwrap();

        let (adicionados, ignorados) = c.importar(&fora, "senha da exportacao").unwrap();
        // Entram "bom" (uma vez só) e "outro"; ficam de fora o repetido no arquivo, o só-espaços, o vazio, o grande
        // demais e o que o cofre já tinha. Antes só o último era contado: o resto sumia sem aviso.
        assert_eq!((adicionados, ignorados), (2, 5));
        let textos: Vec<&str> = c.dados.itens.iter().map(|i| i.texto.as_str()).collect();
        assert_eq!(textos, vec!["ja tinha", "bom", "outro"]);
        // O que entrou foi mesmo gravado.
        assert_eq!(Cofre::abrir(&arq, SENHA).unwrap().quantidade(), 3);
    }

    #[test]
    fn importar_conta_o_limite_de_itens_so_sobre_o_que_entraria() {
        let dir = pasta();
        let fora = dir.caminho().join("fora.clippitvault");
        let arq = dir.caminho().join("cofre.bin");
        let mut c = Cofre::criar(&arq, SENHA, KDF).unwrap();
        for i in 0..(MAX_ITENS - 2) {
            c.dados.itens.push(ItemCofre {
                id: format!("c{i:04}"),
                rotulo: "x".into(),
                origem: "manual".into(),
                criado_ms: 0,
                texto: format!("do cofre {i}"),
            });
        }
        // Dois itens válidos e cinco que não contam (vazios, só espaços, repetidos): cabe, mesmo que o arquivo
        // tenha mais itens do que as duas vagas que sobram.
        exportacao_de_fora(
            &fora,
            "senha da exportacao",
            &["do cofre 0", "", " ", "novo 1", "novo 1", "\n", "novo 2"],
        );
        assert_eq!(c.importar(&fora, "senha da exportacao").unwrap(), (2, 5));
        assert_eq!(c.quantidade(), MAX_ITENS);

        // Cheio de verdade: um item válido a mais não entra, e nada muda.
        let mais = dir.caminho().join("mais.clippitvault");
        exportacao_de_fora(&mais, "senha da exportacao", &["um a mais"]);
        assert!(matches!(
            c.importar(&mais, "senha da exportacao"),
            Err(ErroCofre::CofreCheio)
        ));
        assert_eq!(c.quantidade(), MAX_ITENS);
    }

    #[test]
    fn importar_arquivo_inexistente_ou_gigante() {
        let dir = pasta();
        let a = dir.caminho().join("a.bin");
        let mut ca = Cofre::criar(&a, SENHA, KDF).unwrap();
        assert!(matches!(
            ca.importar(&dir.caminho().join("nada.bin"), SENHA),
            Err(ErroCofre::NaoExiste)
        ));
        let gigante = dir.caminho().join("gigante.bin");
        fs::write(&gigante, vec![0u8; formato::MAX_ARQUIVO + 10]).unwrap();
        assert!(matches!(
            ca.importar(&gigante, SENHA),
            Err(ErroCofre::Corrompido(_))
        ));
    }

    #[test]
    fn debug_nunca_mostra_o_conteudo() {
        let dir = pasta();
        let arq = dir.caminho().join("cofre.bin");
        let mut c = Cofre::criar(&arq, SENHA, KDF).unwrap();
        let (id, _) = c
            .adicionar(
                "conteudo-que-nao-pode-vazar",
                "rotulo-que-tambem-nao",
                "manual",
            )
            .unwrap();
        let item = c.obter(&id).unwrap();
        let saida = format!("{item:?} {c:?}");
        assert!(!saida.contains("conteudo-que-nao-pode-vazar"), "{saida}");
        assert!(!saida.contains("rotulo-que-tambem-nao"), "{saida}");
    }

    #[test]
    fn mensagens_de_erro_nao_contem_conteudo() {
        // Cada caminho de erro recebe a marca como senha, texto, rótulo ou id: nada disso pode voltar na mensagem
        // (nem no `Debug`), que acaba em notificação, log e resposta do IPC.
        const MARCA: &str = "MARCA-SECRETA-5d0c";
        let dir = pasta();
        let arq = dir.caminho().join("cofre.bin");
        let mut c = Cofre::criar(&arq, SENHA, KDF).unwrap();
        let (id, _) = c
            .adicionar(
                &format!("guardado-{MARCA}"),
                &format!("rotulo-{MARCA}"),
                "manual",
            )
            .unwrap();

        let adulterado = dir.caminho().join("adulterado.bin");
        let mut bytes = fs::read(&arq).unwrap();
        let meio = bytes.len() / 2;
        bytes[meio] ^= 0xFF;
        fs::write(&adulterado, &bytes).unwrap();

        let erros: Vec<ErroCofre> = vec![
            c.adicionar(
                &format!("{MARCA}{}", "x".repeat(MAX_TEXTO)),
                MARCA,
                "manual",
            )
            .unwrap_err(),
            c.adicionar("   ", MARCA, "manual").unwrap_err(),
            c.adicionar(MARCA, MARCA, "origem-que-nao-existe")
                .unwrap_err(),
            c.remover(MARCA).unwrap_err(),
            c.renomear(MARCA, MARCA).unwrap_err(),
            c.trocar_senha(MARCA, "outra frase 22").unwrap_err(),
            c.trocar_senha(SENHA, "curta").unwrap_err(),
            c.exportar(&dir.caminho().join("x.clippitvault"), "curta")
                .unwrap_err(),
            Cofre::abrir(&arq, MARCA).unwrap_err(),
            Cofre::abrir(&adulterado, SENHA).unwrap_err(),
            Cofre::abrir(&dir.caminho().join("nao-existe.bin"), SENHA).unwrap_err(),
            Cofre::criar(&arq, SENHA, KDF).unwrap_err(),
            Cofre::criar(
                &dir.caminho().join("outro.bin"),
                MARCA.get(..4).unwrap(),
                KDF,
            )
            .unwrap_err(),
            ErroCofre::Invalido("x"),
            ErroCofre::Corrompido("y"),
            ErroCofre::VersaoNaoSuportada(3),
            ErroCofre::Io(io::Error::from(io::ErrorKind::PermissionDenied)),
        ];
        // Nenhum caminho pode ter dado certo por engano (o `unwrap_err` acima já garante) e todos dizem alguma coisa.
        assert!(erros.len() >= 15);
        for e in &erros {
            let texto = format!("{e} | {e:?}");
            assert!(!e.to_string().is_empty(), "{texto}");
            assert!(!texto.contains(MARCA), "a marca vazou em: {texto}");
            assert!(!texto.contains(&id), "o id do item vazou em: {texto}");
            assert!(!texto.contains("guardado-"), "o texto vazou em: {texto}");
        }
    }

    #[test]
    fn falha_de_disco_desfaz_a_alteracao_em_memoria() {
        let dir = pasta();
        let arq = dir.caminho().join("cofre.bin");
        let mut c = Cofre::criar(&arq, SENHA, KDF).unwrap();
        c.adicionar("ja gravado", "a", "manual").unwrap();
        let guardado = fs::read(&arq).unwrap();

        // Troca o arquivo por uma pasta não vazia: o `rename` do cofre novo por cima dela falha.
        fs::remove_file(&arq).unwrap();
        fs::create_dir(&arq).unwrap();
        fs::write(arq.join("dentro"), b"x").unwrap();

        let r = c.adicionar("nao grava", "b", "manual");
        assert!(matches!(r, Err(ErroCofre::Io(_))), "{r:?}");
        assert_eq!(
            c.quantidade(),
            1,
            "o item que não foi gravado ficou na memória"
        );
        assert!(c.dados.itens.iter().all(|i| i.texto != "nao grava"));
        // O temporário não pode sobrar quando a troca falha.
        let nomes: Vec<String> = fs::read_dir(dir.caminho())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            nomes,
            vec!["cofre.bin".to_string()],
            "sobrou lixo: {nomes:?}"
        );

        // Desfeito o problema, a próxima gravação funciona e o cofre guardado volta a abrir.
        fs::remove_dir_all(&arq).unwrap();
        fs::write(&arq, &guardado).unwrap();
        c.adicionar("grava agora", "c", "manual").unwrap();
        let aberto = Cofre::abrir(&arq, SENHA).unwrap();
        assert_eq!(aberto.quantidade(), 2);
    }

    // ---- Arquivo de referência (formato v1) -------------------------------------------------------------------------
    // `tests/fixtures/cofre-v1.bin` foi gravado por este código e é lido também por
    // `scripts/tests/test_cofre_interop.py`, que o abre com outra implementação (libsodium): o formato não é
    // um acordo só da nossa cabeça. Se o formato mudar de propósito, grave outro arquivo e uma versão nova.
    const SENHA_REF: &str = "interop-senha-1";
    const TEXTO_REF_1: &str = "segredo-de-interop-001";
    const ROTULO_REF_1: &str = "Chave de referência";
    const TEXTO_REF_2: &str = "ação-ü-日本語-002";
    const ROTULO_REF_2: &str = "Acentuação e outros alfabetos";

    #[test]
    fn abre_o_arquivo_de_referencia_v1() {
        let dir = pasta();
        let arq = dir.caminho().join("cofre.bin");
        fs::write(&arq, include_bytes!("../../tests/fixtures/cofre-v1.bin")).unwrap();
        fs::set_permissions(&arq, fs::Permissions::from_mode(0o600)).unwrap();
        let c = Cofre::abrir(&arq, SENHA_REF).unwrap();
        assert_eq!(c.quantidade(), 2);
        let lista = c.listar();
        let achar = |rotulo: &str| {
            lista
                .iter()
                .find(|i| i.rotulo == rotulo)
                .unwrap()
                .id
                .clone()
        };
        assert_eq!(c.obter(&achar(ROTULO_REF_1)).unwrap().texto, TEXTO_REF_1);
        assert_eq!(c.obter(&achar(ROTULO_REF_2)).unwrap().texto, TEXTO_REF_2);
        assert!(matches!(
            Cofre::abrir(&arq, "interop-senha-2"),
            Err(ErroCofre::SenhaIncorreta)
        ));
    }

    /// Grava o arquivo de referência. Só à mão, e só se o formato mudar de propósito:
    /// `CLIPPIT_GERAR_FIXTURE=/caminho/cofre-v1.bin cargo test -p clippit-core gerar_arquivo_de_referencia -- --ignored`
    #[test]
    #[ignore = "grava o arquivo de referência; rode à mão"]
    fn gerar_arquivo_de_referencia_v1() {
        let destino = std::env::var("CLIPPIT_GERAR_FIXTURE").expect("defina CLIPPIT_GERAR_FIXTURE");
        let destino = Path::new(&destino);
        let _ = fs::remove_file(destino);
        let mut c = Cofre::criar(destino, SENHA_REF, KDF).unwrap();
        c.adicionar(TEXTO_REF_1, ROTULO_REF_1, "manual").unwrap();
        c.adicionar(TEXTO_REF_2, ROTULO_REF_2, "historico").unwrap();
    }
}

//! Permissões dos dados do histórico: só o dono da conta lê (pastas 0700, arquivos 0600).
//!
//! O histórico guarda tudo o que a pessoa copia, texto e imagens. Com a máscara padrão do sistema a pasta
//! ficava 0775 e o banco 0644, então outros usuários da máquina (ou um backup que perde a pasta de cima)
//! conseguiam ler. Aqui a pasta de dados fecha para o dono e os arquivos sensíveis também.

use std::fs;
use std::io;
use std::path::Path;

/// Modo das pastas que guardam o histórico.
pub const MODO_PASTA: u32 = 0o700;
/// Modo dos arquivos que guardam o histórico.
pub const MODO_ARQUIVO: u32 = 0o600;

/// O que `restringir_dados` fez.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct RelatorioPermissoes {
    /// Itens que estavam abertos demais e foram fechados.
    pub ajustados: usize,
    /// Itens que não deu para ajustar (dono diferente, sistema de arquivos sem permissões…).
    pub falhas: usize,
}

#[cfg(unix)]
fn modo_atual(caminho: &Path) -> io::Result<Option<u32>> {
    use std::os::unix::fs::PermissionsExt;
    let meta = fs::symlink_metadata(caminho)?;
    // Link simbólico: `chmod` seguiria o link e mexeria em algo fora da pasta de dados.
    if meta.file_type().is_symlink() {
        return Ok(None);
    }
    Ok(Some(meta.permissions().mode() & 0o777))
}

#[cfg(unix)]
fn aplicar_modo(caminho: &Path, modo: u32) -> io::Result<bool> {
    use std::os::unix::fs::PermissionsExt;
    match modo_atual(caminho)? {
        None => Ok(false),
        Some(atual) if atual == modo => Ok(false),
        Some(_) => {
            fs::set_permissions(caminho, fs::Permissions::from_mode(modo))?;
            Ok(true)
        }
    }
}

#[cfg(not(unix))]
fn aplicar_modo(_caminho: &Path, _modo: u32) -> io::Result<bool> {
    Ok(false)
}

/// Cria a pasta (e as de cima, se faltarem) e deixa só o dono entrar em todas as que foram criadas.
///
/// `create_dir_all` cria as pastas que faltam com a máscara do sistema (0755 ou 0775). Só a última era
/// fechada, então um `~/.local/share` recém-criado ficava aberto para os outros usuários da máquina.
/// Pastas que já existiam não são tocadas: elas não são nossas para mudar.
pub fn criar_pasta_privada(pasta: &Path) -> io::Result<()> {
    let mut novas: Vec<&Path> = Vec::new();
    for ancestral in pasta.ancestors() {
        if ancestral.as_os_str().is_empty() || fs::symlink_metadata(ancestral).is_ok() {
            break;
        }
        novas.push(ancestral);
    }
    fs::create_dir_all(pasta)?;
    // Das de cima para a de baixo, para nunca fechar uma pasta antes de entrar nas de dentro.
    for nova in novas.iter().rev() {
        aplicar_modo(nova, MODO_PASTA)?;
    }
    aplicar_modo(pasta, MODO_PASTA)?;
    Ok(())
}

/// Grava um arquivo já com permissão 0600, sem uma janela em que ele fique legível por outros.
pub fn escrever_arquivo_privado(caminho: &Path, bytes: &[u8]) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        let mut arquivo = fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(MODO_ARQUIVO)
            .open(caminho)?;
        arquivo.write_all(bytes)?;
        // `mode` só vale na criação: se o arquivo já existia aberto demais, fecha agora.
        aplicar_modo(caminho, MODO_ARQUIVO)?;
        Ok(())
    }
    #[cfg(not(unix))]
    {
        fs::write(caminho, bytes)
    }
}

/// Como `escrever_arquivo_privado`, mas troca o arquivo de uma vez: grava num temporário 0600 na mesma pasta,
/// força para o disco e renomeia por cima. Quem lê nunca vê o arquivo pela metade, e uma queda no meio da
/// gravação não apaga o conteúdo anterior.
pub fn escrever_arquivo_privado_atomico(caminho: &Path, bytes: &[u8]) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        let nome = caminho.file_name().ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidInput, "caminho sem nome de arquivo")
        })?;
        let mut nome_tmp = nome.to_os_string();
        nome_tmp.push(format!(".tmp-{}", std::process::id()));
        let tmp = caminho.with_file_name(nome_tmp);
        let gravar = || -> io::Result<()> {
            let mut arquivo = fs::OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(true)
                .mode(MODO_ARQUIVO)
                .open(&tmp)?;
            // Um temporário velho (de uma queda anterior) pode ter ficado com outro modo.
            aplicar_modo(&tmp, MODO_ARQUIVO)?;
            arquivo.write_all(bytes)?;
            arquivo.sync_all()?;
            drop(arquivo);
            fs::rename(&tmp, caminho)
        };
        let resultado = gravar();
        if resultado.is_err() {
            let _ = fs::remove_file(&tmp);
        }
        resultado
    }
    #[cfg(not(unix))]
    {
        fs::write(caminho, bytes)
    }
}

fn ajustar(caminho: &Path, modo: u32, relatorio: &mut RelatorioPermissoes) {
    match aplicar_modo(caminho, modo) {
        Ok(true) => relatorio.ajustados += 1,
        Ok(false) => {}
        // Não existe ainda (o banco, por exemplo, só nasce na primeira cópia): nada a fechar.
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(_) => relatorio.falhas += 1,
    }
}

fn ajustar_pasta_e_arquivos(pasta: &Path, relatorio: &mut RelatorioPermissoes) {
    ajustar(pasta, MODO_PASTA, relatorio);
    let Ok(itens) = fs::read_dir(pasta) else {
        return;
    };
    for item in itens.flatten() {
        let caminho = item.path();
        let Ok(tipo) = item.file_type() else {
            continue;
        };
        if tipo.is_file() {
            ajustar(&caminho, MODO_ARQUIVO, relatorio);
        } else if tipo.is_dir() {
            ajustar_pasta_e_arquivos(&caminho, relatorio);
        }
    }
}

/// Fecha a pasta de dados do Clippit (`~/.local/share/clippit`) para o dono: a pasta em si (isso já barra
/// todo o resto), o banco do histórico com os arquivos auxiliares do SQLite, as imagens copiadas e os fixados.
/// Pode rodar quantas vezes quiser: só mexe no que está aberto demais e nunca segue link simbólico.
pub fn restringir_dados(pasta_dados: &Path) -> RelatorioPermissoes {
    let mut relatorio = RelatorioPermissoes::default();
    ajustar(pasta_dados, MODO_PASTA, &mut relatorio);
    for nome in [
        "history.db",
        "history.db-wal",
        "history.db-shm",
        "history.db-journal",
        "fixados.json",
    ] {
        ajustar(&pasta_dados.join(nome), MODO_ARQUIVO, &mut relatorio);
    }
    for nome in ["images", "fixados"] {
        let pasta = pasta_dados.join(nome);
        if fs::symlink_metadata(&pasta)
            .map(|m| m.is_dir())
            .unwrap_or(false)
        {
            ajustar_pasta_e_arquivos(&pasta, &mut relatorio);
        }
    }
    relatorio
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    use std::path::PathBuf;

    fn pasta_temporaria(nome: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let p = std::env::temp_dir().join(format!(
            "clippit-perm-{nome}-{}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&p).unwrap();
        p
    }

    fn modo(p: &Path) -> u32 {
        fs::metadata(p).unwrap().permissions().mode() & 0o777
    }

    fn abrir(p: &Path, modo: u32) {
        fs::set_permissions(p, fs::Permissions::from_mode(modo)).unwrap();
    }

    #[test]
    fn fecha_pasta_banco_imagens_e_fixados() {
        let raiz = pasta_temporaria("restringe");
        abrir(&raiz, 0o775);
        fs::write(raiz.join("history.db"), b"x").unwrap();
        fs::write(raiz.join("history.db-wal"), b"x").unwrap();
        fs::write(raiz.join("fixados.json"), b"[]").unwrap();
        fs::create_dir_all(raiz.join("images")).unwrap();
        fs::write(raiz.join("images/a.png"), b"x").unwrap();
        fs::create_dir_all(raiz.join("fixados")).unwrap();
        fs::write(raiz.join("fixados/p1.png"), b"x").unwrap();
        fs::create_dir_all(raiz.join("models")).unwrap();
        fs::write(raiz.join("models/m.gguf"), b"x").unwrap();
        for f in [
            "history.db",
            "history.db-wal",
            "fixados.json",
            "images/a.png",
            "fixados/p1.png",
            "models/m.gguf",
        ] {
            abrir(&raiz.join(f), 0o664);
        }
        abrir(&raiz.join("images"), 0o775);

        let r = restringir_dados(&raiz);

        assert_eq!(modo(&raiz), 0o700);
        for f in [
            "history.db",
            "history.db-wal",
            "fixados.json",
            "images/a.png",
            "fixados/p1.png",
        ] {
            assert_eq!(modo(&raiz.join(f)), 0o600, "{f}");
        }
        assert_eq!(modo(&raiz.join("images")), 0o700);
        // Modelos grandes não são histórico: a pasta de cima já barra o acesso, o arquivo fica como estava.
        assert_eq!(modo(&raiz.join("models/m.gguf")), 0o664);
        assert!(r.ajustados >= 8, "{r:?}");
        assert_eq!(r.falhas, 0);

        let de_novo = restringir_dados(&raiz);
        assert_eq!(
            de_novo.ajustados, 0,
            "segunda passada não deve mexer em nada"
        );
        let _ = fs::remove_dir_all(&raiz);
    }

    #[test]
    fn nao_segue_link_simbolico() {
        let raiz = pasta_temporaria("link");
        let fora = pasta_temporaria("fora");
        let alvo = fora.join("alvo.txt");
        fs::write(&alvo, b"x").unwrap();
        abrir(&alvo, 0o644);
        abrir(&fora, 0o755);
        std::os::unix::fs::symlink(&alvo, raiz.join("history.db")).unwrap();
        std::os::unix::fs::symlink(&fora, raiz.join("images")).unwrap();

        restringir_dados(&raiz);

        assert_eq!(modo(&alvo), 0o644, "o arquivo de fora não pode mudar");
        assert_eq!(modo(&fora), 0o755, "a pasta de fora não pode mudar");
        let _ = fs::remove_dir_all(&raiz);
        let _ = fs::remove_dir_all(&fora);
    }

    #[test]
    fn arquivo_novo_nasce_fechado_e_corrige_um_existente() {
        let raiz = pasta_temporaria("escrever");
        let novo = raiz.join("novo.png");
        escrever_arquivo_privado(&novo, b"abc").unwrap();
        assert_eq!(modo(&novo), 0o600);
        assert_eq!(fs::read(&novo).unwrap(), b"abc");

        let antigo = raiz.join("antigo.png");
        fs::write(&antigo, b"velho").unwrap();
        abrir(&antigo, 0o644);
        escrever_arquivo_privado(&antigo, b"novo").unwrap();
        assert_eq!(modo(&antigo), 0o600);
        assert_eq!(fs::read(&antigo).unwrap(), b"novo");
        let _ = fs::remove_dir_all(&raiz);
    }

    #[test]
    fn escrita_atomica_troca_o_arquivo_inteiro_e_nao_deixa_temporario() {
        let raiz = pasta_temporaria("atomico");
        let alvo = raiz.join("dados.json");
        fs::write(&alvo, b"antigo").unwrap();
        abrir(&alvo, 0o644);

        escrever_arquivo_privado_atomico(&alvo, b"novo e maior que o antigo").unwrap();

        assert_eq!(fs::read(&alvo).unwrap(), b"novo e maior que o antigo");
        assert_eq!(modo(&alvo), 0o600, "o arquivo trocado nasce fechado");
        let restos: Vec<_> = fs::read_dir(&raiz)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n != "dados.json")
            .collect();
        assert!(restos.is_empty(), "sobrou temporário: {restos:?}");

        // Pasta que não existe: falha sem deixar nada para trás.
        let sem_pasta = raiz.join("nao-existe/dados.json");
        assert!(escrever_arquivo_privado_atomico(&sem_pasta, b"x").is_err());
        let _ = fs::remove_dir_all(&raiz);
    }

    #[test]
    fn pasta_privada_cria_e_fecha() {
        let raiz = pasta_temporaria("pasta");
        let sub = raiz.join("a/b");
        criar_pasta_privada(&sub).unwrap();
        assert_eq!(modo(&sub), 0o700);
        let _ = fs::remove_dir_all(&raiz);
    }

    #[test]
    fn pastas_de_cima_criadas_agora_tambem_nascem_fechadas() {
        let raiz = pasta_temporaria("ancestrais");
        abrir(&raiz, 0o755);
        let existente = raiz.join("ja-existia");
        fs::create_dir_all(&existente).unwrap();
        abrir(&existente, 0o755);

        let fundo = existente.join("a/b/c");
        criar_pasta_privada(&fundo).unwrap();

        for nova in [
            existente.join("a"),
            existente.join("a/b"),
            existente.join("a/b/c"),
        ] {
            assert_eq!(modo(&nova), 0o700, "{nova:?}");
        }
        // O que já existia não é nosso para mudar.
        assert_eq!(modo(&existente), 0o755);
        assert_eq!(modo(&raiz), 0o755);

        // Repetir não muda nada nem falha.
        criar_pasta_privada(&fundo).unwrap();
        assert_eq!(modo(&fundo), 0o700);
        let _ = fs::remove_dir_all(&raiz);
    }

    #[test]
    fn pasta_inexistente_nao_conta_como_falha() {
        let raiz = pasta_temporaria("vazia");
        let r = restringir_dados(&raiz.join("nao-existe"));
        assert_eq!(r.falhas, 0);
        let _ = fs::remove_dir_all(&raiz);
    }
}

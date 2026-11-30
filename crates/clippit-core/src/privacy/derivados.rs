//! Dados derivados do histórico e dos documentos (índices e caches da IA).
//!
//! Vivem fora do banco do histórico (`aprendizado/vetores-historico.json` e `docs/`), então "limpar o
//! histórico" e "desligar o recurso" precisam apagá-los também: sem isso sobram o hash curto do texto
//! copiado, os vetores e, no caso dos documentos, trechos inteiros dos arquivos do usuário.
//!
//! Os caminhos seguem o que os scripts Python usam: `CLIPPIT_DATA_DIR` (ou `~/.local/share/clippit`) e
//! `CLIPPIT_APRENDIZADO` (ou `<dados>/aprendizado`). Sem a variável, a pasta do XDG também é conferida,
//! porque o banco do histórico fica nela.

use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use serde_json::value::RawValue;

use super::permissoes::{criar_pasta_privada, escrever_arquivo_privado};

/// Cache dos vetores da busca por significado no histórico (e as sobras de gravação interrompida).
const VETORES_HISTORICO: &str = "vetores-historico.json";
/// Pasta do índice dos documentos dentro da pasta de dados.
const PASTA_DOCUMENTOS: &str = "docs";
/// Arquivos que o índice dos documentos cria (SQLite com WAL + vetores). Só estes são apagados.
const ARQUIVOS_INDICE: [&str; 5] = [
    "indice.db",
    "indice.db-wal",
    "indice.db-shm",
    "indice.db-journal",
    "vetores-trechos.json",
];

fn sem_repetir(mut pastas: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut vistas: Vec<PathBuf> = Vec::new();
    pastas.retain(|p| {
        if vistas.contains(p) {
            false
        } else {
            vistas.push(p.clone());
            true
        }
    });
    pastas
}

fn pastas_de_dados() -> Vec<PathBuf> {
    if let Some(d) = std::env::var_os("CLIPPIT_DATA_DIR").filter(|s| !s.is_empty()) {
        return vec![PathBuf::from(d)];
    }
    let mut v = Vec::new();
    if let Some(h) = dirs::home_dir() {
        v.push(h.join(".local/share/clippit"));
    }
    if let Some(d) = dirs::data_local_dir() {
        v.push(d.join("clippit"));
    }
    sem_repetir(v)
}

fn pastas_de_aprendizado() -> Vec<PathBuf> {
    if let Some(d) = std::env::var_os("CLIPPIT_APRENDIZADO").filter(|s| !s.is_empty()) {
        return vec![PathBuf::from(d)];
    }
    sem_repetir(
        pastas_de_dados()
            .into_iter()
            .map(|p| p.join("aprendizado"))
            .collect(),
    )
}

/// Apaga o cache de vetores do histórico dentro de `aprendizado`. `true` se havia algo para apagar.
pub fn apagar_vetores_historico_em(aprendizado: &Path) -> bool {
    let Ok(entradas) = std::fs::read_dir(aprendizado) else {
        return false;
    };
    let mut apagou = false;
    for e in entradas.flatten() {
        let nome = e.file_name();
        let Some(nome) = nome.to_str() else { continue };
        // `vetores-historico.json` e `vetores-historico.json.<pid>.tmp` (gravação que não terminou).
        let e_do_cache =
            nome == VETORES_HISTORICO || nome.starts_with(&format!("{VETORES_HISTORICO}."));
        if e_do_cache && std::fs::remove_file(e.path()).is_ok() {
            apagou = true;
        }
    }
    apagou
}

/// Apaga os vetores da busca por significado no histórico (nos lugares onde os scripts podem tê-los
/// gravado). Chame quando o histórico for apagado ou o recurso for desligado.
pub fn apagar_vetores_historico() -> bool {
    pastas_de_aprendizado()
        .iter()
        .fold(false, |a, p| apagar_vetores_historico_em(p) | a)
}

fn vetores_historico_existe() -> bool {
    pastas_de_aprendizado()
        .iter()
        .any(|p| p.join(VETORES_HISTORICO).is_file())
}

fn regravar_vetores_atomico(pasta: &Path, bytes: &[u8]) -> std::io::Result<()> {
    criar_pasta_privada(pasta)?;
    let dest = pasta.join(VETORES_HISTORICO);
    let tmp = pasta.join(format!("{VETORES_HISTORICO}.{}.tmp", std::process::id()));
    escrever_arquivo_privado(&tmp, bytes)?;
    std::fs::rename(tmp, dest)?;
    Ok(())
}

/// Mantém só os ids ainda no histórico; devolve `None` se o arquivo não existia.
pub fn podar_vetores_historico_em(
    pasta_aprendizado: &Path,
    ids_vivos: &HashSet<i64>,
) -> Option<usize> {
    let arquivo = pasta_aprendizado.join(VETORES_HISTORICO);
    if !arquivo.is_file() {
        return None;
    }
    let conteudo = match std::fs::read_to_string(&arquivo) {
        Ok(c) => c,
        Err(_) => {
            let _ = std::fs::remove_file(&arquivo);
            return Some(0);
        }
    };
    let mapa: HashMap<String, Box<RawValue>> = match serde_json::from_str(&conteudo) {
        Ok(m) => m,
        Err(_) => {
            let _ = std::fs::remove_file(&arquivo);
            return Some(0);
        }
    };
    let mut removidos = 0usize;
    let mut mantidos: Vec<(&str, &RawValue)> = Vec::new();
    for (k, v) in &mapa {
        let Ok(id) = k.parse::<i64>() else {
            removidos += 1;
            continue;
        };
        if ids_vivos.contains(&id) {
            mantidos.push((k.as_str(), v));
        } else {
            removidos += 1;
        }
    }
    if removidos == 0 {
        return Some(0);
    }
    if mantidos.is_empty() {
        let _ = std::fs::remove_file(&arquivo);
        return Some(removidos);
    }
    let mut out = String::with_capacity(conteudo.len());
    out.push('{');
    for (i, (k, v)) in mantidos.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let _ = write!(out, "\"{k}\":{}", v.get());
    }
    out.push('}');
    if regravar_vetores_atomico(pasta_aprendizado, out.as_bytes()).is_err() {
        return Some(0);
    }
    Some(removidos)
}

/// Poda o cache de vetores em todas as pastas de aprendizado conhecidas.
pub fn podar_vetores_historico(ids_vivos: &HashSet<i64>) -> Option<usize> {
    let mut viu_arquivo = false;
    let mut total = 0usize;
    for pasta in pastas_de_aprendizado() {
        if let Some(n) = podar_vetores_historico_em(&pasta, ids_vivos) {
            viu_arquivo = true;
            total += n;
        }
    }
    if viu_arquivo {
        Some(total)
    } else {
        None
    }
}

pub fn vetores_historico_cache_presente() -> bool {
    vetores_historico_existe()
}

/// Apaga o índice dos documentos dentro de `dados` (`<dados>/docs`). `true` se havia algo para apagar.
pub fn apagar_indice_documentos_em(dados: &Path) -> bool {
    let pasta = dados.join(PASTA_DOCUMENTOS);
    let mut apagou = false;
    let Ok(entradas) = std::fs::read_dir(&pasta) else {
        return false;
    };
    for e in entradas.flatten() {
        let nome = e.file_name();
        let Some(nome) = nome.to_str() else { continue };
        let do_indice = ARQUIVOS_INDICE
            .iter()
            .any(|a| nome == *a || nome.starts_with(&format!("{a}.")));
        if do_indice && std::fs::remove_file(e.path()).is_ok() {
            apagou = true;
        }
    }
    // Só tira a pasta se ficou vazia: nunca apaga o que não é do índice.
    let _ = std::fs::remove_dir(&pasta);
    apagou
}

/// Apaga o índice dos documentos (trechos de texto dos arquivos do usuário e os vetores). Chame quando
/// o recurso for desligado.
pub fn apagar_indice_documentos() -> bool {
    pastas_de_dados()
        .iter()
        .fold(false, |a, p| apagar_indice_documentos_em(p) | a)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn pasta_temp(nome: &str) -> PathBuf {
        let p =
            std::env::temp_dir().join(format!("clippit-derivados-{nome}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn apaga_vetores_do_historico_e_as_sobras_de_gravacao() {
        let a = pasta_temp("vetores");
        fs::write(a.join("vetores-historico.json"), "{}").unwrap();
        fs::write(a.join("vetores-historico.json.1234.tmp"), "{}").unwrap();
        fs::write(a.join("pessoas.json"), "{}").unwrap();
        assert!(apagar_vetores_historico_em(&a));
        assert!(!a.join("vetores-historico.json").exists());
        assert!(!a.join("vetores-historico.json.1234.tmp").exists());
        assert!(
            a.join("pessoas.json").exists(),
            "o resto do aprendizado não pode sumir"
        );
        let _ = fs::remove_dir_all(&a);
    }

    #[test]
    fn sem_vetores_nao_ha_o_que_apagar() {
        let a = pasta_temp("sem-vetores");
        assert!(!apagar_vetores_historico_em(&a));
        assert!(!apagar_vetores_historico_em(&a.join("nao-existe")));
        let _ = fs::remove_dir_all(&a);
    }

    #[test]
    fn apaga_o_indice_dos_documentos_e_so_ele() {
        let d = pasta_temp("docs");
        let docs = d.join("docs");
        fs::create_dir_all(&docs).unwrap();
        for f in [
            "indice.db",
            "indice.db-wal",
            "indice.db-shm",
            "vetores-trechos.json",
        ] {
            fs::write(docs.join(f), "x").unwrap();
        }
        fs::write(docs.join("vetores-trechos.json.9.tmp"), "x").unwrap();
        fs::write(docs.join("anotacao-do-usuario.txt"), "meu").unwrap();
        assert!(apagar_indice_documentos_em(&d));
        assert!(!docs.join("indice.db").exists());
        assert!(!docs.join("indice.db-wal").exists());
        assert!(!docs.join("vetores-trechos.json").exists());
        assert!(!docs.join("vetores-trechos.json.9.tmp").exists());
        assert!(
            docs.join("anotacao-do-usuario.txt").exists(),
            "arquivo que não é do índice nunca é apagado"
        );
        assert!(
            docs.exists(),
            "a pasta fica se sobrou algo que não é do índice"
        );
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn pasta_do_indice_vazia_e_removida() {
        let d = pasta_temp("docs-vazia");
        fs::create_dir_all(d.join("docs")).unwrap();
        fs::write(d.join("docs/indice.db"), "x").unwrap();
        assert!(apagar_indice_documentos_em(&d));
        assert!(!d.join("docs").exists());
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn sem_indice_nao_ha_o_que_apagar() {
        let d = pasta_temp("sem-docs");
        assert!(!apagar_indice_documentos_em(&d));
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn sem_repetir_mantem_a_ordem() {
        let v = sem_repetir(vec!["/a".into(), "/b".into(), "/a".into()]);
        assert_eq!(v, vec![PathBuf::from("/a"), PathBuf::from("/b")]);
    }

    fn gravar_cache(pasta: &Path, conteudo: &str) {
        criar_pasta_privada(pasta).unwrap();
        escrever_arquivo_privado(&pasta.join(VETORES_HISTORICO), conteudo.as_bytes()).unwrap();
    }

    #[test]
    fn podar_mantem_vivos_e_remove_mortos() {
        let a = pasta_temp("podar-misto");
        let raw =
            r#"{"1":{"h":"abc","v":[1.0,2.0]},"2":{"h":"def","v":[3.0]},"x":{"h":"y","v":[]}}"#;
        gravar_cache(&a, raw);
        let vivos = HashSet::from([1_i64]);
        let n = podar_vetores_historico_em(&a, &vivos).unwrap();
        assert_eq!(n, 2);
        let lido = fs::read_to_string(a.join(VETORES_HISTORICO)).unwrap();
        assert!(lido.contains(r#""1":{"h":"abc","v":[1.0,2.0]}"#));
        assert!(!lido.contains("\"2\":"));
        let _ = fs::remove_dir_all(&a);
    }

    #[test]
    fn podar_tudo_morto_apaga_arquivo() {
        let a = pasta_temp("podar-vazio");
        gravar_cache(&a, r#"{"9":{"h":"a","v":[1]}}"#);
        assert_eq!(podar_vetores_historico_em(&a, &HashSet::new()).unwrap(), 1);
        assert!(!a.join(VETORES_HISTORICO).exists());
        let _ = fs::remove_dir_all(&a);
    }

    #[test]
    fn podar_arquivo_ausente() {
        let a = pasta_temp("podar-ausente");
        assert!(podar_vetores_historico_em(&a, &HashSet::from([1_i64])).is_none());
        let _ = fs::remove_dir_all(&a);
    }

    #[test]
    fn podar_json_invalido() {
        let a = pasta_temp("podar-invalido");
        gravar_cache(&a, "{nao é json");
        assert_eq!(
            podar_vetores_historico_em(&a, &HashSet::from([1_i64])).unwrap(),
            0
        );
        assert!(!a.join(VETORES_HISTORICO).exists());
        let _ = fs::remove_dir_all(&a);
    }

    #[test]
    fn podar_nada_a_remover_nao_reescreve() {
        let a = pasta_temp("podar-noop");
        let corpo = r#"{"5":{"h":"hash5","v":[0.125,0.875]}}"#;
        gravar_cache(&a, corpo);
        let arquivo = a.join(VETORES_HISTORICO);
        let antes_mod = fs::metadata(&arquivo).unwrap().modified().unwrap();
        let antes = fs::read(&arquivo).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        assert_eq!(
            podar_vetores_historico_em(&a, &HashSet::from([5_i64])).unwrap(),
            0
        );
        assert_eq!(fs::read(&arquivo).unwrap(), antes);
        assert_eq!(
            fs::metadata(&arquivo).unwrap().modified().unwrap(),
            antes_mod
        );
        let _ = fs::remove_dir_all(&a);
    }

    #[cfg(unix)]
    #[test]
    fn podar_resultado_modo_600() {
        use std::os::unix::fs::PermissionsExt;
        let a = pasta_temp("podar-mod");
        gravar_cache(&a, r#"{"1":{"h":"a","v":[1]},"2":{"h":"b","v":[2]}}"#);
        podar_vetores_historico_em(&a, &HashSet::from([2_i64])).unwrap();
        let mode = fs::metadata(a.join(VETORES_HISTORICO))
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600);
        let _ = fs::remove_dir_all(&a);
    }

    #[test]
    #[ignore = "bench manual: RUN_PODAR_BENCH=1"]
    fn podar_desempenho_cache_grande() {
        if std::env::var_os("RUN_PODAR_BENCH").is_none() {
            return;
        }
        let a = pasta_temp("podar-bench");
        criar_pasta_privada(&a).unwrap();
        let mut corpo = String::from("{");
        for id in 1..=20_000_i64 {
            if id > 1 {
                corpo.push(',');
            }
            corpo.push_str(&format!(r#""{id}":{{"h":"{:016x}","v":["#, id));
            for j in 0..48_i64 {
                if j > 0 {
                    corpo.push(',');
                }
                corpo.push_str(&format!("{:.4}", (j as f64 * 0.017) % 1.0));
            }
            corpo.push_str("]}");
        }
        corpo.push('}');
        escrever_arquivo_privado(&a.join(VETORES_HISTORICO), corpo.as_bytes()).unwrap();
        let vivos: HashSet<i64> = (10_001..=20_000).collect();
        let tam = fs::metadata(a.join(VETORES_HISTORICO)).unwrap().len();
        let inicio = std::time::Instant::now();
        let n = podar_vetores_historico_em(&a, &vivos).unwrap();
        eprintln!(
            "podar ~{} MiB / 20k itens: removidos={n} tempo={:.2?}",
            tam / (1024 * 1024),
            inicio.elapsed()
        );
        assert!(n >= 10_000, "n={n}");
        let _ = fs::remove_dir_all(&a);
    }

    #[test]
    fn podar_preserva_valores_byte_a_byte() {
        let a = pasta_temp("podar-bytes");
        let valor = r#"{"h":"abcd0123","v":[1.0,1e-3,2.500000001]}"#;
        let corpo = format!(r#"{{"7":{valor},"8":{valor}}}"#);
        gravar_cache(&a, &corpo);
        podar_vetores_historico_em(&a, &HashSet::from([7_i64])).unwrap();
        let lido = fs::read_to_string(a.join(VETORES_HISTORICO)).unwrap();
        assert!(lido.contains(valor));
        let _ = fs::remove_dir_all(&a);
    }
}

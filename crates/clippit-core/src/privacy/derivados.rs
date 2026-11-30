//! Dados derivados do histórico e dos documentos (índices e caches da IA).
//!
//! Vivem fora do banco do histórico (`aprendizado/vetores-historico.json` e `docs/`), então "limpar o
//! histórico" e "desligar o recurso" precisam apagá-los também: sem isso sobram o hash curto do texto
//! copiado, os vetores e, no caso dos documentos, trechos inteiros dos arquivos do usuário.
//!
//! Os caminhos seguem o que os scripts Python usam: `CLIPPIT_DATA_DIR` (ou `~/.local/share/clippit`) e
//! `CLIPPIT_APRENDIZADO` (ou `<dados>/aprendizado`). Sem a variável, a pasta do XDG também é conferida,
//! porque o banco do histórico fica nela.

use std::path::{Path, PathBuf};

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
}

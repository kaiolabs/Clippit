//! Privacidade do histórico: fonte da cópia (C1), pausa (C2), apps ignorados e detecção de segredos.

mod captura_pausada;
mod dados_pessoais;
mod derivados;
mod fixados;
mod fonte_copia;
mod ignored_apps;
mod permissoes;
mod secrets;

pub use captura_pausada::{
    captura_pausada_ativa, captura_pausada_path, escrever_pausa_ate, escrever_pausa_indefinida,
    remover_pausa,
};
pub use dados_pessoais::{achar_dados_sensiveis, Achado, TipoDeDado};
pub use derivados::{
    apagar_indice_documentos, apagar_indice_documentos_em, apagar_vetores_historico,
    apagar_vetores_historico_em, podar_vetores_historico, podar_vetores_historico_em,
    vetores_historico_cache_presente,
};
pub use fixados::{fixados_de_texto, fixar_texto_do_historico, ids_fixados_no_banco, FixadoTexto};
pub use fonte_copia::{ler_fonte_recente, FonteCopia, FonteCopiaLeitor};
pub use ignored_apps::{app_deve_ser_ignorado, default_ignored_apps};
pub use permissoes::{
    criar_pasta_privada, escrever_arquivo_privado, escrever_arquivo_privado_atomico,
    restringir_dados, RelatorioPermissoes,
};
pub use secrets::{motivo_de_segredo, texto_parece_segredo};

/// Trava compartilhada pelos testes que alteram `XDG_RUNTIME_DIR` (variável de ambiente é global do processo).
#[cfg(test)]
pub(crate) static ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(test)]
pub(crate) fn travar_env() -> std::sync::MutexGuard<'static, ()> {
    ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

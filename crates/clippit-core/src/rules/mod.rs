//! Regras ao copiar (contrato C11): `regras.toml` e motor de aplicação.

mod compile;
mod engine;
mod io;
mod model;
mod tipo;
mod url;

#[cfg(test)]
mod tests_extra;

pub use engine::{aplicar, EntradaCopia, MotorRegras, ResultadoAplicacao};
pub use io::carregar_de_string;
pub use io::{arquivo_regras_path, carregar_arquivo, gravar_arquivo, ler_arquivo, RulesFileStamp};
pub use model::{
    sugestoes_desligadas, Acao, ArquivoRegras, FazerToml, QuandoToml, RegraToml, TipoConteudo,
    MAX_REGEX_CHARS, MAX_REGRAS, MAX_TEXTO_BYTES,
};
pub use tipo::classificar_tipo;

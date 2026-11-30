//! Regras ao copiar (contrato C11): `regras.toml` e motor de aplicação.

mod compile;
mod engine;
mod form;
mod io;
mod model;
mod tipo;
mod url;

#[cfg(test)]
mod tests_extra;

pub use engine::{aplicar, EntradaCopia, MotorRegras, ResultadoAplicacao};
pub use form::{
    acoes_de_regra, adicionar_sugestoes, alternar_ativa, partes_resumo, pode_adicionar_regra,
    regra_com_acoes, reordenar, validar_regex_campo, validar_regex_substituir, validar_regra,
    AcaoResumo, AcoesForm, CondicaoResumo, ErroValidacao, MoverDirecao, PartesResumo,
    MAX_TEXTO_TESTE,
};
pub use io::carregar_de_string;
pub use io::{
    arquivo_regras_path, carregar_arquivo, gravar_arquivo, ler_arquivo, tentar_ler, LeituraRegras,
    RulesFileStamp,
};
pub use model::{
    sugestoes_desligadas, Acao, ArquivoRegras, FazerToml, QuandoToml, RegraToml, TipoConteudo,
    MAX_REGEX_CHARS, MAX_REGRAS, MAX_TEXTO_BYTES,
};
pub use tipo::classificar_tipo;

//! As ações de IA da captura: ler o texto, esconder dados sensíveis, perguntar sobre a imagem e traduzir.
//!
//! Tudo passa pelo `clippit-correct` (um processo por pedido, ver `programa`) e sempre sobre a imagem já
//! achatada, com as anotações e os mosaicos aplicados: o que foi escondido não chega nem ao OCR nem ao
//! modelo. Sem GTK aqui, para testar sem tela.

mod destino;
pub mod formatar;
mod ocr;
mod programa;
mod resposta;
pub mod sensiveis;

pub use destino::Destino;
pub use ocr::Caixas;
pub use resposta::Resposta;

use rust_i18n::t;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Variável de ambiente que troca o programa chamado (testes e QA visual usam um falso).
pub const VARIAVEL_PROGRAMA: &str = "CLIPPIT_CAPTURA_CORRECT";

/// O OCR de uma tela cheia no processador leva alguns segundos; com a máquina ocupada, bem mais.
const TEMPO_OCR: Duration = Duration::from_secs(90);
/// Só olha a configuração.
const TEMPO_DESTINO: Duration = Duration::from_secs(20);
/// O modelo pode ter de subir da estaca zero e a nuvem pode demorar a responder.
const TEMPO_PERGUNTA: Duration = Duration::from_secs(300);

/// Por que uma ação de IA não deu certo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ErroIa {
    /// O `clippit-correct` não está instalado.
    SemPrograma,
    /// Passou do tempo e o processo foi encerrado.
    Demorou,
    /// O programa respondeu algo que não é o que se esperava.
    RespostaInvalida,
    /// O programa recusou ou falhou; o texto é o que ele escreveu.
    Falhou(String),
}

impl ErroIa {
    /// A frase para mostrar à pessoa.
    pub fn mensagem(&self) -> String {
        match self {
            ErroIa::SemPrograma => t!("captura.ia_erro_sem_programa").into_owned(),
            ErroIa::Demorou => t!("captura.ia_erro_demorou").into_owned(),
            ErroIa::RespostaInvalida => t!("captura.ia_erro_resposta_invalida").into_owned(),
            ErroIa::Falhou(texto) => {
                let texto = texto.trim();
                if texto.is_empty() {
                    t!("captura.ia_erro_generico").into_owned()
                } else {
                    // Uma mensagem de erro comprida (um traceback inteiro) não cabe no painel.
                    texto.chars().take(400).collect()
                }
            }
        }
    }
}

/// O `clippit-correct`, ou o programa que o estiver substituindo. Barato de copiar para uma tarefa em
/// segundo plano.
#[derive(Debug, Clone)]
pub struct ClippitCorrect {
    programa: PathBuf,
    /// Argumentos que vão antes dos de cada pedido (os testes rodam um roteiro com `sh`).
    prefixo: Vec<OsString>,
}

impl ClippitCorrect {
    /// O programa instalado, ou o que `CLIPPIT_CAPTURA_CORRECT` apontar.
    pub fn padrao() -> Self {
        Self::padrao_com(std::env::var_os(VARIAVEL_PROGRAMA))
    }

    /// [`padrao`](Self::padrao) com o valor da variável de ambiente à mão (vazia vale como ausente).
    fn padrao_com(variavel: Option<OsString>) -> Self {
        let programa = match variavel {
            Some(valor) if !valor.is_empty() => PathBuf::from(valor),
            _ => clippit_core::tools::tool("clippit-correct"),
        };
        Self::com_programa(programa, Vec::new())
    }

    pub fn com_programa(programa: PathBuf, prefixo: Vec<OsString>) -> Self {
        Self { programa, prefixo }
    }

    fn rodar(
        &self,
        args: &[&OsStr],
        entrada: Option<&str>,
        limite: Duration,
    ) -> Result<String, ErroIa> {
        let args: Vec<OsString> = self
            .prefixo
            .iter()
            .cloned()
            .chain(args.iter().map(|a| (*a).to_os_string()))
            .collect();
        programa::executar(&self.programa, &args, entrada, limite)
    }

    /// O texto da imagem, sem formatação (pode vir vazio: a imagem não tem texto).
    pub fn ler_texto(&self, imagem: &Path) -> Result<String, ErroIa> {
        let saida = self.rodar(
            &[OsStr::new("--ocr-texto"), imagem.as_os_str()],
            None,
            TEMPO_OCR,
        )?;
        Ok(saida.trim().to_string())
    }

    /// As palavras da imagem com a posição de cada uma.
    pub fn achar_palavras(&self, imagem: &Path) -> Result<Caixas, ErroIa> {
        let saida = self.rodar(
            &[OsStr::new("--ocr-caixas"), imagem.as_os_str()],
            None,
            TEMPO_OCR,
        )?;
        Caixas::de_json(&saida)
    }

    /// Para onde uma pergunta iria e se pode ir.
    pub fn destino(&self) -> Result<Destino, ErroIa> {
        let saida = self.rodar(&[OsStr::new("--ver-imagem-destino")], None, TEMPO_DESTINO)?;
        Destino::de_json(&saida)
    }

    /// Uma pergunta sobre a imagem: uma rodada só, sem ferramentas e sem histórico.
    pub fn perguntar(&self, imagem: &Path, pergunta: &str) -> Result<Resposta, ErroIa> {
        let corpo = serde_json::json!({ "pergunta": pergunta }).to_string();
        let saida = self.rodar(
            &[OsStr::new("--ver-imagem"), imagem.as_os_str()],
            Some(&corpo),
            TEMPO_PERGUNTA,
        )?;
        Resposta::de_json(&saida)
    }
}

#[cfg(test)]
mod testes {
    use super::resposta::Modo;
    use super::*;
    use crate::captura::PastaTemp;

    /// Um `clippit-correct` falso: o roteiro `sh` recebe os argumentos do pedido (`$1` é a flag) e a
    /// pergunta pela entrada padrão. Fica vivo enquanto a pasta existir.
    struct Falso {
        _pasta: PastaTemp,
        correct: ClippitCorrect,
    }

    fn falso(roteiro: &str) -> Falso {
        let pasta = PastaTemp::nova().unwrap();
        let arquivo = pasta.arquivo("correct.sh");
        std::fs::write(&arquivo, roteiro).unwrap();
        Falso {
            correct: ClippitCorrect::com_programa(
                PathBuf::from("/bin/sh"),
                vec![arquivo.into_os_string()],
            ),
            _pasta: pasta,
        }
    }

    #[test]
    fn ler_texto_chama_ocr_texto_com_a_imagem_e_apara_o_resultado() {
        let f = falso(
            r#"[ "$1" = "--ocr-texto" ] && printf '\n  linha 1\nlinha 2 [%s]  \n\n' "$2" || exit 9"#,
        );
        let texto = f.correct.ler_texto(Path::new("/tmp/a b.png")).unwrap();
        assert_eq!(texto, "linha 1\nlinha 2 [/tmp/a b.png]");
    }

    #[test]
    fn imagem_sem_texto_devolve_vazio() {
        let f = falso("exit 0");
        assert_eq!(f.correct.ler_texto(Path::new("x.png")).as_deref(), Ok(""));
    }

    #[test]
    fn achar_palavras_le_o_json() {
        let f = falso(
            r#"[ "$1" = "--ocr-caixas" ] || exit 9
echo '{"largura": 80, "altura": 20, "linhas": [{"texto": "oi", "x": 1, "y": 2, "largura": 20, "altura": 10,
  "palavras": [{"texto": "oi", "x": 1, "y": 2, "largura": 20, "altura": 10, "confianca": 88}]}]}'"#,
        );
        let c = f.correct.achar_palavras(Path::new("x.png")).unwrap();
        assert_eq!(c.linhas[0].palavras[0].texto, "oi");
        assert_eq!((c.largura, c.altura), (80.0, 20.0));
    }

    #[test]
    fn saida_que_nao_e_json_vira_resposta_invalida() {
        let f = falso("echo 'não é json'");
        assert_eq!(
            f.correct.achar_palavras(Path::new("x.png")),
            Err(ErroIa::RespostaInvalida)
        );
        assert_eq!(f.correct.destino(), Err(ErroIa::RespostaInvalida));
        assert_eq!(
            f.correct.perguntar(Path::new("x.png"), "o que é?"),
            Err(ErroIa::RespostaInvalida)
        );
    }

    #[test]
    fn destino_chama_a_flag_certa_e_le_o_json() {
        let f = falso(
            r#"[ "$1" = "--ver-imagem-destino" ] || exit 9
echo '{"pode_enviar": true, "aviso": "", "local": true, "nuvem": false, "provedor": "IA local", "modelo": "Qwen", "visao": true, "ocr": true}'"#,
        );
        let d = f.correct.destino().unwrap();
        assert!(d.pode_enviar && d.local);
    }

    #[test]
    fn perguntar_passa_a_flag_e_a_imagem() {
        let f = falso(
            r#"[ "$1" = "--ver-imagem" ] && [ "$2" = "/tmp/recorte 1.png" ] || exit 9
echo '{"resposta": "ok", "modo": "texto"}'"#,
        );
        let r = f
            .correct
            .perguntar(Path::new("/tmp/recorte 1.png"), "o que é?")
            .unwrap();
        assert_eq!((r.resposta.as_str(), r.modo), ("ok", Modo::Texto));
    }

    #[test]
    fn a_pergunta_vai_embrulhada_em_json_mesmo_quando_parece_um() {
        // O `clippit-correct` trata uma entrada que começa com `{` como JSON: sem o embrulho, uma pergunta
        // assim seria lida errado. Aspas, barras e quebras de linha precisam sobreviver.
        let f = falso(
            r#"cat > "$(dirname "$0")/entrada.json"
echo '{"resposta": "ok"}'"#,
        );
        let pergunta = "{\"isto\": \"parece json\"}\ne uma \\ barra";
        f.correct.perguntar(Path::new("x.png"), pergunta).unwrap();
        let entrada = std::fs::read_to_string(f._pasta.arquivo("entrada.json")).unwrap();
        let json: serde_json::Value = serde_json::from_str(&entrada).unwrap();
        assert_eq!(json["pergunta"], pergunta);
        assert_eq!(json.as_object().unwrap().len(), 1, "{entrada}");
    }

    #[test]
    fn erro_do_programa_chega_como_esta() {
        let f = falso("echo 'IA desligada. Ligue em Configurações.' >&2; exit 2");
        assert_eq!(
            f.correct.perguntar(Path::new("x.png"), "oi"),
            Err(ErroIa::Falhou(
                "IA desligada. Ligue em Configurações.".into()
            ))
        );
    }

    #[test]
    fn programa_que_nao_existe_e_sem_programa() {
        let c = ClippitCorrect::com_programa(PathBuf::from("/não/existe/clippit-correct"), vec![]);
        assert_eq!(c.destino(), Err(ErroIa::SemPrograma));
    }

    #[test]
    fn mensagens_de_erro_nunca_ficam_vazias_nem_enormes() {
        for erro in [
            ErroIa::SemPrograma,
            ErroIa::Demorou,
            ErroIa::RespostaInvalida,
            ErroIa::Falhou(String::new()),
            ErroIa::Falhou("   ".into()),
        ] {
            assert!(!erro.mensagem().trim().is_empty(), "{erro:?}");
        }
        let enorme = ErroIa::Falhou("é".repeat(5000)).mensagem();
        assert_eq!(enorme.chars().count(), 400);
        assert_eq!(
            ErroIa::Falhou("  IA desligada.\n".into()).mensagem(),
            "IA desligada."
        );
        let todas: std::collections::HashSet<_> = [
            ErroIa::SemPrograma.mensagem(),
            ErroIa::Demorou.mensagem(),
            ErroIa::RespostaInvalida.mensagem(),
            ErroIa::Falhou(String::new()).mensagem(),
        ]
        .into();
        assert_eq!(todas.len(), 4, "cada erro tem a sua frase");
    }

    #[test]
    fn padrao_usa_a_variavel_so_quando_ela_tem_valor() {
        let instalado = clippit_core::tools::tool("clippit-correct");
        let da_variavel = ClippitCorrect::padrao_com(Some(OsString::from("/opt/falso/correct")));
        assert_eq!(da_variavel.programa, PathBuf::from("/opt/falso/correct"));
        assert!(da_variavel.prefixo.is_empty());
        for sem_valor in [None, Some(OsString::new())] {
            assert_eq!(ClippitCorrect::padrao_com(sem_valor).programa, instalado);
        }
    }
}

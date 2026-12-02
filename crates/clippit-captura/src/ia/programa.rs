//! Chamar o `clippit-correct`: um processo por pedido, com tempo limite e sem travar nos canos.

use super::ErroIa;
use std::ffi::OsString;
use std::io::{ErrorKind, Read, Write};
use std::path::Path;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::{mpsc, Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

/// Não se guarda mais do que isto do que o programa escreve: uma resposta de IA ou o texto de uma tela
/// cabem folgados, e um programa descontrolado não enche a memória.
const LIMITE_DE_SAIDA: usize = 4 * 1024 * 1024;

/// Depois que o processo termina, quanto esperar os canos esvaziarem. Um processo neto que herdou o cano
/// poderia segurá-lo aberto para sempre; passado o prazo fica o que já chegou.
const ESPERA_DOS_CANOS: Duration = Duration::from_secs(2);

/// De quanto em quanto tempo olhar se o processo já terminou.
const INTERVALO: Duration = Duration::from_millis(20);

/// O que um cano, lido em segundo plano, já recebeu.
struct Cano {
    dados: Arc<Mutex<Vec<u8>>>,
    terminou: mpsc::Receiver<()>,
}

fn ler_em_segundo_plano<R: Read + Send + 'static>(fonte: Option<R>) -> Cano {
    let dados = Arc::new(Mutex::new(Vec::new()));
    let (avisar, terminou) = mpsc::channel();
    let destino = Arc::clone(&dados);
    thread::spawn(move || {
        if let Some(mut fonte) = fonte {
            let mut bloco = [0u8; 8192];
            while let Ok(lidos) = fonte.read(&mut bloco) {
                if lidos == 0 {
                    break;
                }
                let mut guardado = destino.lock().unwrap_or_else(|e| e.into_inner());
                let cabe = LIMITE_DE_SAIDA.saturating_sub(guardado.len());
                guardado.extend_from_slice(&bloco[..lidos.min(cabe)]);
            }
        }
        let _ = avisar.send(());
    });
    Cano { dados, terminou }
}

impl Cano {
    fn recolher(self) -> String {
        let _ = self.terminou.recv_timeout(ESPERA_DOS_CANOS);
        let dados = self.dados.lock().unwrap_or_else(|e| e.into_inner());
        String::from_utf8_lossy(&dados).into_owned()
    }
}

/// Espera o processo terminar. `None` quando estourou o tempo (e o processo foi encerrado).
fn esperar(filho: &mut Child, limite: Duration) -> Result<Option<ExitStatus>, ErroIa> {
    let inicio = Instant::now();
    loop {
        match filho.try_wait() {
            Ok(Some(status)) => return Ok(Some(status)),
            Ok(None) if inicio.elapsed() >= limite => {
                let _ = filho.kill();
                let _ = filho.wait();
                return Ok(None);
            }
            Ok(None) => thread::sleep(INTERVALO),
            Err(erro) => return Err(ErroIa::Falhou(erro.to_string())),
        }
    }
}

/// Roda `programa` com os argumentos, entrega `entrada` pela entrada padrão (se houver) e devolve o que ele
/// escreveu na saída. Erro de verdade é o que ele escreveu em `stderr`: o `clippit-correct` já fala em
/// linguagem de gente.
pub fn executar(
    programa: &Path,
    args: &[OsString],
    entrada: Option<&str>,
    limite: Duration,
) -> Result<String, ErroIa> {
    let mut filho = Command::new(programa)
        .args(args)
        .stdin(if entrada.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|erro| match erro.kind() {
            ErrorKind::NotFound => ErroIa::SemPrograma,
            _ => ErroIa::Falhou(format!("{}: {erro}", programa.display())),
        })?;

    if let (Some(texto), Some(mut stdin)) = (entrada, filho.stdin.take()) {
        let texto = texto.as_bytes().to_vec();
        // Em outra linha de execução: um programa que não lê a entrada não trava quem espera por ele.
        thread::spawn(move || {
            let _ = stdin.write_all(&texto);
        });
    }
    let saida = ler_em_segundo_plano(filho.stdout.take());
    let erro = ler_em_segundo_plano(filho.stderr.take());

    let Some(status) = esperar(&mut filho, limite)? else {
        return Err(ErroIa::Demorou);
    };
    let (saida, erro) = (saida.recolher(), erro.recolher());
    if status.success() {
        return Ok(saida);
    }
    let motivo = [erro.trim(), saida.trim()]
        .into_iter()
        .find(|texto| !texto.is_empty())
        .map_or_else(
            || format!("{} terminou com {status}", programa.display()),
            str::to_string,
        );
    Err(ErroIa::Falhou(motivo))
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::captura::PastaTemp;

    /// Roda um trecho de `sh` como se fosse o programa. O `sh` lê o roteiro como argumento em vez de
    /// executá-lo: gravar um arquivo executável e rodá-lo logo em seguida, com outros testes criando
    /// processos ao mesmo tempo, às vezes dá "Text file busy".
    fn sh(roteiro: &str, entrada: Option<&str>, limite: Duration) -> Result<String, ErroIa> {
        let pasta = PastaTemp::nova().unwrap();
        let arquivo = pasta.arquivo("roteiro.sh");
        std::fs::write(&arquivo, roteiro).unwrap();
        executar(
            Path::new("/bin/sh"),
            &[arquivo.into_os_string()],
            entrada,
            limite,
        )
    }

    const FOLGA: Duration = Duration::from_secs(20);

    #[test]
    fn devolve_o_que_o_programa_escreveu() {
        assert_eq!(
            sh("printf 'olá, %s' mundo", None, FOLGA).as_deref(),
            Ok("olá, mundo")
        );
    }

    #[test]
    fn entrega_a_entrada_ao_programa() {
        assert_eq!(
            sh("cat", Some("o que veio de fora"), FOLGA).as_deref(),
            Ok("o que veio de fora")
        );
    }

    #[test]
    fn entrada_grande_nao_trava_nem_perde_nada() {
        // Maior que o cano do sistema (64 KiB): precisa escrever e ler ao mesmo tempo.
        let grande = "é".repeat(300_000);
        let devolvido = sh("cat", Some(&grande), FOLGA).unwrap();
        assert_eq!(devolvido.len(), grande.len());
        assert!(devolvido == grande);
    }

    #[test]
    fn programa_que_ignora_a_entrada_nao_prende_ninguem() {
        let grande = "x".repeat(500_000);
        assert_eq!(sh("echo ok", Some(&grande), FOLGA).as_deref(), Ok("ok\n"));
    }

    #[test]
    fn erro_e_o_que_o_programa_escreveu_em_stderr() {
        let r = sh(
            "echo 'saída' ; echo 'IA desligada.' >&2; exit 2",
            None,
            FOLGA,
        );
        assert_eq!(r, Err(ErroIa::Falhou("IA desligada.".into())));
    }

    #[test]
    fn sem_stderr_o_erro_cai_para_a_saida_e_depois_para_o_codigo() {
        assert_eq!(
            sh("echo 'só na saída'; exit 3", None, FOLGA),
            Err(ErroIa::Falhou("só na saída".into()))
        );
        let Err(ErroIa::Falhou(motivo)) = sh("exit 4", None, FOLGA) else {
            panic!("devia falhar");
        };
        assert!(motivo.contains("exit status: 4"), "{motivo}");
    }

    #[test]
    fn programa_inexistente_vira_sem_programa() {
        let r = executar(
            Path::new("/não/existe/clippit-correct"),
            &[],
            None,
            Duration::from_secs(1),
        );
        assert_eq!(r, Err(ErroIa::SemPrograma));
    }

    #[test]
    fn passa_do_tempo_e_o_processo_e_encerrado() {
        let inicio = Instant::now();
        let r = sh("exec sleep 30", None, Duration::from_millis(300));
        assert_eq!(r, Err(ErroIa::Demorou));
        assert!(
            inicio.elapsed() < Duration::from_secs(10),
            "não esperou o programa acabar"
        );
    }

    #[test]
    fn saida_gigante_e_cortada_sem_derrubar_nada() {
        // 6 MiB de saída: passa do limite guardado, mas o programa termina e o resultado vem cortado.
        let r = sh("head -c 6291456 /dev/zero | tr '\\0' a", None, FOLGA).unwrap();
        assert_eq!(r.len(), LIMITE_DE_SAIDA);
    }

    #[test]
    fn neto_que_segura_o_cano_nao_trava_a_resposta() {
        // O `sleep` em segundo plano herda a saída e continua vivo depois do roteiro acabar.
        let inicio = Instant::now();
        let r = sh("echo pronto; sleep 6 &", None, FOLGA);
        assert_eq!(r.as_deref(), Ok("pronto\n"));
        assert!(
            inicio.elapsed() < Duration::from_secs(5),
            "esperou o neto: {:?}",
            inicio.elapsed()
        );
    }
}

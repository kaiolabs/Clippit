//! Dados pessoais e segredos dentro de um texto corrido: onde estão, e não só se existem.
//!
//! `secrets` decide se um texto *inteiro* é um segredo (o que o histórico deixa de gravar). Aqui o texto é uma
//! linha lida de um print por OCR e a pergunta é qual pedaço dela esconder: e-mail, telefone, CPF, CNPJ,
//! cartão, chave de acesso ou o valor que vem depois de "senha:". Quem chama sabe quais palavras da tela ocupam
//! cada pedaço (a captura de tela tapa as caixas delas), então o resultado são posições no texto.
//!
//! Número só vale quando bate com o formato de verdade: CPF e CNPJ com os dígitos verificadores, cartão com o
//! algoritmo de Luhn, telefone com o jeito de escrever (parênteses, `+`, hífen), porque um número de dez
//! dígitos pode ser qualquer coisa. Mesmo assim quem usa vê o que foi escondido e pode desfazer, então um falso
//! positivo custa um clique, e um dado que passa direto é o erro caro.

use super::secrets::{luhn_ok, motivo_de_segredo};
use regex::Regex;
use std::sync::LazyLock;

/// O tipo de coisa que foi encontrada.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TipoDeDado {
    Email,
    Telefone,
    Cpf,
    Cnpj,
    Cartao,
    /// Chave de API, token ou outro segredo com cara de segredo.
    Chave,
    /// O valor que vem depois de um rótulo como `senha:` ou `password=`.
    Senha,
}

impl TipoDeDado {
    /// Um nome curto e estável (`email`, `cpf`…), para chave de tradução e para o log.
    pub fn id(self) -> &'static str {
        match self {
            TipoDeDado::Email => "email",
            TipoDeDado::Telefone => "telefone",
            TipoDeDado::Cpf => "cpf",
            TipoDeDado::Cnpj => "cnpj",
            TipoDeDado::Cartao => "cartao",
            TipoDeDado::Chave => "chave",
            TipoDeDado::Senha => "senha",
        }
    }
}

/// Um pedaço do texto que parece sensível: bytes `inicio..fim` do texto original (sempre em limites de
/// caractere, então `&texto[inicio..fim]` nunca falha).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Achado {
    pub tipo: TipoDeDado,
    pub inicio: usize,
    pub fim: usize,
}

static EMAIL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"[\p{L}\p{N}._%+\-]+@[\p{L}\p{N}\-]+(?:\.[\p{L}\p{N}\-]+)*\.\p{L}{2,}")
        .expect("regex email")
});

static CNPJ: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\b\d{2}\.?\d{3}\.?\d{3}/?\d{4}-?\d{2}\b").expect("regex cnpj"));

static CPF: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\b\d{3}\.?\d{3}\.?\d{3}-?\d{2}\b").expect("regex cpf"));

/// De 13 a 19 dígitos, sozinhos ou em grupos separados por espaço ou hífen. O Luhn decide.
static CARTAO: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\b\d(?:[ \-]?\d){12,18}\b").expect("regex cartao"));

/// Os jeitos de escrever um telefone que não se confundem com outro número.
static TELEFONES: LazyLock<Vec<Regex>> = LazyLock::new(|| {
    [
        // (11) 99999-8888, (11)99999-8888, +55 (11) 99999-8888
        r"(?:\+\s?\d{1,3}[\s.-]?)?\(\d{2,3}\)\s?\d{4,5}[\s.-]?\d{4}\b",
        // +55 11 99999-8888, +1 415 555 0132, +351 912 345 678
        r"\+\d{1,3}[\s.-]?\(?\d{1,4}\)?(?:[\s.-]?\d{2,5}){2,4}\b",
        // 11 99999-8888, 11.99999.8888
        r"\b\d{2}[\s.-]9\d{4}[\s.-]\d{4}\b",
        // 99999-8888
        r"\b9\d{4}-\d{4}\b",
        // 11 3333-4444
        r"\b[1-9][1-9][\s.-][2-5]\d{3}-\d{4}\b",
    ]
    .iter()
    .map(|padrao| Regex::new(padrao).expect("regex telefone"))
    .collect()
});

/// `senha: hunter2`, `password=hunter2`, `API_KEY: abc`: o valor (grupo 1) é o que se esconde.
static ROTULO_DE_SEGREDO: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)\b(?:senha|password|passwd|pwd|secret|segredo|token|api[ _-]?key|chave)\b\s*[:=]\s*(\S+)",
    )
    .expect("regex rotulo")
});

fn digitos(texto: &str) -> Vec<u32> {
    texto.chars().filter_map(|c| c.to_digit(10)).collect()
}

fn todos_iguais(d: &[u32]) -> bool {
    d.windows(2).all(|par| par[0] == par[1])
}

/// O dígito verificador do CPF e do CNPJ: soma ponderada módulo 11.
fn digito_verificador(d: &[u32], pesos: &[u32]) -> u32 {
    let soma: u32 = d.iter().zip(pesos).map(|(a, p)| a * p).sum();
    let resto = soma % 11;
    if resto < 2 {
        0
    } else {
        11 - resto
    }
}

fn cpf_valido(d: &[u32]) -> bool {
    if d.len() != 11 || todos_iguais(d) {
        return false;
    }
    let primeiro = digito_verificador(&d[..9], &[10, 9, 8, 7, 6, 5, 4, 3, 2]);
    let segundo = digito_verificador(&d[..10], &[11, 10, 9, 8, 7, 6, 5, 4, 3, 2]);
    d[9] == primeiro && d[10] == segundo
}

fn cnpj_valido(d: &[u32]) -> bool {
    if d.len() != 14 || todos_iguais(d) {
        return false;
    }
    let primeiro = digito_verificador(&d[..12], &[5, 4, 3, 2, 9, 8, 7, 6, 5, 4, 3, 2]);
    let segundo = digito_verificador(&d[..13], &[6, 5, 4, 3, 2, 9, 8, 7, 6, 5, 4, 3, 2]);
    d[12] == primeiro && d[13] == segundo
}

/// Um telefone tem de 8 a 15 dígitos (o máximo do padrão internacional).
fn quantidade_de_digitos_de_telefone(trecho: &str) -> bool {
    (8..=15).contains(&digitos(trecho).len())
}

/// Procura `regex` no texto e guarda o que passar em `confere`.
fn achar_com(
    regex: &Regex,
    texto: &str,
    tipo: TipoDeDado,
    confere: impl Fn(&str) -> bool,
    saida: &mut Vec<Achado>,
) {
    for m in regex.find_iter(texto) {
        if confere(m.as_str()) {
            saida.push(Achado {
                tipo,
                inicio: m.start(),
                fim: m.end(),
            });
        }
    }
}

/// Tira do começo e do fim do pedaço o que é pontuação de frase, não do segredo. Devolve `inicio..fim` do que
/// sobrou, em bytes do texto.
fn aparar(texto: &str, inicio: usize, fim: usize) -> (usize, usize) {
    let eh_pontuacao = |c: char| {
        matches!(
            c,
            '"' | '\'' | '`' | ',' | ';' | '.' | '(' | ')' | '[' | ']' | '{' | '}' | '<' | '>'
        )
    };
    let pedaco = &texto[inicio..fim];
    let sem_inicio = pedaco.trim_start_matches(eh_pontuacao);
    let novo_inicio = inicio + (pedaco.len() - sem_inicio.len());
    let sem_fim = sem_inicio.trim_end_matches(eh_pontuacao);
    (novo_inicio, novo_inicio + sem_fim.len())
}

/// Cada pedaço sem espaço do texto, com a posição, que `motivo_de_segredo` acha parecido com uma chave.
fn achar_chaves(texto: &str, saida: &mut Vec<Achado>) {
    let mut comeco: Option<usize> = None;
    let fim_do_texto = (texto.len(), ' ');
    for (i, c) in texto.char_indices().chain(std::iter::once(fim_do_texto)) {
        if c.is_whitespace() {
            if let Some(inicio) = comeco.take() {
                avaliar_pedaco(texto, inicio, i, saida);
            }
        } else if comeco.is_none() {
            comeco = Some(i);
        }
    }
}

fn avaliar_pedaco(texto: &str, inicio: usize, fim: usize, saida: &mut Vec<Achado>) {
    let (inicio, fim) = aparar(texto, inicio, fim);
    if fim <= inicio {
        return;
    }
    let pedaco = &texto[inicio..fim];
    // `CHAVE=valor` e `chave:valor` grudados: o segredo é o que vem depois do sinal.
    let valor = pedaco
        .split_once(['=', ':'])
        .map(|(_, resto)| resto)
        .filter(|resto| resto.len() >= 8);
    let motivo = motivo_de_segredo(pedaco).or_else(|| valor.and_then(motivo_de_segredo));
    if let Some(motivo) = motivo {
        let tipo = if motivo.contains("cartão") {
            TipoDeDado::Cartao
        } else {
            TipoDeDado::Chave
        };
        saida.push(Achado { tipo, inicio, fim });
    }
}

fn achar_senhas(texto: &str, saida: &mut Vec<Achado>) {
    for capturas in ROTULO_DE_SEGREDO.captures_iter(texto) {
        if let Some(valor) = capturas.get(1) {
            let (inicio, fim) = aparar(texto, valor.start(), valor.end());
            // Um valor só de pontuação (`senha: ...`) não é valor.
            if fim > inicio {
                saida.push(Achado {
                    tipo: TipoDeDado::Senha,
                    inicio,
                    fim,
                });
            }
        }
    }
}

/// Junta os achados que se tocam por dentro (um telefone que também parece um cartão vira um só); quem começa
/// primeiro dá o tipo.
fn unir(mut achados: Vec<Achado>) -> Vec<Achado> {
    achados.sort_by_key(|a| (a.inicio, std::cmp::Reverse(a.fim)));
    let mut unidos: Vec<Achado> = Vec::new();
    for achado in achados {
        match unidos.last_mut() {
            Some(ultimo) if achado.inicio < ultimo.fim => ultimo.fim = ultimo.fim.max(achado.fim),
            _ => unidos.push(achado),
        }
    }
    unidos
}

/// Tudo o que parece sensível no texto, em ordem e sem sobreposição.
pub fn achar_dados_sensiveis(texto: &str) -> Vec<Achado> {
    let mut achados = Vec::new();
    achar_com(&EMAIL, texto, TipoDeDado::Email, |_| true, &mut achados);
    achar_com(
        &CNPJ,
        texto,
        TipoDeDado::Cnpj,
        |m| cnpj_valido(&digitos(m)),
        &mut achados,
    );
    achar_com(
        &CPF,
        texto,
        TipoDeDado::Cpf,
        |m| cpf_valido(&digitos(m)),
        &mut achados,
    );
    achar_com(&CARTAO, texto, TipoDeDado::Cartao, luhn_ok, &mut achados);
    for regex in TELEFONES.iter() {
        achar_com(
            regex,
            texto,
            TipoDeDado::Telefone,
            quantidade_de_digitos_de_telefone,
            &mut achados,
        );
    }
    achar_chaves(texto, &mut achados);
    achar_senhas(texto, &mut achados);
    unir(achados)
}

#[cfg(test)]
mod testes {
    use super::*;

    /// Os pedaços achados, como texto, para o teste ler o que foi escondido.
    fn achados(texto: &str) -> Vec<(TipoDeDado, &str)> {
        achar_dados_sensiveis(texto)
            .into_iter()
            .map(|a| (a.tipo, &texto[a.inicio..a.fim]))
            .collect()
    }

    /// Junta pedaços para o exemplo não aparecer como um segredo contínuo no código-fonte.
    fn junta(partes: &[&str]) -> String {
        partes.concat()
    }

    #[test]
    fn email_no_meio_da_frase() {
        assert_eq!(
            achados("Fale com maria.silva+nf@exemplo.com.br hoje."),
            vec![(TipoDeDado::Email, "maria.silva+nf@exemplo.com.br")]
        );
        assert_eq!(
            achados("email: Jose@X.IO."),
            vec![(TipoDeDado::Email, "Jose@X.IO")],
            "o ponto final da frase não é do e-mail"
        );
    }

    #[test]
    fn arroba_sem_endereco_nao_e_email() {
        for texto in ["@maria", "preço @ 10", "a@b", "fale@ com a gente"] {
            assert_eq!(achados(texto), vec![], "{texto:?}");
        }
    }

    #[test]
    fn cpf_formatado_ou_so_digitos_com_digito_verificador_certo() {
        assert_eq!(
            achados("CPF 529.982.247-25 do titular"),
            vec![(TipoDeDado::Cpf, "529.982.247-25")]
        );
        assert_eq!(
            achados("cpf 52998224725"),
            vec![(TipoDeDado::Cpf, "52998224725")]
        );
    }

    #[test]
    fn cpf_com_digito_errado_ou_repetido_nao_e_cpf() {
        for texto in [
            "529.982.247-26",
            "111.111.111-11",
            "000.000.000-00",
            "123.456.789-00",
        ] {
            assert_eq!(achados(texto), vec![], "{texto:?}");
        }
    }

    #[test]
    fn cnpj_formatado_ou_so_digitos_com_digito_verificador_certo() {
        assert_eq!(
            achados("CNPJ: 11.222.333/0001-81"),
            vec![(TipoDeDado::Cnpj, "11.222.333/0001-81")]
        );
        assert_eq!(
            achados("11222333000181"),
            vec![(TipoDeDado::Cnpj, "11222333000181")]
        );
        assert_eq!(achados("11.222.333/0001-82"), vec![]);
        assert_eq!(achados("00.000.000/0000-00"), vec![]);
    }

    #[test]
    fn telefones_escritos_do_jeito_de_telefone() {
        for telefone in [
            "(11) 99999-8888",
            "(11)99999-8888",
            "+55 (11) 99999-8888",
            "+55 11 99999-8888",
            "+1 415 555 0132",
            "+351 912 345 678",
            "11 99999-8888",
            "11.99999.8888",
            "99999-8888",
            "11 3333-4444",
            "(21) 2222-3333",
        ] {
            let texto = format!("Ligue para {telefone} depois das 18h");
            assert_eq!(
                achados(&texto),
                vec![(TipoDeDado::Telefone, telefone)],
                "{telefone:?}"
            );
        }
    }

    #[test]
    fn numeros_que_nao_sao_telefone_ficam_em_paz() {
        for texto in [
            "2026-12-01",
            "14:30:05",
            "R$ 1.234,56",
            "versão 1.12.1",
            "192.168.0.1",
            "CEP 01310-100",
            "pedido 1234567890",
            "ISBN 978-0-306-40615-7",
            "10 de dezembro de 2026",
            "+55",
            "(11)",
            // Poucos dígitos demais ou dígitos demais para ser um telefone.
            "+1 2 33 44",
            "+12 3456 7890 1234 5678",
        ] {
            assert_eq!(achados(texto), vec![], "{texto:?}");
        }
    }

    #[test]
    fn cartao_com_luhn_certo() {
        assert_eq!(
            achados("Cartão 4111 1111 1111 1111 validade 12/30"),
            vec![(TipoDeDado::Cartao, "4111 1111 1111 1111")]
        );
        assert_eq!(
            achados("4111-1111-1111-1111"),
            vec![(TipoDeDado::Cartao, "4111-1111-1111-1111")]
        );
        assert_eq!(achados("4111111111111111").len(), 1);
        assert_eq!(achados("4111 1111 1111 1112"), vec![]);
    }

    #[test]
    fn chave_de_api_e_token() {
        let openai = "sk-abcdefghijklmnopqrstuvwxyz";
        assert_eq!(
            achados(&format!("usa a chave {openai} no deploy")),
            vec![(TipoDeDado::Chave, openai)]
        );
        let aws = junta(&["AK", "IAIOSFODNN7EXAMPLE"]);
        assert_eq!(
            achados(&format!("({aws}),")),
            vec![(TipoDeDado::Chave, aws.as_str())],
            "parênteses e vírgula em volta ficam de fora"
        );
        let github = junta(&["gh", "p_123456789012345678901234567890123456"]);
        assert_eq!(achados(&github), vec![(TipoDeDado::Chave, github.as_str())]);
    }

    #[test]
    fn chave_grudada_no_nome_da_variavel() {
        let chave = "sk-abcdefghijklmnopqrstuvwxyz";
        let texto = format!("OPENAI_API_KEY={chave}");
        let achado = achados(&texto);
        assert_eq!(achado.len(), 1);
        assert_eq!(achado[0].0, TipoDeDado::Chave);
        assert!(achado[0].1.contains(chave), "{achado:?}");
    }

    #[test]
    fn texto_comum_nao_parece_chave() {
        for texto in [
            "oi, tudo bem?",
            "https://github.com/kaiolabs/Clippit/pull/21",
            "550e8400-e29b-41d4-a716-446655440000",
            "96e5c92a1b2c3d4e5f6789012345678901234abcd",
            "feature-algo-muito-longo-com-varias-palavras-123",
            "/home/usuario/Documentos/relatorio-final-2026.pdf",
            "minhaFuncaoMuitoLongaDeVerdadeSemDigitos",
        ] {
            assert_eq!(achados(texto), vec![], "{texto:?}");
        }
    }

    #[test]
    fn valor_depois_de_senha_e_escondido() {
        assert_eq!(
            achados("Senha: hunter2"),
            vec![(TipoDeDado::Senha, "hunter2")]
        );
        assert_eq!(
            achados("password=\"abc123\""),
            vec![(TipoDeDado::Senha, "abc123")],
            "as aspas ficam de fora"
        );
        assert_eq!(
            achados("login: maria  token : x9y8z7"),
            vec![(TipoDeDado::Senha, "x9y8z7")]
        );
        assert_eq!(
            achados("API KEY: 12345"),
            vec![(TipoDeDado::Senha, "12345")]
        );
    }

    #[test]
    fn rotulo_sem_valor_nao_esconde_nada() {
        for texto in [
            "Senha:",
            "senha: ...",
            "digite sua senha",
            "o token expirou",
            "chave pix",
        ] {
            assert_eq!(achados(texto), vec![], "{texto:?}");
        }
    }

    #[test]
    fn varios_achados_na_mesma_linha_vem_em_ordem() {
        let texto = "ana@ex.com (11) 99999-8888 529.982.247-25";
        assert_eq!(
            achados(texto),
            vec![
                (TipoDeDado::Email, "ana@ex.com"),
                (TipoDeDado::Telefone, "(11) 99999-8888"),
                (TipoDeDado::Cpf, "529.982.247-25"),
            ]
        );
    }

    #[test]
    fn achados_que_se_tocam_viram_um_so() {
        // Um telefone com código do país tem 13 dígitos e, quando passa no Luhn, também parece um cartão.
        let texto = "+55 11 99999-8888";
        let lista = achar_dados_sensiveis(texto);
        assert_eq!(lista.len(), 1, "{lista:?}");
        assert_eq!((lista[0].inicio, lista[0].fim), (0, texto.len()));
        // Senha cujo valor é uma chave: um achado só, cobrindo o valor.
        let chave = "sk-abcdefghijklmnopqrstuvwxyz";
        let texto = format!("token: {chave}");
        let lista = achados(&texto);
        assert_eq!(lista.len(), 1, "{lista:?}");
        assert_eq!(lista[0].1, chave);
    }

    #[test]
    fn posicoes_respeitam_caracteres_com_acento() {
        let texto = "Olá José — e-mail: josé.silva@exemplo.com é o seu";
        assert_eq!(
            achados(texto),
            vec![(TipoDeDado::Email, "josé.silva@exemplo.com")]
        );
    }

    #[test]
    fn texto_vazio_ou_estranho_nao_quebra() {
        for texto in [
            "",
            " ",
            "\n",
            "😀 😀",
            "—",
            "ç",
            "@",
            "=",
            ":",
            "a=",
            "senha:=",
            "((()))",
        ] {
            let _ = achar_dados_sensiveis(texto);
        }
        assert_eq!(achados(""), vec![]);
    }

    #[test]
    fn digitos_verificadores_conhecidos() {
        assert!(cpf_valido(&digitos("529.982.247-25")));
        assert!(!cpf_valido(&digitos("529.982.247-35")));
        assert!(cnpj_valido(&digitos("11.222.333/0001-81")));
        assert!(!cnpj_valido(&digitos("11.222.333/0001-91")));
    }

    #[test]
    fn cada_tipo_tem_um_id_diferente() {
        let todos = [
            TipoDeDado::Email,
            TipoDeDado::Telefone,
            TipoDeDado::Cpf,
            TipoDeDado::Cnpj,
            TipoDeDado::Cartao,
            TipoDeDado::Chave,
            TipoDeDado::Senha,
        ];
        let mut ids: Vec<&str> = todos.iter().map(|t| t.id()).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), todos.len());
    }
}

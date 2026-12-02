//! Da lista de palavras que o OCR achou ao que tapar: dados pessoais e segredos viram áreas da imagem.
//!
//! A decisão do que é sensível é do `clippit-core` (`achar_dados_sensiveis`, que trabalha sobre texto e devolve
//! posições). Aqui o texto de cada linha é remontado a partir das palavras, e cada achado volta a ser um
//! retângulo: o que cobre as palavras que ele ocupa, só a parte da palavra quando o dado começa ou termina no
//! meio dela (`e-mail:ana@x.com` lido como uma palavra só).
//!
//! Tudo aqui é em pixels da imagem que foi lida; [`para_tela`] leva o resultado para as coordenadas da janela.

use super::ocr::{Caixas, Linha, Palavra};
use crate::geometria::Retangulo;
use clippit_core::privacy::{achar_dados_sensiveis, TipoDeDado};

/// Quanto a tarja sobra em volta do texto: o maior entre isto e uma fração da altura da linha. Uma letra que
/// o OCR mediu justa demais não pode ficar com a pontinha de fora.
const MARGEM_MINIMA: f64 = 2.0;
const MARGEM_POR_ALTURA: f64 = 0.15;

/// Duas palavras com menos que esta fração da altura entre elas são uma só: o OCR às vezes parte um e-mail
/// ou um número no ponto sem que haja espaço de verdade.
const EMENDA_POR_ALTURA: f64 = 0.12;

/// Um pedaço sensível: o que é e onde fica na imagem lida.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Trecho {
    pub tipo: TipoDeDado,
    pub area: Retangulo,
}

/// A linha como texto corrido e o intervalo de bytes que cada palavra ocupa nele.
fn juntar(palavras: &[Palavra]) -> (String, Vec<(usize, usize)>) {
    let mut texto = String::new();
    let mut lugares = Vec::with_capacity(palavras.len());
    for (i, palavra) in palavras.iter().enumerate() {
        if let Some(anterior) = i.checked_sub(1).map(|a| &palavras[a]) {
            let vao = palavra.x - (anterior.x + anterior.largura);
            let altura = anterior.altura.min(palavra.altura);
            if vao >= EMENDA_POR_ALTURA * altura {
                texto.push(' ');
            }
        }
        let inicio = texto.len();
        texto.push_str(&palavra.texto);
        lugares.push((inicio, texto.len()));
    }
    (texto, lugares)
}

fn uniao(a: Retangulo, b: Retangulo) -> Retangulo {
    let x = a.x.min(b.x);
    let y = a.y.min(b.y);
    Retangulo::novo(
        x,
        y,
        a.direita().max(b.direita()) - x,
        a.baixo().max(b.baixo()) - y,
    )
}

/// O trecho da palavra, na horizontal, que o achado ocupa. A palavra toda quando o achado a cobre inteira;
/// do contrário, a fatia proporcional ao número de caracteres, com meio caractere de folga nos lados cortados
/// (o OCR não mede letra por letra e as larguras variam).
fn faixa_da_palavra(
    texto: &str,
    palavra: &Palavra,
    lugar: (usize, usize),
    achado: (usize, usize),
) -> (f64, f64) {
    let (inicio, fim) = (achado.0.max(lugar.0), achado.1.min(lugar.1));
    let total = palavra.texto.chars().count().max(1);
    let antes = texto[lugar.0..inicio].chars().count();
    let dentro = texto[inicio..fim].chars().count();
    let letra = palavra.largura / total as f64;
    let mut esquerda = palavra.x + letra * antes as f64;
    let mut direita = esquerda + letra * dentro as f64;
    if antes > 0 {
        esquerda -= letra / 2.0;
    }
    if antes + dentro < total {
        direita += letra / 2.0;
    }
    (
        esquerda.max(palavra.x),
        direita.min(palavra.x + palavra.largura),
    )
}

fn trechos_da_linha(linha: &Linha, saida: &mut Vec<Trecho>) {
    let (texto, lugares) = juntar(&linha.palavras);
    for achado in achar_dados_sensiveis(&texto) {
        let mut area: Option<Retangulo> = None;
        let mut altura_maxima = 0.0_f64;
        for (palavra, &lugar) in linha.palavras.iter().zip(&lugares) {
            if achado.inicio >= lugar.1 || achado.fim <= lugar.0 {
                continue;
            }
            let (esquerda, direita) =
                faixa_da_palavra(&texto, palavra, lugar, (achado.inicio, achado.fim));
            let pedaco = Retangulo::novo(
                esquerda,
                palavra.y,
                (direita - esquerda).max(0.0),
                palavra.altura,
            );
            altura_maxima = altura_maxima.max(palavra.altura);
            area = Some(area.map_or(pedaco, |a| uniao(a, pedaco)));
        }
        if let Some(area) = area {
            let margem = MARGEM_MINIMA.max(MARGEM_POR_ALTURA * altura_maxima);
            saida.push(Trecho {
                tipo: achado.tipo,
                area: Retangulo::novo(
                    area.x - margem,
                    area.y - margem,
                    area.largura + 2.0 * margem,
                    area.altura + 2.0 * margem,
                ),
            });
        }
    }
}

/// Os pedaços sensíveis do texto lido, cada um com sua área (já com a margem e sem sair da imagem).
pub fn achar_trechos(caixas: &Caixas) -> Vec<Trecho> {
    let mut trechos = Vec::new();
    for linha in &caixas.linhas {
        trechos_da_linha(linha, &mut trechos);
    }
    if caixas.largura > 0.0 && caixas.altura > 0.0 {
        let imagem = Retangulo::novo(0.0, 0.0, caixas.largura, caixas.altura);
        trechos.retain_mut(|t| {
            t.area = t.area.interseccao(&imagem);
            t.area.largura > 0.0 && t.area.altura > 0.0
        });
    }
    trechos
}

/// Junta as áreas que se encostam ou se sobrepõem numa só, para a tarja não sair em pedaços (`ana@x.com` e a
/// palavra seguinte, por exemplo).
pub fn juntar_areas(mut areas: Vec<Retangulo>) -> Vec<Retangulo> {
    let encosta = |a: &Retangulo, b: &Retangulo| {
        a.x <= b.direita() && b.x <= a.direita() && a.y <= b.baixo() && b.y <= a.baixo()
    };
    'recomecar: loop {
        for i in 0..areas.len() {
            for j in (i + 1)..areas.len() {
                if encosta(&areas[i], &areas[j]) {
                    let unida = uniao(areas[i], areas[j]);
                    areas.swap_remove(j);
                    areas[i] = unida;
                    continue 'recomecar;
                }
            }
        }
        break;
    }
    areas.sort_by(|a, b| a.y.total_cmp(&b.y).then(a.x.total_cmp(&b.x)));
    areas
}

/// Leva áreas em pixels da imagem lida (um recorte que começa em `origem`, em pixels da imagem do monitor)
/// para pixels lógicos da janela, onde a seleção e as anotações vivem. `escala` é a razão entre pixels da
/// imagem e pixels lógicos.
pub fn para_tela(areas: &[Retangulo], origem: (f64, f64), escala: (f64, f64)) -> Vec<Retangulo> {
    areas
        .iter()
        .map(|a| {
            Retangulo::novo(
                (origem.0 + a.x) / escala.0,
                (origem.1 + a.y) / escala.1,
                a.largura / escala.0,
                a.altura / escala.1,
            )
        })
        .collect()
}

#[cfg(test)]
mod testes {
    use super::*;

    /// Uma palavra de 10 px por letra e 14 de altura.
    fn palavra(texto: &str, x: f64, y: f64) -> Palavra {
        Palavra {
            texto: texto.to_string(),
            x,
            y,
            largura: 10.0 * texto.chars().count() as f64,
            altura: 14.0,
            confianca: 90.0,
        }
    }

    /// Palavras na mesma linha, separadas por 8 px (um espaço de verdade), a partir de `x`.
    fn linha(palavras: &[&str], x: f64, y: f64) -> Linha {
        let mut cursor = x;
        let palavras: Vec<Palavra> = palavras
            .iter()
            .map(|t| {
                let p = palavra(t, cursor, y);
                cursor += p.largura + 8.0;
                p
            })
            .collect();
        Linha {
            texto: palavras
                .iter()
                .map(|p| p.texto.as_str())
                .collect::<Vec<_>>()
                .join(" "),
            x,
            y,
            largura: cursor - x,
            altura: 14.0,
            palavras,
        }
    }

    fn caixas(linhas: Vec<Linha>) -> Caixas {
        Caixas {
            largura: 1000.0,
            altura: 600.0,
            linhas,
        }
    }

    const M: f64 = 2.1; // 0,15 * 14 de margem

    #[test]
    fn email_numa_palavra_tapa_a_palavra_com_a_margem() {
        let c = caixas(vec![linha(&["Contato:", "ana@exemplo.com"], 100.0, 50.0)]);
        let trechos = achar_trechos(&c);
        assert_eq!(trechos.len(), 1);
        assert_eq!(trechos[0].tipo, TipoDeDado::Email);
        let a = trechos[0].area;
        // "Contato:" tem 8 letras (80 px) + 8 de espaço: o e-mail começa em 188.
        assert!((a.x - (188.0 - M)).abs() < 1e-9, "{a:?}");
        assert!((a.largura - (150.0 + 2.0 * M)).abs() < 1e-9, "{a:?}");
        assert!((a.y - (50.0 - M)).abs() < 1e-9);
        assert!((a.altura - (14.0 + 2.0 * M)).abs() < 1e-9);
    }

    #[test]
    fn dado_no_meio_da_palavra_cobre_so_a_parte_dele_com_meio_caractere_de_folga() {
        // "mail:ana@x.com" lido como uma palavra: 14 letras de 10 px a partir de 100.
        let c = caixas(vec![linha(&["mail:ana@x.com"], 100.0, 50.0)]);
        let trechos = achar_trechos(&c);
        assert_eq!(trechos.len(), 1);
        let a = trechos[0].area;
        // O e-mail ocupa as letras 5..14: de 150 a 240, com 5 px de folga à esquerda (o direito é o fim da palavra).
        assert!((a.x - (145.0 - M)).abs() < 1e-9, "{a:?}");
        assert!((a.direita() - (240.0 + M)).abs() < 1e-9, "{a:?}");
    }

    #[test]
    fn cartao_em_quatro_palavras_vira_uma_tarja_so() {
        let c = caixas(vec![linha(
            &["Cartão", "4111", "1111", "1111", "1111", "vence"],
            10.0,
            10.0,
        )]);
        let trechos = achar_trechos(&c);
        assert_eq!(trechos.len(), 1, "{trechos:?}");
        assert_eq!(trechos[0].tipo, TipoDeDado::Cartao);
        let a = trechos[0].area;
        // De "4111" (começa em 10 + 60 + 8 = 78) até o fim do último "1111" (78 + 4*40 + 3*8 = 262).
        assert!((a.x - (78.0 - M)).abs() < 1e-9, "{a:?}");
        assert!((a.direita() - (262.0 + M)).abs() < 1e-9, "{a:?}");
    }

    #[test]
    fn palavras_coladas_do_ocr_se_juntam_sem_espaco() {
        // O OCR partiu o CPF no hífen, sem espaço de verdade entre as partes.
        let mut l = linha(&["529.982.247-", "25"], 10.0, 10.0);
        l.palavras[1].x = l.palavras[0].x + l.palavras[0].largura + 0.5;
        let c = caixas(vec![l]);
        let trechos = achar_trechos(&c);
        assert_eq!(trechos.len(), 1, "{trechos:?}");
        assert_eq!(trechos[0].tipo, TipoDeDado::Cpf);
    }

    #[test]
    fn com_espaco_de_verdade_entre_as_partes_nao_ha_cpf() {
        let c = caixas(vec![linha(&["529.982.247-", "25"], 10.0, 10.0)]);
        assert!(achar_trechos(&c).is_empty());
    }

    #[test]
    fn juntar_poe_espaco_so_onde_ha_vao() {
        let mut l = linha(&["a", "b", "c"], 0.0, 0.0);
        l.palavras[2].x = l.palavras[1].x + l.palavras[1].largura + 1.0; // 1 px de vão: menos de 0,12 * 14
        let (texto, lugares) = juntar(&l.palavras);
        assert_eq!(texto, "a bc");
        assert_eq!(lugares, vec![(0, 1), (2, 3), (3, 4)]);
    }

    #[test]
    fn linhas_diferentes_dao_tarjas_diferentes_e_a_ordem_e_a_da_leitura() {
        let c = caixas(vec![
            linha(&["ana@exemplo.com"], 100.0, 50.0),
            linha(&["Nada", "aqui"], 100.0, 80.0),
            linha(&["Tel:", "(11)", "99999-8888"], 100.0, 110.0),
        ]);
        let trechos = achar_trechos(&c);
        assert_eq!(trechos.len(), 2, "{trechos:?}");
        assert_eq!(trechos[0].tipo, TipoDeDado::Email);
        assert_eq!(trechos[1].tipo, TipoDeDado::Telefone);
        assert!(trechos[0].area.y < trechos[1].area.y);
    }

    #[test]
    fn valor_depois_de_senha_e_tapado_e_o_rotulo_fica() {
        let c = caixas(vec![linha(&["Senha:", "Tr0ub4dor&3x"], 100.0, 50.0)]);
        let trechos = achar_trechos(&c);
        assert_eq!(trechos.len(), 1, "{trechos:?}");
        assert_eq!(trechos[0].tipo, TipoDeDado::Senha);
        // "Senha:" (6 letras) termina em 160; a tarja começa depois dele.
        assert!(trechos[0].area.x > 160.0, "{:?}", trechos[0].area);
    }

    #[test]
    fn texto_comum_nao_gera_tarja() {
        let c = caixas(vec![linha(
            &["Relatório", "de", "vendas", "—", "dezembro", "2026"],
            10.0,
            10.0,
        )]);
        assert!(achar_trechos(&c).is_empty());
        assert!(achar_trechos(&Caixas::default()).is_empty());
    }

    #[test]
    fn acentos_nao_deslocam_a_fatia_da_palavra() {
        // "José:ana@x.com" — "José:" tem 5 caracteres e 6 bytes.
        let c = caixas(vec![linha(&["José:ana@x.com"], 0.0, 0.0)]);
        let trechos = achar_trechos(&c);
        assert_eq!(trechos.len(), 1);
        let a = trechos[0].area;
        assert!((a.x - (45.0 - M)).abs() < 1e-9, "{a:?}");
    }

    #[test]
    fn tarja_nao_sai_da_imagem() {
        let mut c = caixas(vec![linha(&["ana@exemplo.com"], 0.0, 0.0)]);
        c.largura = 120.0; // a palavra tem 150 px: passa da borda
        c.altura = 14.0;
        let a = achar_trechos(&c)[0].area;
        assert_eq!((a.x, a.y), (0.0, 0.0));
        assert_eq!((a.largura, a.altura), (120.0, 14.0));
    }

    #[test]
    fn sem_o_tamanho_da_imagem_nada_e_cortado() {
        let mut c = caixas(vec![linha(&["ana@exemplo.com"], 0.0, 0.0)]);
        c.largura = 0.0;
        c.altura = 0.0;
        let a = achar_trechos(&c)[0].area;
        assert!(a.x < 0.0, "a margem fica, sem imagem para limitar");
    }

    #[test]
    fn areas_que_se_tocam_viram_uma() {
        let juntas = juntar_areas(vec![
            Retangulo::novo(0.0, 0.0, 10.0, 10.0),
            Retangulo::novo(10.0, 0.0, 10.0, 10.0),
            Retangulo::novo(100.0, 100.0, 5.0, 5.0),
            Retangulo::novo(5.0, 5.0, 10.0, 10.0),
        ]);
        assert_eq!(
            juntas,
            vec![
                Retangulo::novo(0.0, 0.0, 20.0, 15.0),
                Retangulo::novo(100.0, 100.0, 5.0, 5.0)
            ]
        );
        assert!(juntar_areas(vec![]).is_empty());
    }

    #[test]
    fn areas_em_cadeia_se_juntam_mesmo_fora_de_ordem() {
        // A e C só se tocam por causa de B, que vem depois na lista.
        let juntas = juntar_areas(vec![
            Retangulo::novo(0.0, 0.0, 10.0, 10.0),
            Retangulo::novo(20.0, 0.0, 10.0, 10.0),
            Retangulo::novo(8.0, 0.0, 14.0, 10.0),
        ]);
        assert_eq!(juntas, vec![Retangulo::novo(0.0, 0.0, 30.0, 10.0)]);
    }

    #[test]
    fn para_tela_soma_a_origem_e_divide_pela_escala() {
        let telas = para_tela(
            &[Retangulo::novo(20.0, 40.0, 100.0, 30.0)],
            (200.0, 100.0),
            (2.0, 2.0),
        );
        assert_eq!(telas, vec![Retangulo::novo(110.0, 70.0, 50.0, 15.0)]);
        let fracionada = para_tela(
            &[Retangulo::novo(0.0, 0.0, 15.0, 15.0)],
            (0.0, 0.0),
            (1.5, 1.5),
        );
        assert_eq!(fracionada, vec![Retangulo::novo(0.0, 0.0, 10.0, 10.0)]);
    }
}

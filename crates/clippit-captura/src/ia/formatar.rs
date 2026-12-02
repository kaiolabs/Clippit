//! A resposta da IA costuma vir em Markdown. O painel não mostra os asteriscos soltos: negrito, código e
//! títulos viram marcação do pango (o que um `gtk::Label` entende). Só o que uma resposta curta usa de fato;
//! o resto aparece como texto, e o que a pessoa copia é sempre o texto original.

/// Troca os três caracteres que o pango trata como marcação.
fn escapar(texto: &str) -> String {
    let mut saida = String::with_capacity(texto.len());
    for c in texto.chars() {
        match c {
            '&' => saida.push_str("&amp;"),
            '<' => saida.push_str("&lt;"),
            '>' => saida.push_str("&gt;"),
            _ => saida.push(c),
        }
    }
    saida
}

/// `**negrito**` e `` `código` `` numa linha já escapada. Um par que não fecha fica como veio.
fn inline(linha: &str) -> String {
    let mut saida = String::with_capacity(linha.len() + 16);
    let mut resto = linha;
    while !resto.is_empty() {
        if let Some(depois) = resto.strip_prefix('`') {
            if let Some(fim) = depois.find('`').filter(|&fim| fim > 0) {
                saida.push_str("<tt>");
                saida.push_str(&depois[..fim]);
                saida.push_str("</tt>");
                resto = &depois[fim + 1..];
                continue;
            }
        }
        if let Some(depois) = resto.strip_prefix("**") {
            if let Some(fim) = depois.find("**").filter(|&fim| fim > 0) {
                saida.push_str("<b>");
                saida.push_str(&inline_sem_negrito(&depois[..fim]));
                saida.push_str("</b>");
                resto = &depois[fim + 2..];
                continue;
            }
        }
        let c = resto.chars().next().unwrap_or_default();
        saida.push(c);
        resto = &resto[c.len_utf8()..];
    }
    saida
}

/// O miolo de um negrito: só código dentro dele (um negrito dentro de outro não existe).
fn inline_sem_negrito(trecho: &str) -> String {
    let mut saida = String::with_capacity(trecho.len() + 8);
    let mut resto = trecho;
    while !resto.is_empty() {
        if let Some(depois) = resto.strip_prefix('`') {
            if let Some(fim) = depois.find('`').filter(|&fim| fim > 0) {
                saida.push_str("<tt>");
                saida.push_str(&depois[..fim]);
                saida.push_str("</tt>");
                resto = &depois[fim + 1..];
                continue;
            }
        }
        let c = resto.chars().next().unwrap_or_default();
        saida.push(c);
        resto = &resto[c.len_utf8()..];
    }
    saida
}

/// O texto de um título (`## Assim`), se a linha for um: de um a seis `#` seguidos de espaço.
fn titulo(corpo: &str) -> Option<&str> {
    let marcas = corpo.chars().take_while(|&c| c == '#').count();
    if !(1..=6).contains(&marcas) {
        return None;
    }
    corpo[marcas..].strip_prefix(' ')
}

/// O texto de um item de lista (`- item`, `* item`, `+ item`), se a linha for um.
fn item(corpo: &str) -> Option<&str> {
    ["- ", "* ", "+ "]
        .iter()
        .find_map(|m| corpo.strip_prefix(m))
}

/// O Markdown da resposta como marcação do pango.
pub fn markdown_para_pango(texto: &str) -> String {
    let mut linhas: Vec<String> = Vec::new();
    let mut em_bloco_de_codigo = false;
    for linha in texto.lines() {
        // A cerca (```) abre e fecha o bloco e não aparece.
        if linha.trim_start().starts_with("```") {
            em_bloco_de_codigo = !em_bloco_de_codigo;
            continue;
        }
        let escapada = escapar(linha);
        if em_bloco_de_codigo {
            linhas.push(format!("<tt>{escapada}</tt>"));
            continue;
        }
        let corpo = escapada.trim_start();
        let recuo = &escapada[..escapada.len() - corpo.len()];
        linhas.push(if let Some(texto) = titulo(corpo) {
            format!("<b>{}</b>", inline(texto.trim()))
        } else if let Some(texto) = item(corpo) {
            format!("{recuo}•  {}", inline(texto))
        } else {
            format!("{recuo}{}", inline(corpo))
        });
    }
    linhas.join("\n")
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn negrito_e_codigo_viram_marcacao() {
        assert_eq!(
            markdown_para_pango("Use **cuidado** com `rm -rf`."),
            "Use <b>cuidado</b> com <tt>rm -rf</tt>."
        );
    }

    #[test]
    fn codigo_dentro_de_negrito_e_negrito_dentro_de_codigo() {
        assert_eq!(
            markdown_para_pango("**veja `x`**"),
            "<b>veja <tt>x</tt></b>"
        );
        // O que está entre crases fica como está, asteriscos inclusive.
        assert_eq!(markdown_para_pango("`a **b** c`"), "<tt>a **b** c</tt>");
    }

    #[test]
    fn marcador_que_nao_fecha_fica_como_veio() {
        assert_eq!(markdown_para_pango("2 ** 3 e `solto"), "2 ** 3 e `solto");
        assert_eq!(markdown_para_pango("**sem fim"), "**sem fim");
        assert_eq!(markdown_para_pango("a **** b"), "a **** b");
        assert_eq!(markdown_para_pango("a `` b"), "a `` b");
    }

    #[test]
    fn caracteres_de_marcacao_do_texto_sao_escapados() {
        assert_eq!(
            markdown_para_pango("a < b && c > d <b>não</b>"),
            "a &lt; b &amp;&amp; c &gt; d &lt;b&gt;não&lt;/b&gt;"
        );
        assert_eq!(
            markdown_para_pango("`<div>&</div>`"),
            "<tt>&lt;div&gt;&amp;&lt;/div&gt;</tt>"
        );
    }

    #[test]
    fn titulos_ficam_em_negrito_e_listas_ganham_bolinha() {
        assert_eq!(markdown_para_pango("# Título"), "<b>Título</b>");
        assert_eq!(
            markdown_para_pango("### Outro **x**"),
            "<b>Outro <b>x</b></b>"
        );
        assert_eq!(
            markdown_para_pango("- um\n* dois\n  - três"),
            "•  um\n•  dois\n  •  três"
        );
        // Sem espaço depois do `#` não é título; sete `#` também não.
        assert_eq!(markdown_para_pango("#hashtag"), "#hashtag");
        assert_eq!(markdown_para_pango("####### nada"), "####### nada");
    }

    #[test]
    fn blocos_de_codigo_ficam_em_monoespacado_sem_as_cercas() {
        let texto = "Rode:\n```bash\nls -la **\necho \"a < b\"\n```\nPronto.";
        assert_eq!(
            markdown_para_pango(texto),
            "Rode:\n<tt>ls -la **</tt>\n<tt>echo \"a &lt; b\"</tt>\nPronto."
        );
        // Bloco que não fecha vale até o fim.
        assert_eq!(markdown_para_pango("```\na\nb"), "<tt>a</tt>\n<tt>b</tt>");
    }

    #[test]
    fn texto_comum_e_vazio_passam_sem_mudar() {
        assert_eq!(
            markdown_para_pango("Só uma frase, com acentuação."),
            "Só uma frase, com acentuação."
        );
        assert_eq!(markdown_para_pango(""), "");
        assert_eq!(markdown_para_pango("a\n\nb"), "a\n\nb");
    }

    #[test]
    fn a_saida_sempre_e_marcacao_valida_do_pango() {
        let entradas = [
            "**a** `b` # c",
            "```\n<tt>\n```",
            "**`**",
            "`**`**",
            "***x***",
            "- **x**\n- `y`\n# z",
            "&amp; &lt; já escapado no original",
            "linha com \\ barra e % por cento",
            "```",
            "``` ```",
            "**\n**",
            "texto com emoji 🙂 e **negrito 🙂**",
            "<<<>>>&&&",
        ];
        for entrada in entradas {
            let marcacao = markdown_para_pango(entrada);
            assert!(
                pango::parse_markup(&marcacao, '\0').is_ok(),
                "{entrada:?} → {marcacao:?}"
            );
        }
    }
}

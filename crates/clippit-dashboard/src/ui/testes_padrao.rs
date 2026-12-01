//! Regras de padrão do painel, conferidas pelo `cargo test`: o que o `kit` resolve, as telas não refazem à mão.
//!
//! 1. Nenhum texto de tela fica escrito direto no código: vem de `t!`, para existir em português e em inglês.
//! 2. Diálogos e seletores de arquivo só nascem no `kit` (`dialogos`, `arquivos`).
//! 3. Toda página é montada com o `kit::Pagina`, não com `AdwPreferencesPage`.
//! 4. Configuração só é gravada pelo `kit::ajustes`, que avisa o usuário quando a gravação falha.
//!
//! Durante uma migração dá para conferir só alguns caminhos (pedaços do caminho dentro de `src/ui`, separados por
//! vírgula): `CLIPPIT_LINT_ARQUIVOS=ia/,modelos.rs cargo test -p clippit-dashboard testes_padrao`.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

/// Chamadas que mostram ao usuário os textos que recebem: um literal em qualquer argumento delas é texto de tela.
const MOSTRAM_TEXTO: &[&str] = &[
    // GTK e libadwaita
    ".set_title(",
    ".set_subtitle(",
    ".set_label(",
    ".set_text(",
    ".set_description(",
    ".set_heading(",
    ".set_body(",
    ".set_tooltip_text(",
    ".set_placeholder_text(",
    ".set_markup(",
    ".title(",
    ".subtitle(",
    ".label(",
    ".tooltip_text(",
    ".placeholder_text(",
    ".description(",
    ".text(",
    "Label::new(",
    "Button::with_label(",
    "add_response(",
    // kit
    "toast::mostrar(",
    "toast::erro(",
    "grupo(",
    "grupo_com_acao(",
    "nota(",
    "linha_info(",
    "linha_liga(",
    "linha_liga_conf(",
    "linha_liga_config(",
    "linha_numero(",
    "linha_escolha(",
    "linha_texto(",
    "linha_acao(",
    "linha_com_selos(",
    "linha_link(",
    "linha_link_resumo(",
    "selo(",
    "selo_ligado(",
    "botao(",
    "estado_vazio(",
    "aviso(",
    "aviso_com_acao(",
    "confirmar(",
    "informar(",
];

/// Chamadas que recebem listas de opções (`&[("id", "Rótulo")]`): qualquer literal dentro delas, em qualquer
/// profundidade, é texto de tela (os ids técnicos não parecem frase e passam).
const RECEBEM_LISTAS: &[&str] = &["linha_escolha(", "StringList::new("];

/// Nomes de produtos e termos técnicos que se escrevem igual em qualquer idioma.
const IGUAL_EM_QUALQUER_IDIOMA: &[&str] = &[
    "Claude Code",
    "Codex",
    "Cursor",
    "OpenRouter",
    "OpenAI",
    "Anthropic",
    "Gemini",
    "Groq",
    "Ollama",
    "llama.cpp",
    "Hunspell",
    "NVIDIA",
    "GNOME",
    "Firefox",
    "Chromium",
    "Chrome",
    "Brave",
    "OK",
];

fn listar_rs(dir: &Path, saida: &mut Vec<PathBuf>) {
    let Ok(entradas) = std::fs::read_dir(dir) else {
        return;
    };
    for entrada in entradas.flatten() {
        let caminho = entrada.path();
        if caminho.is_dir() {
            listar_rs(&caminho, saida);
        } else if caminho.extension().and_then(|e| e.to_str()) == Some("rs") {
            saida.push(caminho);
        }
    }
    saida.sort();
}

/// O código de cada tela, sem o `kit` e sem os testes: o caminho (relativo a `src/ui`) e o texto até o primeiro
/// `#[cfg(test)]`.
fn fontes_das_telas() -> Vec<(String, String)> {
    let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/ui");
    let mut arquivos = Vec::new();
    listar_rs(&base, &mut arquivos);
    let filtro: Option<Vec<String>> = std::env::var("CLIPPIT_LINT_ARQUIVOS").ok().map(|v| {
        v.split(',')
            .map(|p| p.trim().to_string())
            .filter(|p| !p.is_empty())
            .collect()
    });
    let mut saida = Vec::new();
    for caminho in arquivos {
        let rel = caminho
            .strip_prefix(&base)
            .expect("dentro de src/ui")
            .to_string_lossy()
            .replace('\\', "/");
        if rel.starts_with("kit/")
            || rel.starts_with("testes")
            || rel.ends_with("/testes.rs")
            || rel == "qa_visual.rs"
        {
            continue;
        }
        if let Some(filtro) = &filtro {
            if !filtro.iter().any(|p| rel.contains(p.as_str())) {
                continue;
            }
        }
        let texto = std::fs::read_to_string(&caminho).expect("ler fonte");
        // Comentários de linha viram linhas vazias (as linhas dos relatórios continuam certas): explicar o que o
        // kit substitui não pode acusar quem o explica.
        let texto: Vec<&str> = texto
            .lines()
            .map(|l| {
                if l.trim_start().starts_with("//") {
                    ""
                } else {
                    l
                }
            })
            .collect();
        saida.push((rel, sem_testes(&texto.join("\n"))));
    }
    saida
}

/// O código sem os itens `#[cfg(test)]` (módulos de teste dentro do arquivo, `mod testes;`, `use` só de teste):
/// o que o usuário não roda não entra nas regras.
fn sem_testes(codigo: &str) -> String {
    const MARCA: &str = "#[cfg(test)]";
    let mut saida = String::new();
    let mut resto = codigo;
    while let Some(pos) = resto.find(MARCA) {
        saida.push_str(&resto[..pos]);
        let depois = &resto[pos + MARCA.len()..];
        let bytes = depois.as_bytes();
        // O item termina no `;` (`mod x;`, `use ...;`) ou no `}` que fecha o primeiro `{`.
        let mut fim = depois.len();
        let mut i = 0;
        while i < bytes.len() {
            match bytes[i] {
                b'"' => match fim_do_literal(depois, i) {
                    Some(f) => i = f,
                    None => break,
                },
                b';' => {
                    fim = i + 1;
                    break;
                }
                b'{' => {
                    let mut nivel = 0usize;
                    let mut j = i;
                    while j < bytes.len() {
                        match bytes[j] {
                            b'"' => match fim_do_literal(depois, j) {
                                Some(f) => j = f,
                                None => {
                                    j = bytes.len();
                                    break;
                                }
                            },
                            b'{' => nivel += 1,
                            b'}' => {
                                nivel -= 1;
                                if nivel == 0 {
                                    break;
                                }
                            }
                            _ => {}
                        }
                        j += 1;
                    }
                    fim = (j + 1).min(depois.len());
                    break;
                }
                _ => {}
            }
            i += 1;
        }
        resto = &depois[fim..];
    }
    saida.push_str(resto);
    saida
}

/// Onde termina o literal de texto que começa em `abre` (a aspa de abertura); devolve o índice da aspa de fecho.
fn fim_do_literal(codigo: &str, abre: usize) -> Option<usize> {
    let bytes = codigo.as_bytes();
    let mut i = abre + 1;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 2,
            b'"' => return Some(i),
            _ => i += 1,
        }
    }
    None
}

/// Os argumentos de primeiro nível da chamada cujo `(` fica logo antes de `inicio`: cada um com a posição onde
/// começa. Termina no `)` que fecha a chamada.
fn argumentos(codigo: &str, inicio: usize) -> Vec<(usize, &str)> {
    let bytes = codigo.as_bytes();
    let mut saida = Vec::new();
    let mut profundidade = 0usize;
    let mut comeco = inicio;
    let mut i = inicio;
    while i < bytes.len() {
        match bytes[i] {
            b'"' => match fim_do_literal(codigo, i) {
                Some(fim) => i = fim,
                None => break,
            },
            b'(' | b'[' | b'{' => profundidade += 1,
            b')' | b']' | b'}' => {
                if profundidade == 0 {
                    saida.push((comeco, &codigo[comeco..i]));
                    return saida;
                }
                profundidade -= 1;
            }
            b',' if profundidade == 0 => {
                saida.push((comeco, &codigo[comeco..i]));
                comeco = i + 1;
            }
            _ => {}
        }
        i += 1;
    }
    saida
}

/// Todos os literais de texto dentro de um trecho de código, com a posição onde cada um começa.
fn literais_dentro(trecho: &str) -> Vec<(usize, &str)> {
    let bytes = trecho.as_bytes();
    let mut saida = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'"' {
            let Some(fim) = fim_do_literal(trecho, i) else {
                break;
            };
            saida.push((i, &trecho[i + 1..fim]));
            i = fim;
        }
        i += 1;
    }
    saida
}

/// O literal que um argumento é (`"x"`, `Some("x")`, `&format!("x", ..)`), se ele é só isso.
fn literal_do_argumento(argumento: &str) -> Option<&str> {
    let mut resto = argumento.trim();
    loop {
        let novo = ["Some(", "&format!(", "format!(", "&"]
            .iter()
            .find_map(|p| resto.strip_prefix(p));
        match novo {
            Some(n) => resto = n.trim_start(),
            None => break,
        }
    }
    let resto = resto.strip_prefix('"')?;
    let fim = fim_do_literal(&format!("\"{resto}"), 0)?;
    Some(&resto[..fim - 1])
}

/// Tem cara de frase que o usuário lê: mais de uma palavra, letra acentuada ou uma palavra com inicial maiúscula.
/// Identificadores técnicos (`clippit-correct`, `gguf`) e símbolos (`→`, `…`) não contam.
fn parece_texto_de_tela(literal: &str) -> bool {
    let sem_marcas = literal.replace("{}", "").replace("{:?}", "");
    let texto = sem_marcas.trim();
    if !texto.chars().any(char::is_alphabetic) || IGUAL_EM_QUALQUER_IDIOMA.contains(&texto) {
        return false;
    }
    let varias_palavras = texto.split_whitespace().count() > 1;
    let acentuado = texto.chars().any(|c| c.is_alphabetic() && !c.is_ascii());
    let inicial_maiuscula = texto.chars().next().is_some_and(char::is_uppercase)
        && texto.chars().filter(|c| c.is_alphabetic()).count() >= 4;
    varias_palavras || acentuado || inicial_maiuscula
}

/// Os textos de tela escritos direto no código: a linha e o texto.
fn textos_fixos(codigo: &str) -> Vec<(usize, String)> {
    let mut achados = Vec::new();
    for prefixo in MOSTRAM_TEXTO {
        let mut de = 0;
        while let Some(pos) = codigo[de..].find(prefixo) {
            let comeco = de + pos;
            let depois = comeco + prefixo.len();
            de = depois;
            // `fn nota(`, `fn grupo(`: a definição não é uma chamada, e `x_grupo(` é outra função.
            let antes = &codigo[..comeco];
            let letra_antes = antes.chars().next_back();
            if !prefixo.starts_with('.')
                && letra_antes.is_some_and(|c| c.is_alphanumeric() || c == '_')
            {
                continue;
            }
            if antes.trim_end().ends_with("fn") {
                continue;
            }
            for (onde, argumento) in argumentos(codigo, depois) {
                if let Some(literal) = literal_do_argumento(argumento) {
                    if parece_texto_de_tela(literal) {
                        // A linha é a do literal, não a da vírgula que o antecede.
                        let literal_em = onde + argumento.len() - argumento.trim_start().len();
                        let linha = codigo[..literal_em].matches('\n').count() + 1;
                        achados.push((linha, literal.to_string()));
                    }
                }
            }
        }
    }
    for prefixo in RECEBEM_LISTAS {
        let mut de = 0;
        while let Some(pos) = codigo[de..].find(prefixo) {
            let depois = de + pos + prefixo.len();
            de = depois;
            if codigo[..de - prefixo.len()].trim_end().ends_with("fn") {
                continue;
            }
            for (onde, argumento) in argumentos(codigo, depois) {
                for (desloc, literal) in literais_dentro(argumento) {
                    if parece_texto_de_tela(literal) {
                        let linha = codigo[..onde + desloc].matches('\n').count() + 1;
                        achados.push((linha, literal.to_string()));
                    }
                }
            }
        }
    }
    achados.sort();
    achados.dedup();
    achados
}

/// Onde termina o trecho que começa em `de` e vai até o `;` de primeiro nível (o de uma `const`).
fn ate_ponto_e_virgula(codigo: &str, de: usize) -> &str {
    let bytes = codigo.as_bytes();
    let mut profundidade = 0usize;
    let mut i = de;
    while i < bytes.len() {
        match bytes[i] {
            b'"' => match fim_do_literal(codigo, i) {
                Some(fim) => i = fim,
                None => break,
            },
            b'(' | b'[' | b'{' => profundidade += 1,
            b')' | b']' | b'}' => profundidade = profundidade.saturating_sub(1),
            b';' if profundidade == 0 => return &codigo[de..i],
            _ => {}
        }
        i += 1;
    }
    &codigo[de..]
}

/// Frase de tela dentro de uma tabela ou de um `match`: começa com maiúscula e tem mais de uma palavra ou uma
/// letra acentuada. Ficou mais estrita que `parece_texto_de_tela` porque tabelas guardam muitos nomes técnicos
/// (`"Escape"`, `"<Alt>space"`).
fn parece_frase_de_tela(literal: &str) -> bool {
    let texto = literal.trim();
    texto.chars().next().is_some_and(char::is_uppercase)
        && parece_texto_de_tela(texto)
        && (texto.split_whitespace().count() > 1
            || texto.chars().any(|c| c.is_alphabetic() && !c.is_ascii()))
}

/// Textos de tela guardados em `const`/`static` (tabelas de atalhos, listas de opções) e devolvidos por `match`:
/// o texto tem que sair de uma função que chama `t!`, senão o inglês não existe.
fn textos_em_tabelas(codigo: &str) -> Vec<(usize, String)> {
    let mut achados = Vec::new();
    let mut trechos: Vec<(usize, &str)> = Vec::new();
    for palavra in ["const ", "static "] {
        for (inicio, _) in codigo.match_indices(palavra) {
            let comeco_da_linha = codigo[..inicio].rfind('\n').map_or(0, |p| p + 1);
            let antes = codigo[comeco_da_linha..inicio].trim();
            if !(antes.is_empty() || antes == "pub" || antes.starts_with("pub(")) {
                continue;
            }
            if codigo[inicio + palavra.len()..].starts_with("fn ") {
                continue;
            }
            let Some(igual) = codigo[inicio..].find('=') else {
                continue;
            };
            let corpo_em = inicio + igual + 1;
            trechos.push((corpo_em, ate_ponto_e_virgula(codigo, corpo_em)));
        }
    }
    for (de, _) in codigo.match_indices("=> ") {
        let depois = de + 3;
        if codigo[depois..].starts_with('"') {
            if let Some(fim) = fim_do_literal(codigo, depois) {
                trechos.push((depois, &codigo[depois..=fim]));
            }
        }
    }
    for (em, trecho) in trechos {
        for (desloc, literal) in literais_dentro(trecho) {
            if parece_frase_de_tela(literal) {
                let linha = codigo[..em + desloc].matches('\n').count() + 1;
                achados.push((linha, literal.to_string()));
            }
        }
    }
    achados.sort();
    achados.dedup();
    achados
}

/// Junta as ocorrências de um texto proibido por arquivo, no formato `arquivo:linha: texto`.
fn relatar(por_arquivo: Vec<(String, Vec<(usize, String)>)>) -> String {
    let mut saida = String::new();
    for (arquivo, achados) in por_arquivo {
        for (linha, texto) in achados {
            let _ = writeln!(saida, "{arquivo}:{linha}: {texto}");
        }
    }
    saida
}

#[test]
fn o_leitor_de_textos_fixos_acerta() {
    // O que é texto de tela escrito direto no código…
    for codigo in [
        r#"linha.set_title("Onde roda");"#,
        r#"linha.set_subtitle("Automático usa a placa");"#,
        r#"grupo("Histórico", None)"#,
        r#"toast::erro(&format!("Não gravei {x}"))"#,
        r#"dialogo.add_response("ok", "Entendi");"#,
        r#"gtk::Button::builder().label("Instalar").build()"#,
        r#"w.set_tooltip_text(Some("Apagar tudo"));"#,
        r#"linha_escolha("t", "s", &[("ia", "Com IA")], "ia", |_| {})"#,
        r#"gtk::StringList::new(&["Automático", "Placa"])"#,
    ] {
        assert!(!textos_fixos(codigo).is_empty(), "devia achar: {codigo}");
    }
    // …e o que não é: tradução, identificador técnico, símbolo, texto vazio, definição e código de teste.
    for codigo in [
        r#"linha.set_title(&t!("dash.ia.x"));"#,
        r#"linha.set_title(&t!("dash.ia.x", n = 3));"#,
        r#"w.add_css_class("clip-nota");"#,
        r#"w.set_label("→");"#,
        r#"aviso.set_text("");"#,
        r#"let r = conf::get("device");"#,
        r#"pub fn nota(texto: &str) -> gtk::Label {"#,
        r#"linha.set_title("Claude Code");"#,
        r#"binario.set_label("clippit-correct");"#,
        r#"linha_escolha("t", "s", &[("texto", "texto")], "ia", |_| {})"#,
    ] {
        assert!(textos_fixos(codigo).is_empty(), "não devia achar: {codigo}");
    }
    // Acha o literal mesmo quando o texto vem em outra posição e a chamada quebra em várias linhas.
    let achados = textos_fixos("linha_info(\n    &t!(\"a.b\"),\n    \"Texto solto aqui\",\n)");
    assert_eq!(achados, vec![(3, "Texto solto aqui".to_string())]);
}

#[test]
fn o_leitor_de_tabelas_acerta() {
    let achados = textos_em_tabelas(
        "pub const ATALHOS: &[(&str, &str, &str)] = &[\n    (\"lancador\", \"<Alt>space\", \"Abrir o lançador\"),\n    (\"fechar\", \"Escape\", \"Fechar\"),\n];\n\
         const CSS: &str = \"box { color: red }\";\nfn rotulo(x: u8) -> String { match x { 0 => \"Desligado por padrão\", _ => \"Alt\" } }",
    );
    let textos: Vec<_> = achados.into_iter().map(|(_, t)| t).collect();
    assert_eq!(textos, ["Abrir o lançador", "Desligado por padrão"]);
}

#[test]
fn o_leitor_ignora_os_testes_mas_nao_o_que_vem_depois() {
    let codigo = sem_testes(
        "a.set_title(\"Fora\");\n#[cfg(test)]\nmod t {\n    fn x() { if true { b.set_title(\"Dentro de teste\"); } }\n}\n\
         #[cfg(test)]\nmod testes;\nc.set_title(\"Depois do teste\");",
    );
    let textos: Vec<_> = textos_fixos(&codigo).into_iter().map(|(_, t)| t).collect();
    assert_eq!(textos, ["Fora", "Depois do teste"]);
}

#[test]
fn nenhum_texto_de_tela_fica_escrito_no_codigo() {
    let fontes = fontes_das_telas();
    let por_arquivo: Vec<_> = fontes
        .iter()
        .map(|(arquivo, codigo)| {
            let mut achados = textos_fixos(codigo);
            achados.extend(textos_em_tabelas(codigo));
            achados.sort();
            achados.dedup();
            (arquivo.clone(), achados)
        })
        .filter(|(_, achados)| !achados.is_empty())
        .collect();
    let total: usize = por_arquivo.iter().map(|(_, a)| a.len()).sum();
    assert!(
        total == 0,
        "{total} texto(s) de tela escritos no código; use t!(\"…\") com as duas línguas em \
         crates/clippit-core/locales/dashboard/:\n{}",
        relatar(por_arquivo)
    );
}

#[test]
fn caixas_e_seletores_so_nascem_no_kit() {
    const PROIBIDO: &[(&str, &str)] = &[
        (
            "MessageDialog::new(",
            "kit::dialogos::confirmar ou informar",
        ),
        (
            "MessageDialog::builder(",
            "kit::dialogos::confirmar ou informar",
        ),
        ("AlertDialog::new(", "kit::dialogos::confirmar ou informar"),
        ("FileChooserNative::new(", "kit::arquivos"),
        ("FileChooserDialog::new(", "kit::arquivos"),
        ("FileDialog::new(", "kit::arquivos"),
    ];
    let mut achados = String::new();
    for (arquivo, codigo) in fontes_das_telas() {
        for (padrao, use_isto) in PROIBIDO {
            if codigo.contains(padrao) {
                let _ = writeln!(achados, "{arquivo}: {padrao} (use {use_isto})");
            }
        }
    }
    assert!(achados.is_empty(), "montado à mão fora do kit:\n{achados}");
}

#[test]
fn toda_pagina_usa_o_kit_pagina() {
    let mut achados = String::new();
    for (arquivo, codigo) in fontes_das_telas() {
        // O `shell` é o único que conhece a largura das páginas; as demais só montam `Pagina`.
        if arquivo.starts_with("shell/") {
            continue;
        }
        if codigo.contains("PreferencesPage") {
            let _ = writeln!(achados, "{arquivo}: AdwPreferencesPage (use kit::Pagina)");
        }
    }
    assert!(achados.is_empty(), "página montada sem o kit:\n{achados}");
}

#[test]
fn configuracao_so_e_gravada_pelo_kit() {
    const PROIBIDO: &[&str] = &["conf::set(", "conf::set_many(", ".save()"];
    let mut achados = String::new();
    for (arquivo, codigo) in fontes_das_telas() {
        // `conf.rs` é quem escreve o arquivo; o `kit::ajustes` é quem as telas chamam.
        if arquivo == "conf.rs" {
            continue;
        }
        for padrao in PROIBIDO {
            for (n, linha) in codigo.lines().enumerate() {
                let sem_comentario = linha.split("//").next().unwrap_or("");
                if sem_comentario.contains(padrao) {
                    let _ = writeln!(achados, "{arquivo}:{}: {}", n + 1, linha.trim());
                }
            }
        }
    }
    assert!(
        achados.is_empty(),
        "gravação de configuração fora do kit::ajustes (se falhar, o usuário não fica sabendo):\n{achados}"
    );
}

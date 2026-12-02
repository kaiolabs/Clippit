//! Teclas fixas: as que já vêm no Clippit e não dá para trocar (listas, chat, assistente, emojis, captura de tela…).
//!
//! É uma página só de leitura, ao lado das duas de Atalhos que se editam (as globais e as de dentro do lançador).
//! Cada linha diz o que a tecla faz e mostra a tecla; os textos vêm todos do `t!`, em português e em inglês.

use crate::ui::kit::linhas::{grupo, linha_com_selos, nota};
use crate::ui::kit::selos::tecla;
use crate::ui::kit::Pagina;
use adw::prelude::*;
use libadwaita as adw;
use rust_i18n::t;

/// Uma linha da página: o que a tecla faz, uma explicação curta (pode ficar vazia) e as teclas.
struct Fixa {
    titulo: String,
    desc: String,
    teclas: Vec<String>,
}

struct GrupoFixas {
    titulo: String,
    desc: Option<String>,
    itens: Vec<Fixa>,
}

/// `fixa!(título, descrição, [teclas])` (a descrição é opcional). Título e descrição são chaves do `t!`; as
/// teclas são o que aparece nelas, que não muda de idioma, ou um `t!` quando muda ("Botão direito").
macro_rules! fixa {
    ($titulo:literal, $desc:literal, [$($tecla:expr),+ $(,)?]) => {
        Fixa {
            titulo: t!($titulo).into_owned(),
            desc: t!($desc).into_owned(),
            teclas: vec![$(String::from($tecla)),+],
        }
    };
    ($titulo:literal, [$($tecla:expr),+ $(,)?]) => {
        Fixa {
            titulo: t!($titulo).into_owned(),
            desc: String::new(),
            teclas: vec![$(String::from($tecla)),+],
        }
    };
}

fn grupos_fixos() -> Vec<GrupoFixas> {
    vec![
        GrupoFixas {
            titulo: t!("dash.atalhos.fixas_grupo_gatilhos").into_owned(),
            desc: None,
            itens: vec![
                fixa!(
                    "dash.atalhos.fixas_gatilho_emoji_titulo",
                    "dash.atalhos.fixas_gatilho_emoji_desc",
                    [":"]
                ),
                fixa!(
                    "dash.atalhos.fixas_gatilho_snippets_titulo",
                    "dash.atalhos.fixas_gatilho_snippets_desc",
                    [";"]
                ),
                fixa!(
                    "dash.atalhos.fixas_gatilho_devtools_titulo",
                    "dash.atalhos.fixas_gatilho_devtools_desc",
                    [">"]
                ),
                fixa!(
                    "dash.atalhos.fixas_gatilho_chat_titulo",
                    "dash.atalhos.fixas_gatilho_chat_desc",
                    ["?"]
                ),
            ],
        },
        GrupoFixas {
            titulo: t!("dash.atalhos.fixas_grupo_listas").into_owned(),
            desc: None,
            itens: vec![
                fixa!(
                    "dash.atalhos.fixas_lista_mover_titulo",
                    "dash.atalhos.fixas_lista_mover_desc",
                    ["↑", "↓"]
                ),
                fixa!(
                    "dash.atalhos.fixas_lista_pular_titulo",
                    "dash.atalhos.fixas_lista_pular_desc",
                    ["PgUp", "PgDn"]
                ),
                fixa!(
                    "dash.atalhos.fixas_lista_escolher_titulo",
                    "dash.atalhos.fixas_lista_escolher_desc",
                    ["Enter"]
                ),
                fixa!(
                    "dash.atalhos.fixas_lista_tirar_titulo",
                    "dash.atalhos.fixas_lista_tirar_desc",
                    ["Del"]
                ),
            ],
        },
        GrupoFixas {
            titulo: t!("dash.atalhos.fixas_grupo_chat").into_owned(),
            desc: None,
            itens: vec![
                fixa!("dash.atalhos.fixas_chat_enviar_titulo", ["Enter"]),
                fixa!(
                    "dash.atalhos.fixas_chat_copiar_titulo",
                    "dash.atalhos.fixas_chat_copiar_desc",
                    ["Enter"]
                ),
                fixa!(
                    "dash.atalhos.fixas_chat_aprovar_titulo",
                    "dash.atalhos.fixas_chat_aprovar_desc",
                    ["Enter"]
                ),
                fixa!(
                    "dash.atalhos.fixas_chat_negar_titulo",
                    "dash.atalhos.fixas_chat_negar_desc",
                    ["Esc"]
                ),
                fixa!(
                    "dash.atalhos.fixas_chat_opcoes_titulo",
                    "dash.atalhos.fixas_chat_opcoes_desc",
                    ["↑", "↓", "Enter"]
                ),
                fixa!(
                    "dash.atalhos.fixas_chat_anexar_titulo",
                    "dash.atalhos.fixas_chat_anexar_desc",
                    ["@", "Tab"]
                ),
            ],
        },
        GrupoFixas {
            titulo: t!("dash.atalhos.fixas_grupo_emojis").into_owned(),
            desc: None,
            itens: vec![
                fixa!(
                    "dash.atalhos.fixas_emoji_mover_titulo",
                    ["←", "→", "↑", "↓"]
                ),
                fixa!(
                    "dash.atalhos.fixas_emoji_usar_titulo",
                    "dash.atalhos.fixas_emoji_usar_desc",
                    ["Enter"]
                ),
            ],
        },
        GrupoFixas {
            titulo: t!("dash.atalhos.fixas_grupo_assistente").into_owned(),
            desc: None,
            itens: vec![
                fixa!(
                    "dash.atalhos.fixas_assist_escolher_titulo",
                    "dash.atalhos.fixas_assist_escolher_desc",
                    ["1", "2", "3"]
                ),
                fixa!(
                    "dash.atalhos.fixas_assist_inserir_titulo",
                    "dash.atalhos.fixas_assist_inserir_desc",
                    ["Enter"]
                ),
                fixa!(
                    "dash.atalhos.fixas_assist_fechar_titulo",
                    "dash.atalhos.fixas_assist_fechar_desc",
                    ["Esc"]
                ),
            ],
        },
        GrupoFixas {
            titulo: t!("dash.atalhos.fixas_grupo_corretor").into_owned(),
            desc: None,
            itens: vec![
                fixa!("dash.atalhos.fixas_corretor_fechar_titulo", ["Esc"]),
                fixa!(
                    "dash.atalhos.fixas_corretor_desfazer_titulo",
                    "dash.atalhos.fixas_corretor_desfazer_desc",
                    ["Ctrl+Z"]
                ),
            ],
        },
        GrupoFixas {
            titulo: t!("dash.atalhos.fixas_grupo_ferramentas").into_owned(),
            desc: Some(t!("dash.atalhos.fixas_grupo_ferramentas_desc").into_owned()),
            itens: vec![
                fixa!(
                    "dash.atalhos.fixas_ferr_selecionar_titulo",
                    "dash.atalhos.fixas_ferr_selecionar_desc",
                    ["V"]
                ),
                fixa!("dash.atalhos.fixas_ferr_lapis_titulo", ["P"]),
                fixa!("dash.atalhos.fixas_ferr_linha_titulo", ["L"]),
                fixa!("dash.atalhos.fixas_ferr_seta_titulo", ["A"]),
                fixa!("dash.atalhos.fixas_ferr_retangulo_titulo", ["R"]),
                fixa!("dash.atalhos.fixas_ferr_elipse_titulo", ["E"]),
                fixa!("dash.atalhos.fixas_ferr_marca_texto_titulo", ["H"]),
                fixa!("dash.atalhos.fixas_ferr_texto_titulo", ["T"]),
                fixa!(
                    "dash.atalhos.fixas_ferr_mosaico_titulo",
                    "dash.atalhos.fixas_ferr_mosaico_desc",
                    ["M"]
                ),
                fixa!(
                    "dash.atalhos.fixas_ferr_passos_titulo",
                    "dash.atalhos.fixas_ferr_passos_desc",
                    ["N"]
                ),
            ],
        },
        GrupoFixas {
            titulo: t!("dash.atalhos.fixas_grupo_captura").into_owned(),
            desc: Some(t!("dash.atalhos.fixas_grupo_captura_desc").into_owned()),
            itens: vec![
                fixa!(
                    "dash.atalhos.fixas_cap_copiar_titulo",
                    "dash.atalhos.fixas_cap_copiar_desc",
                    ["Enter", "Ctrl+C"]
                ),
                fixa!(
                    "dash.atalhos.fixas_cap_salvar_titulo",
                    "dash.atalhos.fixas_cap_salvar_desc",
                    ["Ctrl+S"]
                ),
                fixa!(
                    "dash.atalhos.fixas_cap_salvar_como_titulo",
                    "dash.atalhos.fixas_cap_salvar_como_desc",
                    ["Ctrl+Shift+S"]
                ),
                fixa!("dash.atalhos.fixas_cap_desfazer_titulo", ["Ctrl+Z"]),
                fixa!(
                    "dash.atalhos.fixas_cap_refazer_titulo",
                    ["Ctrl+Shift+Z", "Ctrl+Y"]
                ),
                fixa!(
                    "dash.atalhos.fixas_cap_espessura_titulo",
                    "dash.atalhos.fixas_cap_espessura_desc",
                    ["+", "−"]
                ),
                fixa!("dash.atalhos.fixas_cap_tudo_titulo", ["Ctrl+A"]),
                fixa!(
                    "dash.atalhos.fixas_cap_mover_titulo",
                    "dash.atalhos.fixas_cap_mover_desc",
                    ["←", "→", "↑", "↓"]
                ),
                fixa!(
                    "dash.atalhos.fixas_cap_tamanho_titulo",
                    "dash.atalhos.fixas_cap_tamanho_desc",
                    ["Shift+←", "Shift+→", "Shift+↑", "Shift+↓"]
                ),
                fixa!(
                    "dash.atalhos.fixas_cap_cancelar_titulo",
                    "dash.atalhos.fixas_cap_cancelar_desc",
                    [t!("dash.atalhos.fixas_botao_direito")]
                ),
                fixa!(
                    "dash.atalhos.fixas_cap_fechar_titulo",
                    "dash.atalhos.fixas_cap_fechar_desc",
                    ["Esc"]
                ),
            ],
        },
        GrupoFixas {
            titulo: t!("dash.atalhos.fixas_grupo_voz").into_owned(),
            desc: None,
            itens: vec![
                fixa!(
                    "dash.atalhos.fixas_voz_ocr_titulo",
                    "dash.atalhos.fixas_voz_ocr_desc",
                    ["Esc"]
                ),
                fixa!(
                    "dash.atalhos.fixas_voz_ditado_titulo",
                    "dash.atalhos.fixas_voz_ditado_desc",
                    ["Esc"]
                ),
            ],
        },
    ]
}

/// A subpágina "Teclas fixas" de Atalhos.
pub fn create_page() -> gtk::Widget {
    let mut pagina = Pagina::nova().com(&nota(&t!("dash.atalhos.fixas_pagina_desc")));
    for g in grupos_fixos() {
        let grupo_gtk = grupo(&g.titulo, g.desc.as_deref());
        for item in &g.itens {
            let teclas: Vec<gtk::Label> = item.teclas.iter().map(|k| tecla(k)).collect();
            let linha = linha_com_selos(&item.titulo, &item.desc, &teclas);
            // Os textos têm `>`, `&` e afins: nada de tratá-los como marcação.
            linha.set_use_markup(false);
            grupo_gtk.add(&linha);
        }
        pagina = pagina.com(&grupo_gtk);
    }
    pagina.construir()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::testes_i18n::com_idioma;
    use std::collections::HashSet;

    fn sem_traducao(texto: &str) -> bool {
        texto.contains("dash.atalhos")
    }

    #[test]
    fn toda_linha_tem_titulo_e_tecla_nos_dois_idiomas() {
        for idioma in ["pt", "en"] {
            com_idioma(idioma, || {
                let grupos = grupos_fixos();
                assert!(grupos.len() >= 8, "faltam grupos ({idioma})");
                for g in &grupos {
                    assert!(
                        !g.titulo.trim().is_empty() && !sem_traducao(&g.titulo),
                        "um grupo está sem título ({idioma}): {}",
                        g.titulo
                    );
                    if let Some(desc) = &g.desc {
                        assert!(
                            !desc.trim().is_empty() && !sem_traducao(desc),
                            "o grupo \"{}\" está sem descrição ({idioma})",
                            g.titulo
                        );
                    }
                    assert!(!g.itens.is_empty(), "o grupo \"{}\" está vazio", g.titulo);
                    for item in &g.itens {
                        assert!(
                            !item.titulo.trim().is_empty() && !sem_traducao(&item.titulo),
                            "linha sem título em \"{}\" ({idioma}): {}",
                            g.titulo,
                            item.titulo
                        );
                        assert!(
                            !sem_traducao(&item.desc),
                            "descrição sem tradução em \"{}\" ({idioma}): {}",
                            g.titulo,
                            item.desc
                        );
                        assert!(
                            !item.teclas.is_empty()
                                && item
                                    .teclas
                                    .iter()
                                    .all(|k| !k.trim().is_empty() && !sem_traducao(k)),
                            "linha \"{}\" sem tecla ({idioma})",
                            item.titulo
                        );
                    }
                }
            });
        }
    }

    #[test]
    fn os_textos_nao_precisam_de_escape_de_marcacao() {
        // `set_use_markup(false)` cobre as linhas, mas o grupo e a descrição do grupo ainda leem marcação.
        for idioma in ["pt", "en"] {
            com_idioma(idioma, || {
                for g in grupos_fixos() {
                    let textos = [Some(g.titulo.as_str()), g.desc.as_deref()];
                    for texto in textos.into_iter().flatten() {
                        assert!(
                            !texto.contains(['&', '<']),
                            "o texto \"{texto}\" tem & ou < ({idioma})"
                        );
                    }
                }
            });
        }
    }

    #[test]
    fn os_titulos_de_um_mesmo_grupo_nao_se_repetem() {
        for idioma in ["pt", "en"] {
            com_idioma(idioma, || {
                for g in grupos_fixos() {
                    let mut vistos = HashSet::new();
                    for item in &g.itens {
                        assert!(
                            vistos.insert(item.titulo.clone()),
                            "título repetido em \"{}\" ({idioma}): {}",
                            g.titulo,
                            item.titulo
                        );
                    }
                }
            });
        }
    }

    #[test]
    fn cada_ferramenta_da_captura_tem_uma_letra_so_dela() {
        // O idioma é global: sem fixá-lo, outro teste o trocaria entre montar os grupos e achar o das ferramentas.
        com_idioma("pt", || {
            let grupos = grupos_fixos();
            let titulo = t!("dash.atalhos.fixas_grupo_ferramentas");
            let ferramentas = grupos
                .iter()
                .find(|g| g.titulo == titulo)
                .expect("grupo das ferramentas");
            // A captura tem 10 ferramentas (`Ferramenta::TODAS`, em `clippit-captura`), cada uma com uma letra.
            assert_eq!(ferramentas.itens.len(), 10);
            let mut letras = HashSet::new();
            for item in &ferramentas.itens {
                assert_eq!(item.teclas.len(), 1, "uma tecla por ferramenta");
                let letra = &item.teclas[0];
                assert!(
                    letra.chars().count() == 1 && letra.chars().all(|c| c.is_ascii_uppercase()),
                    "a tecla \"{letra}\" não é uma letra"
                );
                assert!(letras.insert(letra.clone()), "a letra {letra} se repete");
            }
        });
    }
}

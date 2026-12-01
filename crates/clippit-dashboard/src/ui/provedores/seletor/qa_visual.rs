//! QA visual da janela Escolher modelo.

use super::janela::{construir, popular_fixture, Entrada};
use crate::ui::qa_visual::{bombear, salvar};
use crate::ui::style;
use adw::prelude::*;
use libadwaita as adw;
use serde_json::Value;
use std::rc::Rc;

const PROVEDORES: &str = include_str!("../../../../tests/fixtures/provedores.json");
const MODELOS: &str = include_str!("../../../../tests/fixtures/provedor_modelos.json");

fn nome_arquivo(prefixo: &str, sufixo: &str) -> String {
    format!("{prefixo}-escolher-modelo{sufixo}.png")
}

fn medida(nome: &str, padrao: i32) -> i32 {
    std::env::var(nome)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(padrao)
}

#[test]
#[ignore = "precisa de display (Broadway, X11 ou Wayland); veja ui/qa_visual.rs"]
fn qa_visual_seletor() {
    let pasta = std::env::var("CLIPPIT_QA_DIR").expect("defina CLIPPIT_QA_DIR");
    let idioma = std::env::var("CLIPPIT_QA_IDIOMA").unwrap_or_else(|_| "pt".into());
    let prefixo = match std::env::var("CLIPPIT_QA_ROTULO") {
        Ok(rotulo) if !rotulo.is_empty() => format!("{idioma}-{rotulo}"),
        _ => idioma.clone(),
    };
    std::fs::create_dir_all(&pasta).expect("criar a pasta de saída");

    adw::init().expect("libadwaita");
    clippit_core::set_language(&idioma);
    adw::StyleManager::default().set_color_scheme(adw::ColorScheme::ForceDark);
    style::install();

    let entrada = Entrada {
        parent: None,
        provedor: Some("openai".into()),
        tarefa: Some("chat".into()),
        ao_terminar: Rc::new(|_| {}),
    };
    let (janela, ctrl) = construir(entrada);
    janela.set_default_width(medida("CLIPPIT_QA_LARGURA", 1120));
    janela.set_default_height(medida("CLIPPIT_QA_ALTURA", 800));
    janela.present();

    let provedores: Value = serde_json::from_str(PROVEDORES).expect("fixture de provedores");
    let modelos: Value = serde_json::from_str(MODELOS).expect("fixture de modelos");
    let provedores_c = provedores.clone();
    let modelos_c = modelos.clone();
    popular_fixture(&ctrl, provedores_c, modelos_c);
    bombear(1200);

    let gravar = |sufixo: &str| {
        let arquivo = format!("{pasta}/{}", nome_arquivo(&prefixo, sufixo));
        let mut gravou = salvar(&janela, &arquivo);
        for _ in 0..4 {
            if gravou {
                break;
            }
            bombear(600);
            gravou = salvar(&janela, &arquivo);
        }
        assert!(gravou, "não desenhou {arquivo}");
    };

    gravar("");
    ctrl.lista.selecionar("openai/gpt-4o-mini");
    bombear(400);
    gravar("-detalhes");

    ctrl.barra.busca.set_text("xyz-inexistente");
    ctrl.refiltrar_qa();
    bombear(400);
    gravar("-vazio-filtro");

    let so_sugeridos = serde_json::json!({
        "modelos": modelos["modelos"].clone(),
        "apenas_sugeridos": true,
        "erro": "detalhe interno"
    });
    popular_fixture(&ctrl, provedores.clone(), so_sugeridos);
    bombear(400);
    gravar("-aviso");
}

//! QA visual da janela Escolher modelo.

use super::janela::{construir, popular_fixture, Entrada};
use crate::ui::qa_visual::{bombear, salvar};
use adw::prelude::*;
use libadwaita as adw;
use serde_json::Value;
use std::rc::Rc;

const PROVEDORES: &str = include_str!("../../../../tests/fixtures/provedores.json");
const MODELOS: &str = include_str!("../../../../tests/fixtures/provedor_modelos.json");

fn nome_arquivo(prefixo: &str, sufixo: &str) -> String {
    format!("{prefixo}-escolher-modelo{sufixo}.png")
}

/// Desenha a janela com dados falsos, um PNG por estado. Quem chama (o `qa_visual` do painel, que já iniciou o GTK, o
/// idioma e o tema nesta mesma thread) passa a pasta e o prefixo dos arquivos.
pub(crate) fn desenhar(pasta: &str, prefixo: &str, largura: i32, altura: i32) {
    let entrada = Entrada {
        parent: None,
        provedor: Some("openai".into()),
        tarefa: Some("chat".into()),
        ao_terminar: Rc::new(|_| {}),
    };
    let (janela, ctrl) = construir(entrada);
    janela.set_default_width(largura);
    janela.set_default_height(altura);
    janela.present();

    let provedores: Value = serde_json::from_str(PROVEDORES).expect("fixture de provedores");
    let modelos: Value = serde_json::from_str(MODELOS).expect("fixture de modelos");
    let provedores_c = provedores.clone();
    let modelos_c = modelos.clone();
    popular_fixture(&ctrl, provedores_c, modelos_c);
    bombear(1200);

    let gravar = |sufixo: &str| {
        let arquivo = format!("{pasta}/{}", nome_arquivo(prefixo, sufixo));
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
    janela.close();
    bombear(300);
}

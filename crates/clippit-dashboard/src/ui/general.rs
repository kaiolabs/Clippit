//! Geral: histórico, imagens (com OCR), idioma e limpar os dados.
//! Só aparece aqui o que o Clippit realmente usa.

use crate::ui::atalhos;
use crate::ui::kit::dialogos;
use crate::ui::kit::linhas::{
    grupo, linha_acao, linha_com_selos, linha_escolha, linha_info, linha_liga_conf,
    linha_liga_config, linha_link, linha_numero, Estilo,
};
use crate::ui::kit::selos;
use crate::ui::kit::{ajustes, nav, Destino, Pagina};
use adw::prelude::*;
use clippit_core::{set_language, Config, HistoryManager};
use gtk::prelude::*;
use libadwaita as adw;
use rust_i18n::t;

fn opcoes_idiomas_ocr() -> Vec<(String, String)> {
    vec![
        (
            "por+eng".into(),
            t!("dash.geral.ocr_idioma_por_eng").into_owned(),
        ),
        ("por".into(), t!("dash.geral.ocr_idioma_por").into_owned()),
        ("eng".into(), t!("dash.geral.ocr_idioma_eng").into_owned()),
    ]
}

fn linha_tamanho_imagem(valor_mb: u32) -> adw::ActionRow {
    let linha = linha_info(
        &t!("dash.geral.img_tamanho_titulo"),
        &t!("dash.geral.img_tamanho_desc"),
    );
    let rotulo = gtk::Label::new(None);
    rotulo.set_width_chars(6);
    rotulo.set_xalign(1.0);
    rotulo.add_css_class("dim-label");
    rotulo.set_text(&t!("dash.geral.img_tamanho_valor", n = valor_mb));
    let escala = gtk::Scale::with_range(gtk::Orientation::Horizontal, 1.0, 20.0, 1.0);
    escala.set_value(valor_mb as f64);
    escala.set_width_request(140);
    escala.set_draw_value(false);
    escala.set_valign(gtk::Align::Center);
    let rotulo_escala = rotulo.clone();
    escala.connect_value_changed(move |s| {
        let v = s.value() as u32;
        rotulo_escala.set_text(&t!("dash.geral.img_tamanho_valor", n = v));
        ajustes::salvar_config(|c| c.privacy.max_image_size_mb = v);
    });
    let caixa = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    caixa.set_valign(gtk::Align::Center);
    caixa.append(&escala);
    caixa.append(&rotulo);
    linha.add_suffix(&caixa);
    linha
}

fn db_historico() -> std::path::PathBuf {
    let mut db = dirs::data_local_dir().unwrap_or_else(|| std::path::PathBuf::from("."));
    db.push("clippit");
    db.push("history.db");
    db
}

pub fn create_page() -> gtk::Widget {
    let config = Config::load().unwrap_or_default();

    let historico = grupo(
        &t!("dash.geral.hist_titulo"),
        Some(&t!("dash.geral.hist_desc")),
    );
    historico.add(&linha_numero(
        &t!("dash.geral.itens_titulo"),
        &t!("dash.geral.itens_desc"),
        10.0,
        10000.0,
        50.0,
        config.general.max_history_items as f64,
        |v| ajustes::salvar_config(|c| c.general.max_history_items = v as usize),
    ));
    historico.add(&linha_liga_config(
        &t!("dash.geral.notificar_titulo"),
        &t!("dash.geral.notificar_desc"),
        config.ui.show_notifications,
        |c, v| c.ui.show_notifications = v,
    ));

    let imagens = grupo(
        &t!("dash.geral.img_titulo"),
        Some(&t!("dash.geral.img_desc")),
    );
    imagens.add(&linha_liga_config(
        &t!("dash.geral.img_guardar_titulo"),
        &t!("dash.geral.img_guardar_desc"),
        config.privacy.enable_image_capture,
        |c, v| c.privacy.enable_image_capture = v,
    ));
    imagens.add(&linha_tamanho_imagem(config.privacy.max_image_size_mb));
    imagens.add(&linha_liga_config(
        &t!("dash.geral.ocr_ler_titulo"),
        &t!("dash.geral.ocr_ler_desc"),
        config.features.enable_ocr,
        |c, v| c.features.enable_ocr = v,
    ));
    let opcoes_ocr_guarda = opcoes_idiomas_ocr();
    let opcoes_ocr: Vec<(&str, &str)> = opcoes_ocr_guarda
        .iter()
        .map(|(id, rot)| (id.as_str(), rot.as_str()))
        .collect();
    imagens.add(&linha_escolha(
        &t!("dash.geral.ocr_idiomas_titulo"),
        &t!("dash.geral.ocr_idiomas_desc"),
        &opcoes_ocr,
        &config.ocr.languages,
        |id| ajustes::salvar_config(|c| c.ocr.languages = id.to_string()),
    ));
    imagens.add(&linha_liga_conf(
        &t!("dash.geral.ocr_regiao_titulo"),
        &t!("dash.geral.ocr_regiao_desc"),
        "ocr_regiao",
        false,
    ));
    imagens.add(&linha_com_selos(
        &t!("dash.geral.ocr_regiao_tecla_titulo"),
        &t!("dash.geral.ocr_regiao_tecla_desc"),
        &[selos::tecla(&atalhos::pretty(&atalhos::current(
            "ocr_regiao",
        )))],
    ));
    imagens.add(&linha_link(
        &t!("dash.geral.ocr_regiao_link"),
        &t!("dash.nav.atalhos"),
        Destino::Atalhos,
    ));

    let idioma = grupo(
        &t!("dash.geral.idioma_titulo"),
        Some(&t!("dash.geral.idioma_desc")),
    );
    let rotulo_pt = t!("dash.geral.idioma_pt").into_owned();
    let rotulo_en = t!("dash.geral.idioma_en").into_owned();
    idioma.add(&linha_escolha(
        &t!("dash.geral.idioma_escolha_titulo"),
        &t!("dash.geral.idioma_escolha_desc"),
        &[("pt", rotulo_pt.as_str()), ("en", rotulo_en.as_str())],
        &config.ui.language,
        |novo| {
            let atual = Config::load()
                .map(|c| c.ui.language)
                .unwrap_or_else(|_| "pt".into());
            if atual == novo {
                return;
            }
            if ajustes::tentar_salvar_config(|c| c.ui.language = novo.to_string()) {
                set_language(novo);
                nav::recarregar();
            }
        },
    ));

    let dados = grupo(
        &t!("dash.geral.dados_titulo"),
        Some(&t!("dash.geral.dados_desc")),
    );
    dados.add(&linha_acao(
        &t!("dash.geral.apagar_historico_titulo"),
        &t!("dash.geral.apagar_historico_desc"),
        &t!("dash.geral.apagar_historico_botao"),
        Estilo::Perigo,
        |botao| {
            dialogos::confirmar(
                botao,
                &t!("dash.geral.apagar_historico_confirm_titulo"),
                &t!("dash.geral.apagar_historico_confirm_corpo"),
                &t!("dash.geral.apagar_historico_confirm_botao"),
                true,
                || match HistoryManager::new(db_historico(), 100).and_then(|h| h.clear()) {
                    Ok(_) => {
                        eprintln!("Histórico apagado");
                        clippit_core::privacy::apagar_vetores_historico();
                    }
                    Err(e) => eprintln!("Erro ao apagar histórico: {e}"),
                },
            );
        },
    ));

    Pagina::nova()
        .com(&historico)
        .com(&imagens)
        .com(&idioma)
        .com(&dados)
        .construir()
}

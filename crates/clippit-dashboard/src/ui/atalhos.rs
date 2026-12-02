//! Atalhos da extensão do GNOME: padrões, leitura/escrita no corretor.conf
//! (atalho_<id> = <Alt>space) e a janelinha que captura a combinação nova.
//! A extensão confere o arquivo a cada 2 s e troca o atalho na hora.

use super::conf;
use crate::ui::kit::ajustes;
use crate::ui::kit::linhas::{botao, linha_info, Estilo};
use crate::ui::kit::selos::tecla;
use adw::prelude::*;
use clippit_core::Config;
use gtk::prelude::*;
use libadwaita as adw;
use rust_i18n::t;

/// (id, padrão no formato do GTK)
pub const SHORTCUTS: &[(&str, &str)] = &[
    ("lancador", "<Alt>space"),
    ("ia", "<Alt>i"),
    ("acoes", "<Alt>a"),
    ("assistente", "<Alt>k"),
    ("modo_jogo", "<Control><Shift>e"),
    ("ocr_regiao", "<Control><Alt>r"),
    ("captura", "<Alt>p"),
    ("sugestoes", "<Alt>o"),
    ("aplicar", "<Alt>s"),
    ("ajuste", "<Alt>f"),
    ("emoji", "<Alt>e"),
    ("snippets", "<Alt>semicolon"),
    ("fila_modo", "<Alt>q"),
    ("fila_proximo", "<Alt>n"),
    ("ditado_global", "<Control><Alt>v"),
    ("ditar_ia", "desligado"),
    ("cofre", "desligado"),
];

/// Atalhos de dentro do lançador (só valem com ele aberto).
pub const INNER: &[(&str, &str)] = &[
    ("fechar", "Escape"),
    ("parar", "<Shift>Escape"),
    ("lado", "<Alt>c"),
    ("copiar", "<Control>Return"),
    ("voltar", "BackSpace"),
    ("ditado", "<Alt>v"),
    ("nova_conversa", "<Control>n"),
    ("conversas", "<Control>h"),
    ("transformar", "Tab"),
    ("fixar", "<Control>p"),
    ("categoria", "Tab"),
    ("apagar", "<Control>Delete"),
    ("ampliar", "<Control>space"),
    ("colar_texto", "<Control><Shift>t"),
    ("colar_html", "<Control><Shift>h"),
    ("cor_hex", "<Control>1"),
    ("cor_rgb", "<Control>2"),
    ("cor_hsl", "<Control>3"),
    ("copiar_caminhos", "<Control><Shift>c"),
    ("fila_adicionar", "<Control><Shift>q"),
    ("colecao_ant", "<Control>bracketleft"),
    ("colecao_prox", "<Control>bracketright"),
    ("fila_subir", "<Alt>Up"),
    ("fila_descer", "<Alt>Down"),
    ("fila_limpar", "<Control><Shift>Delete"),
    ("fila_colar_todos", "<Control><Shift>Return"),
    ("menu_acoes", "<Control>k"),
];

/// Atalhos globais agrupados na página principal.
pub const MAIN_GROUPS: &[(&str, &[&str])] = &[
    // O primeiro grupo tem de ser "abrir": a tela põe nele o atalho do histórico, que vem do config.toml.
    ("abrir", &["lancador", "ia", "emoji", "snippets", "cofre"]),
    (
        "escrever",
        &["acoes", "assistente", "ajuste", "sugestoes", "aplicar"],
    ),
    ("tela", &["captura", "ocr_regiao"]),
    (
        "fila_ditado",
        &["fila_modo", "fila_proximo", "ditado_global", "ditar_ia"],
    ),
    ("sistema", &["modo_jogo"]),
];

/// Atalhos de dentro do lançador, por grupo.
pub const INNER_GROUPS: &[(&str, &[&str])] = &[
    (
        "lancador",
        &["fechar", "voltar", "lado", "copiar", "menu_acoes"],
    ),
    ("chat", &["parar", "ditado", "nova_conversa", "conversas"]),
    (
        "historico",
        &[
            "transformar",
            "fixar",
            "apagar",
            "ampliar",
            "colar_texto",
            "colar_html",
            "cor_hex",
            "cor_rgb",
            "cor_hsl",
            "copiar_caminhos",
            "fila_adicionar",
            "colecao_ant",
            "colecao_prox",
        ],
    ),
    (
        "fila",
        &[
            "fila_subir",
            "fila_descer",
            "fila_limpar",
            "fila_colar_todos",
        ],
    ),
    ("emojis", &["categoria"]),
];

pub fn titulo_grupo(id: &str) -> String {
    match id {
        "abrir" => t!("dash.atalhos.grupo_abrir_titulo").into_owned(),
        "escrever" => t!("dash.atalhos.grupo_escrever_titulo").into_owned(),
        "tela" => t!("dash.atalhos.grupo_tela_titulo").into_owned(),
        "fila_ditado" => t!("dash.atalhos.grupo_fila_titulo").into_owned(),
        "sistema" => t!("dash.atalhos.grupo_sistema_titulo").into_owned(),
        "lancador" => t!("dash.atalhos.grupo_lancador_titulo").into_owned(),
        "chat" => t!("dash.atalhos.grupo_chat_titulo").into_owned(),
        "historico" => t!("dash.atalhos.grupo_historico_titulo").into_owned(),
        "fila" => t!("dash.atalhos.grupo_fila_inner_titulo").into_owned(),
        "emojis" => t!("dash.atalhos.grupo_emojis_titulo").into_owned(),
        _ => id.to_string(),
    }
}

pub fn titulo(id: &str) -> String {
    match id {
        "acoes" => t!("dash.atalhos.acoes_titulo").into_owned(),
        "ajuste" => t!("dash.atalhos.ajuste_titulo").into_owned(),
        "ampliar" => t!("dash.atalhos.ampliar_titulo").into_owned(),
        "apagar" => t!("dash.atalhos.apagar_titulo").into_owned(),
        "aplicar" => t!("dash.atalhos.aplicar_titulo").into_owned(),
        "assistente" => t!("dash.atalhos.assistente_titulo").into_owned(),
        "captura" => t!("dash.atalhos.tela_titulo").into_owned(),
        "categoria" => t!("dash.atalhos.categoria_titulo").into_owned(),
        "cofre" => t!("dash.atalhos.cofre_titulo").into_owned(),
        "colar_html" => t!("dash.atalhos.colar_html_titulo").into_owned(),
        "colar_texto" => t!("dash.atalhos.colar_texto_titulo").into_owned(),
        "colecao_ant" => t!("dash.atalhos.colecao_ant_titulo").into_owned(),
        "colecao_prox" => t!("dash.atalhos.colecao_prox_titulo").into_owned(),
        "conversas" => t!("dash.atalhos.conversas_titulo").into_owned(),
        "copiar" => t!("dash.atalhos.copiar_titulo").into_owned(),
        "copiar_caminhos" => t!("dash.atalhos.copiar_caminhos_titulo").into_owned(),
        "cor_hex" => t!("dash.atalhos.cor_hex_titulo").into_owned(),
        "cor_hsl" => t!("dash.atalhos.cor_hsl_titulo").into_owned(),
        "cor_rgb" => t!("dash.atalhos.cor_rgb_titulo").into_owned(),
        "ditado" => t!("dash.atalhos.ditado_titulo").into_owned(),
        "ditado_global" => t!("dash.atalhos.ditado_global_titulo").into_owned(),
        "ditar_ia" => t!("dash.atalhos.ditar_ia_titulo").into_owned(),
        "emoji" => t!("dash.atalhos.emoji_titulo").into_owned(),
        "fechar" => t!("dash.atalhos.fechar_titulo").into_owned(),
        "fila_adicionar" => t!("dash.atalhos.fila_adicionar_titulo").into_owned(),
        "fila_colar_todos" => t!("dash.atalhos.fila_colar_todos_titulo").into_owned(),
        "fila_descer" => t!("dash.atalhos.fila_descer_titulo").into_owned(),
        "fila_limpar" => t!("dash.atalhos.fila_limpar_titulo").into_owned(),
        "fila_modo" => t!("dash.atalhos.fila_modo_titulo").into_owned(),
        "fila_proximo" => t!("dash.atalhos.fila_proximo_titulo").into_owned(),
        "fila_subir" => t!("dash.atalhos.fila_subir_titulo").into_owned(),
        "fixar" => t!("dash.atalhos.fixar_titulo").into_owned(),
        "ia" => t!("dash.atalhos.ia_titulo").into_owned(),
        "lado" => t!("dash.atalhos.lado_titulo").into_owned(),
        "lancador" => t!("dash.atalhos.lancador_titulo").into_owned(),
        "menu_acoes" => t!("dash.atalhos.menu_acoes_titulo").into_owned(),
        "modo_jogo" => t!("dash.atalhos.modo_jogo_titulo").into_owned(),
        "nova_conversa" => t!("dash.atalhos.nova_conversa_titulo").into_owned(),
        "ocr_regiao" => t!("dash.atalhos.ocr_regiao_titulo").into_owned(),
        "parar" => t!("dash.atalhos.parar_titulo").into_owned(),
        "snippets" => t!("dash.atalhos.snippets_titulo").into_owned(),
        "sugestoes" => t!("dash.atalhos.sugestoes_titulo").into_owned(),
        "transformar" => t!("dash.atalhos.transformar_titulo").into_owned(),
        "voltar" => t!("dash.atalhos.voltar_titulo").into_owned(),
        _ => id.to_string(),
    }
}

pub fn descricao(id: &str) -> String {
    match id {
        "acoes" => t!("dash.atalhos.acoes_desc").into_owned(),
        "ajuste" => t!("dash.atalhos.ajuste_desc").into_owned(),
        "ampliar" => t!("dash.atalhos.ampliar_desc").into_owned(),
        "apagar" => t!("dash.atalhos.apagar_desc").into_owned(),
        "aplicar" => t!("dash.atalhos.aplicar_desc").into_owned(),
        "assistente" => t!("dash.atalhos.assistente_desc").into_owned(),
        "captura" => t!("dash.atalhos.tela_desc").into_owned(),
        "categoria" => t!("dash.atalhos.categoria_desc").into_owned(),
        "cofre" => t!("dash.atalhos.cofre_desc").into_owned(),
        "colar_html" => t!("dash.atalhos.colar_html_desc").into_owned(),
        "colar_texto" => t!("dash.atalhos.colar_texto_desc").into_owned(),
        "colecao_ant" => t!("dash.atalhos.colecao_ant_desc").into_owned(),
        "colecao_prox" => t!("dash.atalhos.colecao_prox_desc").into_owned(),
        "conversas" => t!("dash.atalhos.conversas_desc").into_owned(),
        "copiar" => t!("dash.atalhos.copiar_desc").into_owned(),
        "copiar_caminhos" => t!("dash.atalhos.copiar_caminhos_desc").into_owned(),
        "cor_hex" => t!("dash.atalhos.cor_hex_desc").into_owned(),
        "cor_hsl" => t!("dash.atalhos.cor_hsl_desc").into_owned(),
        "cor_rgb" => t!("dash.atalhos.cor_rgb_desc").into_owned(),
        "ditado" => t!("dash.atalhos.ditado_desc").into_owned(),
        "ditado_global" => t!("dash.atalhos.ditado_global_desc").into_owned(),
        "ditar_ia" => t!("dash.atalhos.ditar_ia_desc").into_owned(),
        "emoji" => t!("dash.atalhos.emoji_desc").into_owned(),
        "fechar" => t!("dash.atalhos.fechar_desc").into_owned(),
        "fila_adicionar" => t!("dash.atalhos.fila_adicionar_desc").into_owned(),
        "fila_colar_todos" => t!("dash.atalhos.fila_colar_todos_desc").into_owned(),
        "fila_descer" => t!("dash.atalhos.fila_descer_desc").into_owned(),
        "fila_limpar" => t!("dash.atalhos.fila_limpar_desc").into_owned(),
        "fila_modo" => t!("dash.atalhos.fila_modo_desc").into_owned(),
        "fila_proximo" => t!("dash.atalhos.fila_proximo_desc").into_owned(),
        "fila_subir" => t!("dash.atalhos.fila_subir_desc").into_owned(),
        "fixar" => t!("dash.atalhos.fixar_desc").into_owned(),
        "ia" => t!("dash.atalhos.ia_desc").into_owned(),
        "lado" => t!("dash.atalhos.lado_desc").into_owned(),
        "lancador" => t!("dash.atalhos.lancador_desc").into_owned(),
        "menu_acoes" => t!("dash.atalhos.menu_acoes_desc").into_owned(),
        "modo_jogo" => t!("dash.atalhos.modo_jogo_desc").into_owned(),
        "nova_conversa" => t!("dash.atalhos.nova_conversa_desc").into_owned(),
        "ocr_regiao" => t!("dash.atalhos.ocr_regiao_desc").into_owned(),
        "parar" => t!("dash.atalhos.parar_desc").into_owned(),
        "snippets" => t!("dash.atalhos.snippets_desc").into_owned(),
        "sugestoes" => t!("dash.atalhos.sugestoes_desc").into_owned(),
        "transformar" => t!("dash.atalhos.transformar_desc").into_owned(),
        "voltar" => t!("dash.atalhos.voltar_desc").into_owned(),
        _ => String::new(),
    }
}

pub fn atalho_de(id: &str) -> Option<&'static (&'static str, &'static str)> {
    all().find(|s| s.0 == id)
}

pub fn all() -> impl Iterator<Item = &'static (&'static str, &'static str)> {
    SHORTCUTS.iter().chain(INNER.iter())
}

/// Os ids de todos os atalhos que dá para trocar (é o que as outras telas usam para citar uma tecla).
pub fn ids() -> impl Iterator<Item = &'static str> {
    all().map(|s| s.0)
}

fn is_inner(id: &str) -> bool {
    INNER.iter().any(|s| s.0 == id)
}

pub fn default_of(id: &str) -> &'static str {
    all().find(|s| s.0 == id).map(|s| s.1).unwrap_or("")
}

/// Atalho atual (o do .conf ou o padrão).
pub fn current(id: &str) -> String {
    conf::get(&format!("atalho_{id}"))
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| default_of(id).to_string())
}

pub fn pretty_modificador(modifier: &str) -> String {
    match modifier.to_lowercase().as_str() {
        "alt" => "Alt".into(),
        "ctrl" | "control" => "Ctrl".into(),
        "super" | "meta" => "Super".into(),
        "shift" => "Shift".into(),
        other => other.to_string(),
    }
}

/// "<Control><Shift>e" → "Ctrl+Shift+E"; "desligado" → texto traduzido.
pub fn pretty(accel: &str) -> String {
    if accel == "desligado" {
        return t!("dash.atalhos.desligado").into_owned();
    }
    if let Some((key, mods)) = gtk::accelerator_parse(accel) {
        let mut parts = Vec::new();
        if mods.contains(gtk::gdk::ModifierType::CONTROL_MASK) {
            parts.push("Ctrl".to_string());
        }
        if mods.contains(gtk::gdk::ModifierType::SHIFT_MASK) {
            parts.push("Shift".into());
        }
        if mods.contains(gtk::gdk::ModifierType::ALT_MASK) {
            parts.push("Alt".into());
        }
        if mods.contains(gtk::gdk::ModifierType::SUPER_MASK) {
            parts.push("Super".into());
        }
        let name = key.name().map(|n| n.to_string()).unwrap_or_default();
        let shown = match name.as_str() {
            "space" => t!("dash.atalhos.espaco").into_owned(),
            "Return" => "Enter".into(),
            "Escape" => "Esc".into(),
            "BackSpace" => "Backspace".into(),
            "semicolon" => ";".into(),
            "colon" => ":".into(),
            "period" => ".".into(),
            "comma" => ",".into(),
            "bracketleft" => "[".into(),
            "bracketright" => "]".into(),
            "Delete" => "Del".into(),
            n if n.chars().count() == 1 => n.to_uppercase(),
            n => n.to_string(),
        };
        parts.push(shown);
        return parts.join("+");
    }
    accel.to_string()
}

/// Janela que espera você apertar a combinação. on_done recebe o accel novo
/// (já salvo) para atualizar a tela.
pub fn capture(parent: Option<&gtk::Window>, id: &'static str, on_done: impl Fn(String) + 'static) {
    let titulo_janela = titulo(id);
    let win = adw::Window::builder()
        .modal(true)
        .default_width(420)
        .resizable(false)
        .title(&*titulo_janela)
        .build();
    if let Some(p) = parent {
        win.set_transient_for(Some(p));
    }
    win.add_css_class("clippit-dashboard");
    let body = gtk::Box::new(gtk::Orientation::Vertical, 14);
    body.set_margin_top(22);
    body.set_margin_bottom(18);
    body.set_margin_start(22);
    body.set_margin_end(22);
    let head = gtk::Label::new(Some(&titulo_janela));
    head.add_css_class("heading");
    head.set_xalign(0.0);
    let inner = is_inner(id);
    let texto_hint = if inner {
        if id == "copiar" {
            t!("dash.atalhos.captura_hint_copiar")
        } else {
            t!("dash.atalhos.captura_hint_inner")
        }
    } else {
        t!("dash.atalhos.captura_hint_conf")
    };
    let hint = gtk::Label::new(Some(&texto_hint));
    hint.add_css_class("dim-label");
    hint.set_xalign(0.0);
    hint.set_wrap(true);
    let shown = gtk::Label::new(Some(&pretty(&current(id))));
    shown.add_css_class("clip-key");
    shown.add_css_class("clip-key-big");
    let warn = gtk::Label::new(None);
    warn.add_css_class("clip-warn");
    warn.set_xalign(0.0);
    warn.set_wrap(true);
    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    buttons.set_halign(gtk::Align::End);
    let cancel = gtk::Button::with_label(&t!("dash.atalhos.captura_cancelar"));
    cancel.add_css_class("clip-btn");
    let off = gtk::Button::with_label(&t!("dash.atalhos.captura_desligar"));
    off.add_css_class("clip-btn");
    let reset = gtk::Button::with_label(&t!("dash.atalhos.captura_padrao"));
    reset.add_css_class("clip-btn");
    let save = gtk::Button::with_label(&t!("dash.atalhos.captura_salvar"));
    save.add_css_class("clip-primary");
    save.set_sensitive(false);
    buttons.append(&cancel);
    buttons.append(&off);
    buttons.append(&reset);
    buttons.append(&save);
    body.append(&head);
    body.append(&hint);
    body.append(&shown);
    body.append(&warn);
    body.append(&buttons);
    win.set_content(Some(&body));

    let chosen = std::rc::Rc::new(std::cell::RefCell::new(String::new()));
    let on_done = std::rc::Rc::new(on_done);
    let finish = {
        let win = win.clone();
        let on_done = on_done.clone();
        move |accel: String| {
            let chave = format!("atalho_{id}");
            if ajustes::tentar_salvar_conf_varios(&[(chave.as_str(), accel.as_str())]) {
                on_done(accel);
            }
            win.close();
        }
    };

    let keys = gtk::EventControllerKey::new();
    keys.set_propagation_phase(gtk::PropagationPhase::Capture);
    {
        let (shown, warn, save, chosen, win) = (
            shown.clone(),
            warn.clone(),
            save.clone(),
            chosen.clone(),
            win.clone(),
        );
        keys.connect_key_pressed(move |_, key, _code, state| {
            use gtk::gdk::Key;
            // Nos de dentro do lançador o Esc pode ser o atalho; o cancelar é o botão.
            if key == Key::Escape && state.is_empty() && !inner {
                win.close();
                return gtk::glib::Propagation::Stop;
            }
            let mods = state
                & (gtk::gdk::ModifierType::CONTROL_MASK
                    | gtk::gdk::ModifierType::SHIFT_MASK
                    | gtk::gdk::ModifierType::ALT_MASK
                    | gtk::gdk::ModifierType::SUPER_MASK);
            let only_mod = matches!(
                key,
                Key::Control_L
                    | Key::Control_R
                    | Key::Shift_L
                    | Key::Shift_R
                    | Key::Alt_L
                    | Key::Alt_R
                    | Key::Super_L
                    | Key::Super_R
                    | Key::Meta_L
                    | Key::Meta_R
                    | Key::ISO_Level3_Shift
            );
            if only_mod {
                return gtk::glib::Propagation::Stop;
            }
            let fkey = key.name().is_some_and(|n| {
                n.len() <= 3 && n.starts_with('F') && n[1..].parse::<u8>().is_ok()
            });
            // Dentro do lançador, teclas que não escrevem nada (Tab, Esc, Del, setas) valem sozinhas.
            let silent = key.to_unicode().is_none_or(|c| c.is_control());
            if mods.is_empty() && !fkey && !(inner && silent) {
                let aviso = if inner {
                    t!("dash.atalhos.captura_warn_inner")
                } else {
                    t!("dash.atalhos.captura_warn_conf")
                };
                warn.set_text(&aviso);
                return gtk::glib::Propagation::Stop;
            }
            if id == "copiar" && !matches!(key, Key::Return | Key::KP_Enter | Key::ISO_Enter) {
                warn.set_text(&t!("dash.atalhos.captura_warn_copiar_enter"));
                return gtk::glib::Propagation::Stop;
            }
            if id == "copiar" && mods.is_empty() {
                warn.set_text(&t!("dash.atalhos.captura_warn_copiar_solo"));
                return gtk::glib::Propagation::Stop;
            }
            // Shift+Tab chega como outra tecla; guardamos como Tab.
            let key = if key == Key::ISO_Left_Tab {
                Key::Tab
            } else {
                key
            };
            let accel = gtk::accelerator_name(key.to_lower(), mods).to_string();
            shown.set_text(&pretty(&accel));
            let clash = all().find(|s| s.0 != id && current(s.0) == accel);
            warn.set_text(&match clash {
                Some(c) => t!("dash.atalhos.captura_warn_clash", nome = titulo(c.0)).into_owned(),
                None if accel == "<Alt>c" && id != "lado" => {
                    t!("dash.atalhos.captura_warn_alt_c_historico").into_owned()
                }
                None => String::new(),
            });
            *chosen.borrow_mut() = accel;
            save.set_sensitive(true);
            gtk::glib::Propagation::Stop
        });
    }
    win.add_controller(keys);
    {
        let finish = finish.clone();
        save.connect_clicked(move |_| {
            let a = chosen.borrow().clone();
            if !a.is_empty() {
                finish(a);
            }
        });
    }
    {
        let finish = finish.clone();
        reset.connect_clicked(move |_| finish(default_of(id).to_string()));
    }
    off.connect_clicked(move |_| finish("desligado".to_string()));
    {
        let win = win.clone();
        cancel.connect_clicked(move |_| win.close());
    }
    win.present();
}

fn converter_gnome(modificador: &str, tecla: &str) -> String {
    let mut partes = Vec::new();
    for pedaco in modificador.split('+') {
        match pedaco.trim().to_lowercase().as_str() {
            "ctrl" | "control" => partes.push("Primary"),
            "super" | "meta" | "win" => partes.push("Super"),
            "alt" => partes.push("Alt"),
            "shift" => partes.push("Shift"),
            "none" | "" => {}
            _ => {}
        }
    }
    let tecla_maius = tecla.to_uppercase();
    let tecla_gnome = if let Some(num) = tecla.strip_prefix("kp_") {
        format!("KP_{num}")
    } else {
        tecla_maius
    };
    if partes.is_empty() {
        tecla_gnome
    } else {
        format!("<{}>{}", partes.join("><"), tecla_gnome)
    }
}

/// Captura o atalho do histórico (config.toml) com a mesma janela visual dos atalhos da extensão.
pub fn capturar_historico(parent: Option<&gtk::Window>, on_done: impl Fn(String) + 'static) {
    let config = Config::load().unwrap_or_default();
    let titulo_janela = t!("dash.atalhos.historico_titulo");
    let atual = format!(
        "{}+{}",
        config.hotkeys.show_history_modifier, config.hotkeys.show_history_key
    );
    let mostrar_inicial = format!(
        "{}+{}",
        pretty_modificador(&config.hotkeys.show_history_modifier),
        config.hotkeys.show_history_key.to_uppercase()
    );
    let win = adw::Window::builder()
        .modal(true)
        .default_width(420)
        .resizable(false)
        .title(&*titulo_janela)
        .build();
    if let Some(p) = parent {
        win.set_transient_for(Some(p));
    }
    win.add_css_class("clippit-dashboard");
    let body = gtk::Box::new(gtk::Orientation::Vertical, 14);
    body.set_margin_top(22);
    body.set_margin_bottom(18);
    body.set_margin_start(22);
    body.set_margin_end(22);
    let head = gtk::Label::new(Some(&titulo_janela));
    head.add_css_class("heading");
    head.set_xalign(0.0);
    let hint = gtk::Label::new(Some(&t!("dash.atalhos.captura_hint_conf")));
    hint.add_css_class("dim-label");
    hint.set_xalign(0.0);
    hint.set_wrap(true);
    let shown = gtk::Label::new(Some(&mostrar_inicial));
    shown.add_css_class("clip-key");
    shown.add_css_class("clip-key-big");
    let warn = gtk::Label::new(None);
    warn.add_css_class("clip-warn");
    warn.set_xalign(0.0);
    warn.set_wrap(true);
    let cancel = gtk::Button::with_label(&t!("dash.atalhos.captura_cancelar"));
    cancel.add_css_class("clip-btn");
    let save = gtk::Button::with_label(&t!("dash.atalhos.captura_salvar"));
    save.add_css_class("clip-primary");
    save.set_sensitive(false);
    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    buttons.set_halign(gtk::Align::End);
    buttons.append(&cancel);
    buttons.append(&save);
    body.append(&head);
    body.append(&hint);
    body.append(&shown);
    body.append(&warn);
    body.append(&buttons);
    win.set_content(Some(&body));

    let capturado = std::rc::Rc::new(std::cell::RefCell::new((String::new(), String::new())));
    let on_done = std::rc::Rc::new(on_done);
    let finish = {
        let win = win.clone();
        let on_done = on_done.clone();
        let shown = shown.clone();
        move |modificador: String, tecla: String| {
            if ajustes::tentar_salvar_config(|c| {
                c.hotkeys.show_history_modifier = modificador.clone();
                c.hotkeys.show_history_key = tecla.clone();
            }) {
                let gnome = converter_gnome(&modificador, &tecla);
                let conf_accel = gnome.replace("<Primary>", "<Control>");
                ajustes::salvar_conf_varios(&[("atalho_historico", &conf_accel)]);
                let texto = format!(
                    "{}+{}",
                    pretty_modificador(&modificador),
                    tecla.to_uppercase()
                );
                shown.set_text(&texto);
                on_done(texto);
                let _ = std::process::Command::new("gsettings")
                    .args([
                        "set",
                        "org.gnome.settings-daemon.plugins.media-keys.custom-keybinding:/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/clippit/",
                        "binding",
                        &gnome,
                    ])
                    .output();
            }
            win.close();
        }
    };

    let keys = gtk::EventControllerKey::new();
    keys.set_propagation_phase(gtk::PropagationPhase::Capture);
    {
        let (shown, warn, save, capturado, win, atual) = (
            shown.clone(),
            warn.clone(),
            save.clone(),
            capturado.clone(),
            win.clone(),
            atual,
        );
        keys.connect_key_pressed(move |_, keyval, _, modifier| {
            use gtk::gdk::Key;
            if keyval == Key::Escape && modifier.is_empty() {
                win.close();
                return gtk::glib::Propagation::Stop;
            }
            let mut modificador = String::new();
            if modifier.contains(gtk::gdk::ModifierType::CONTROL_MASK) {
                modificador.push_str("ctrl");
            }
            if modifier.contains(gtk::gdk::ModifierType::ALT_MASK) {
                if !modificador.is_empty() {
                    modificador.push('+');
                }
                modificador.push_str("alt");
            }
            if modifier.contains(gtk::gdk::ModifierType::SHIFT_MASK) {
                if !modificador.is_empty() {
                    modificador.push('+');
                }
                modificador.push_str("shift");
            }
            if modifier.contains(gtk::gdk::ModifierType::SUPER_MASK) {
                if !modificador.is_empty() {
                    modificador.push('+');
                }
                modificador.push_str("super");
            }
            let Some(nome) = keyval.name() else {
                return gtk::glib::Propagation::Stop;
            };
            let tecla = nome.to_lowercase();
            if tecla.contains("control")
                || tecla.contains("alt")
                || tecla.contains("shift")
                || tecla.contains("super")
                || tecla.contains("meta")
            {
                return gtk::glib::Propagation::Proceed;
            }
            let limpa = tecla.replace("_l", "").replace("_r", "");
            if modificador.is_empty() {
                warn.set_text(&t!("dash.atalhos.captura_warn_conf"));
                return gtk::glib::Propagation::Stop;
            }
            let texto = format!(
                "{}+{}",
                pretty_modificador(&modificador),
                limpa.to_uppercase()
            );
            shown.set_text(&texto);
            *capturado.borrow_mut() = (modificador.clone(), limpa.clone());
            save.set_sensitive(true);
            let _ = atual;
            warn.set_text("");
            gtk::glib::Propagation::Stop
        });
    }
    win.add_controller(keys);
    {
        let finish = finish.clone();
        let capturado = capturado.clone();
        save.connect_clicked(move |_| {
            let (m, t) = capturado.borrow().clone();
            if !m.is_empty() && !t.is_empty() {
                finish(m, t);
            }
        });
    }
    let win_c = win.clone();
    cancel.connect_clicked(move |_| win_c.close());
    win.present();
}

/// Linha de atalho com o botão Trocar (para a tela Atalhos).
pub fn editable_row(id: &'static str) -> adw::ActionRow {
    let row = linha_info(&titulo(id), &descricao(id));
    let key = tecla(&pretty(&current(id)));
    let btn = botao(&t!("dash.atalhos.trocar"), Estilo::Normal);
    let k = key.clone();
    btn.connect_clicked(move |b| {
        let k = k.clone();
        capture(
            b.root().and_downcast_ref::<gtk::Window>(),
            id,
            move |accel| k.set_text(&pretty(&accel)),
        );
    });
    let bx = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    bx.append(&key);
    bx.append(&btn);
    row.add_suffix(&bx);
    row
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn todo_atalho_interno_aparece_em_um_grupo() {
        for (id, ..) in INNER {
            let n = INNER_GROUPS
                .iter()
                .filter(|(_, ids)| ids.contains(id))
                .count();
            assert_eq!(
                n, 1,
                "o atalho \"{id}\" precisa estar em exatamente um grupo de INNER_GROUPS (está em {n})"
            );
        }
    }

    #[test]
    fn grupos_so_citam_atalhos_que_existem() {
        for (grupo_id, ids) in INNER_GROUPS {
            for id in *ids {
                assert!(
                    INNER.iter().any(|s| s.0 == *id),
                    "o grupo \"{grupo_id}\" cita \"{id}\", que não está em INNER"
                );
            }
        }
    }

    #[test]
    fn todo_atalho_global_aparece_em_um_grupo() {
        // Um atalho fora dos grupos existe, mas nunca aparece na página: ninguém o troca nem sabe dele.
        for (id, ..) in SHORTCUTS {
            let n = MAIN_GROUPS
                .iter()
                .filter(|(_, ids)| ids.contains(id))
                .count();
            assert_eq!(
                n, 1,
                "o atalho \"{id}\" precisa estar em exatamente um grupo de MAIN_GROUPS (está em {n})"
            );
        }
    }

    #[test]
    fn grupos_globais_so_citam_atalhos_que_existem() {
        // `grupo_ids` ignora um id desconhecido sem avisar: o erro de digitação sumiria com a linha.
        for (grupo_id, ids) in MAIN_GROUPS {
            for id in *ids {
                assert!(
                    SHORTCUTS.iter().any(|s| s.0 == *id),
                    "o grupo \"{grupo_id}\" cita \"{id}\", que não está em SHORTCUTS"
                );
            }
        }
    }

    #[test]
    fn o_primeiro_grupo_global_e_o_que_abre_o_historico() {
        // `hotkeys::create_page` põe a linha do histórico (que vem do config.toml) no primeiro grupo.
        assert_eq!(MAIN_GROUPS[0].0, "abrir");
    }

    #[test]
    fn todo_grupo_e_todo_atalho_tem_titulo_e_descricao_nos_dois_idiomas() {
        use crate::ui::testes_i18n::com_idioma;
        for idioma in ["pt", "en"] {
            com_idioma(idioma, || {
                for (grupo_id, _) in MAIN_GROUPS.iter().chain(INNER_GROUPS.iter()) {
                    let titulo = titulo_grupo(grupo_id);
                    assert!(
                        titulo != *grupo_id && !titulo.contains("dash.atalhos"),
                        "o grupo \"{grupo_id}\" está sem título ({idioma})"
                    );
                }
                for id in ids() {
                    let (t, d) = (titulo(id), descricao(id));
                    assert!(
                        t != id && !t.contains("dash.atalhos"),
                        "o atalho \"{id}\" está sem título ({idioma})"
                    );
                    assert!(
                        !d.trim().is_empty() && !d.contains("dash.atalhos"),
                        "o atalho \"{id}\" está sem descrição ({idioma})"
                    );
                }
            });
        }
    }

    #[test]
    fn a_captura_de_tela_abre_com_alt_p_como_na_extensao() {
        assert_eq!(default_of("captura"), "<Alt>p");
        assert!(atalho_de("captura").is_some());
    }

    #[test]
    fn ids_de_atalho_nao_se_repetem() {
        let mut vistos = std::collections::HashSet::new();
        for (id, ..) in all() {
            assert!(
                vistos.insert(*id),
                "o id de atalho \"{id}\" aparece duas vezes"
            );
        }
    }

    #[test]
    fn padroes_sao_aceleradores_validos() {
        // Os padrões são lidos pela extensão como accelerator do GTK; um erro de digitação
        // aqui deixaria o atalho morto sem aviso. Só confere o formato (sem iniciar o GTK).
        for (id, def) in all() {
            assert!(!def.is_empty(), "o atalho \"{id}\" está sem padrão");
            let abre = def.matches('<').count();
            let fecha = def.matches('>').count();
            assert_eq!(
                abre, fecha,
                "o padrão \"{def}\" de \"{id}\" tem <> desbalanceado"
            );
            let tecla = def.rsplit('>').next().unwrap_or("");
            assert!(
                !tecla.is_empty(),
                "o padrão \"{def}\" de \"{id}\" não tem tecla"
            );
        }
    }
}

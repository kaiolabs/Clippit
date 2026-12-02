//! Visual do painel no mesmo padrão do popup novo do Clippit:
//! mesmos tokens do lançador (vidro escuro, cantos 4–8 px, Inter, azul #4c9dff só em ação).

use adw::prelude::*;
use gtk::gdk;
use gtk::prelude::*;
use libadwaita as adw;

const CSS: &str = r#"
/* Tokens (iguais aos T/C do core.js da extensão). */
@define-color clip_bg #1c1c20;
@define-color clip_raised #26262b;
@define-color clip_text #f2f2f2;
@define-color clip_muted #9a9aa0;
@define-color clip_faint #6e6e74;
@define-color clip_accent #4c9dff;
@define-color clip_accent_hover #6aafff;
@define-color clip_danger #ff6b6b;

@define-color window_bg_color @clip_bg;
@define-color window_fg_color @clip_text;
@define-color view_bg_color @clip_bg;
@define-color view_fg_color @clip_text;
@define-color headerbar_bg_color @clip_bg;
@define-color headerbar_fg_color @clip_text;
@define-color headerbar_border_color transparent;
@define-color headerbar_shade_color transparent;
@define-color card_bg_color alpha(white, 0.04);
@define-color card_fg_color @clip_text;
@define-color popover_bg_color @clip_raised;
@define-color popover_fg_color @clip_text;
@define-color dialog_bg_color @clip_raised;
@define-color dialog_fg_color @clip_text;
@define-color accent_bg_color @clip_accent;
@define-color accent_color @clip_accent;
@define-color accent_fg_color #ffffff;
@define-color destructive_bg_color @clip_danger;
@define-color destructive_color @clip_danger;
@define-color sidebar_bg_color #17171b;
@define-color sidebar_fg_color @clip_text;
@define-color sidebar_backdrop_color #17171b;
@define-color sidebar_shade_color transparent;
@define-color sidebar_border_color alpha(white, 0.06);

window.clippit-dashboard {
    background-color: @clip_bg; background-image: none;
    color: @clip_text;
    font-family: Inter, Cantarell, sans-serif;
    font-size: 10pt;
}

/* Barra de título: sem linha embaixo. */
window.clippit-dashboard headerbar {
    background-color: @clip_bg; background-image: none;
    box-shadow: none;
    border: none;
    min-height: 44px;
}
window.clippit-dashboard headerbar .title { font-weight: 600; font-size: 10pt; }
window.clippit-dashboard headerbar .subtitle { color: @clip_faint; font-size: 8pt; }
window.clippit-dashboard headerbar windowcontrols button {
    min-width: 22px; min-height: 22px; padding: 0; margin: 0 2px;
    background-color: alpha(white, 0.06); background-image: none; color: @clip_muted; border-radius: 6px;
}
window.clippit-dashboard headerbar windowcontrols button:hover { background-color: alpha(white, 0.12); background-image: none; color: @clip_text; }

/* Menu lateral: seleção discreta, como as linhas do lançador. */
list.clip-sidebar {
    background-color: transparent; background-image: none;
    padding: 6px 10px;
}
list.clip-sidebar > row {
    border-radius: 8px;
    margin-bottom: 2px;
    color: @clip_muted;
    outline: none;
    min-height: 0;
}
list.clip-sidebar > row image { color: @clip_faint; -gtk-icon-size: 16px; }
list.clip-sidebar > row:hover { background-color: alpha(white, 0.04); background-image: none; }
list.clip-sidebar > row:selected {
    background-color: alpha(white, 0.08); background-image: none;
    color: @clip_text;
    font-weight: 600;
}
list.clip-sidebar > row:selected image { color: @clip_text; }


/* Páginas: título da seção pequeno e apagado, cartão translúcido. */
window.clippit-dashboard preferencespage > scrolledwindow > viewport > clamp > box {
    margin: 8px 28px 24px 28px;
}
window.clippit-dashboard preferencesgroup > box > box.header {
    margin-bottom: 6px;
}
window.clippit-dashboard preferencesgroup > box > box.header .title,
window.clippit-dashboard preferencesgroup .heading {
    color: @clip_text;
    font-size: 10pt;
    font-weight: 700;
}
window.clippit-dashboard preferencesgroup > box > box.header .description,
window.clippit-dashboard .dim-label {
    color: @clip_muted;
    font-size: 9pt;
    opacity: 1;
}
/* A descrição comprida de um grupo não encosta no botão do cabeçalho ("Nova regra…"). */
window.clippit-dashboard preferencesgroup > box > box.header .description { margin-right: 20px; }
window.clippit-dashboard list.boxed-list {
    background-color: alpha(white, 0.04); background-image: none;
    border: none;
    border-radius: 8px;
    box-shadow: none;
}
window.clippit-dashboard list.boxed-list > row,
window.clippit-dashboard list.boxed-list > row:not(:last-child) {
    background-color: transparent; background-image: none;
    border: none;
    box-shadow: none;
    border-radius: 8px;
    min-height: 48px;
}
window.clippit-dashboard list.boxed-list > row.activatable:hover { background-color: alpha(white, 0.04); background-image: none; }
window.clippit-dashboard list > separator { background: none; min-height: 0; }
window.clippit-dashboard row .title { color: @clip_text; font-size: 10pt; font-weight: 500; }
window.clippit-dashboard row .subtitle { color: @clip_muted; font-size: 9pt; opacity: 1; }
window.clippit-dashboard row .prefixes image,
window.clippit-dashboard row > box > image { color: @clip_muted; }

/* Controles */
window.clippit-dashboard switch {
    background-color: alpha(white, 0.12); background-image: none;
    border: none;
    box-shadow: none;
}
window.clippit-dashboard switch:checked { background-color: @clip_accent; background-image: none; }
window.clippit-dashboard switch > slider { background-color: #ffffff; background-image: none; box-shadow: none; border: none; }

window.clippit-dashboard spinbutton,
window.clippit-dashboard entry,
window.clippit-dashboard dropdown > button,
window.clippit-dashboard row.combo .combo {
    background-color: alpha(white, 0.06); background-image: none;
    border: 1px solid transparent;
    border-radius: 6px;
    color: @clip_text;
    box-shadow: none;
    outline: none;
}
window.clippit-dashboard entry:focus-within,
window.clippit-dashboard spinbutton:focus-within {
    border-color: alpha(@clip_accent, 0.7);
    box-shadow: none;
    outline: none;
}
window.clippit-dashboard spinbutton > button {
    background: none;
    border: none;
    box-shadow: none;
    color: @clip_muted;
    min-width: 26px;
}
window.clippit-dashboard spinbutton > button:hover { color: @clip_text; background-color: alpha(white, 0.06); background-image: none; }
/* AdwSpinRow: o campo ocupa o fim da linha inteiro; sem fundo próprio, o número e os botões ficam sobre o fundo da linha. */
window.clippit-dashboard row.spin spinbutton {
    background: none; background-image: none; border: none; border-radius: 0; box-shadow: none; outline: none;
}

window.clippit-dashboard scale trough { background-color: alpha(white, 0.10); background-image: none; min-height: 4px; border-radius: 4px; }
window.clippit-dashboard scale highlight { background-color: @clip_accent; background-image: none; border-radius: 4px; }
window.clippit-dashboard scale slider {
    background-color: #ffffff; background-image: none; min-width: 14px; min-height: 14px; margin: -6px;
    border: none; box-shadow: 0 1px 3px alpha(black, 0.4);
}

/* Botões: os mesmos quatro do lançador. */
window.clippit-dashboard button { border-radius: 6px; font-size: 9pt; }
window.clippit-dashboard button.clip-btn {
    background-color: alpha(white, 0.08); background-image: none;
    color: @clip_text;
    border: none;
    padding: 4px 12px;
    box-shadow: none;
}
window.clippit-dashboard button.clip-btn:hover { background-color: alpha(white, 0.14); background-image: none; }
window.clippit-dashboard button.clip-primary {
    background-color: @clip_accent; background-image: none;
    color: #ffffff;
    border: none;
    font-weight: 600;
    padding: 4px 12px;
    box-shadow: none;
}
window.clippit-dashboard button.clip-primary:hover { background-color: @clip_accent_hover; background-image: none; }
window.clippit-dashboard button.clip-danger,
window.clippit-dashboard button.destructive-action {
    background-color: alpha(@clip_danger, 0.12); background-image: none;
    color: @clip_danger;
    border: none;
    font-weight: 600;
    padding: 4px 12px;
    box-shadow: none;
}
window.clippit-dashboard button.clip-danger:hover,
window.clippit-dashboard button.destructive-action:hover { background-color: alpha(@clip_danger, 0.20); background-image: none; }
/* Opções do menu "⋯" de uma linha (kit::linhas::menu_da_linha). */
popover button.clip-menu-item { padding: 6px 14px; border-radius: 6px; font-size: 9pt; min-height: 0; }
popover button.clip-menu-item.perigo { color: @clip_danger; }
window.clippit-dashboard button.clip-icon {
    min-width: 28px;
    min-height: 28px;
    padding: 0;
    background: alpha(white, 0.06);
    color: @clip_muted;
    border: none;
    box-shadow: none;
}
window.clippit-dashboard button.clip-icon:hover {
    background-color: alpha(white, 0.12); background-image: none;
    color: @clip_text;
}

/* Tecla: igual ao keycap do lançador. */
label.clip-key {
    font-size: 8pt;
    font-weight: 600;
    color: @clip_muted;
    padding: 1px 6px;
    border-radius: 4px;
    background-color: alpha(white, 0.08); background-image: none;
    border: none;
}

/* Status (ligado/desligado) */
label.clip-pill {
    font-size: 8pt;
    font-weight: 600;
    padding: 1px 8px;
    border-radius: 4px;
}
label.clip-pill.on { color: #4ade80; background-color: alpha(#4ade80, 0.12); background-image: none; }
label.clip-pill.off { color: @clip_muted; background-color: alpha(white, 0.06); background-image: none; }
label.clip-pill.warn { color: #f5b14c; background-color: alpha(#f5b14c, 0.12); background-image: none; }

popover > contents {
    background-color: @clip_raised; background-image: none;
    border: 1px solid alpha(white, 0.10);
    border-radius: 8px;
    box-shadow: 0 12px 32px alpha(black, 0.5);
}
popover modelbutton, popover row { border-radius: 6px; }

/* Caixa de confirmação (Apagar…) */
window.messagedialog, dialog-host > dialog.alert sheet {
    background-color: @clip_raised; background-image: none;
    border-radius: 12px;
}
window.messagedialog .response-area > button {
    background-color: alpha(white, 0.06); background-image: none;
    border: none;
    border-radius: 6px;
    margin: 6px;
}
window.messagedialog .response-area > button.destructive { color: @clip_danger; background-color: alpha(@clip_danger, 0.12); background-image: none; }
window.messagedialog .response-area { border: none; }
window.messagedialog separator { background: none; min-height: 0; min-width: 0; }
/* Funcionalidades: busca, passos numerados e linhas que abrem */
window.clippit-dashboard entry.clip-search, window.clippit-dashboard searchbar entry, window.clippit-dashboard .clip-search {
    min-height: 36px; font-size: 10pt; background-color: alpha(white, 0.06); background-image: none;
    border-radius: 8px; border: 1px solid transparent;
}
label.clip-step {
    font-size: 8pt; font-weight: 600; color: @clip_muted; background-color: alpha(white, 0.08); background-image: none;
    border-radius: 4px; min-width: 18px; padding: 1px 0; margin-top: 1px;
}
label.clip-step-text { font-size: 9pt; color: #c8c8cc; }
window.clippit-dashboard row.expander list.nested,
window.clippit-dashboard row.expander list.nested > row {
    background-color: transparent; background-image: none; border: none; box-shadow: none;
}
window.clippit-dashboard row.expander box.header { min-height: 48px; }
window.clippit-dashboard row.expander image.expander-row-arrow {
    opacity: 0; min-width: 0; min-height: 0; margin: 0; padding: 0; -gtk-icon-size: 1px;
}
window.clippit-dashboard image.clip-arrow { color: @clip_faint; margin-left: 6px; }
window.clippit-dashboard row.expander:checked image.clip-arrow { color: @clip_text; }
/* Sem linhas entre os itens que abrem */
window.clippit-dashboard list.boxed-list > row.expander,
window.clippit-dashboard list.boxed-list > row.expander > box,
window.clippit-dashboard list.boxed-list > row.expander > box > list,
window.clippit-dashboard list.boxed-list > row.expander > box > revealer > list {
    border: none; box-shadow: none; outline: none; background-image: none;
}
window.clippit-dashboard list.boxed-list > row.expander > box > list > row,
window.clippit-dashboard list.boxed-list > row.expander > box > revealer > list > row {
    border: none; box-shadow: none; background-color: transparent;
}
window.clippit-dashboard list.boxed-list > row.expander:checked { background-color: alpha(white, 0.03); }
label.clip-key-big { font-size: 12pt; padding: 8px 14px; margin: 6px 0; }
label.clip-warn { color: #f5b14c; font-size: 9pt; }
/* Comando que vai rodar, na caixa de confirmação */
label.clip-comando {
    font-size: 9pt; color: @clip_text; background-color: alpha(white, 0.06); background-image: none;
    border-radius: 6px; padding: 8px 10px; margin-top: 6px;
}

/* Linha que mostra um comando ou um trecho de configuração para copiar: o texto vai em fonte monoespaçada. */
window.clippit-dashboard row.clip-linha-comando .subtitle { font-family: monospace; font-size: 9pt; }

/* Seletor de modelos: cartões, lista em colunas, filtros em pílula e o rodapé da janela. */
window.clippit-dashboard .clip-card {
    background-color: alpha(white, 0.04); background-image: none;
    border-radius: 8px;
}
/* Aviso dentro de uma lista (ex.: o Corretor com um modelo lento): faixa âmbar, sem botão grande. */
window.clippit-dashboard row.clip-aviso { background-color: alpha(#f5b14c, 0.10); background-image: none; }
window.clippit-dashboard row.clip-aviso image.clip-aviso-icone { color: #f5b14c; }
/* Nível de esforço: pílulas lado a lado (a escolhida em azul), como no Orca. */
window.clippit-dashboard button.clip-nivel {
    min-height: 0; min-width: 0; padding: 4px 11px; border-radius: 999px; font-size: 9pt;
    background-color: alpha(white, 0.06); background-image: none; box-shadow: none; color: @clip_muted;
}
window.clippit-dashboard button.clip-nivel:hover { background-color: alpha(white, 0.11); color: @clip_text; }
window.clippit-dashboard button.clip-nivel:checked {
    background-color: alpha(@clip_accent, 0.2); color: @clip_accent; font-weight: 600;
}
window.clippit-dashboard label.clip-muted { color: @clip_muted; font-size: 9pt; }
window.clippit-dashboard label.clip-titulo { color: @clip_text; font-size: 11pt; font-weight: 600; }
window.clippit-dashboard label.clip-nome { color: @clip_text; font-size: 10pt; font-weight: 600; }
window.clippit-dashboard label.clip-mono { color: @clip_muted; font-family: monospace; font-size: 8pt; }
window.clippit-dashboard label.clip-col { color: @clip_faint; font-size: 8pt; font-weight: 600; }
window.clippit-dashboard label.clip-num { color: @clip_muted; font-size: 9pt; font-feature-settings: "tnum"; }
window.clippit-dashboard label.clip-num.gratis,
window.clippit-dashboard label.clip-gratis { color: #4ade80; font-weight: 600; }
label.clip-pill.accent { color: @clip_accent; background-color: alpha(@clip_accent, 0.14); background-image: none; }
window.clippit-dashboard label.clip-aviso {
    color: #f5b14c; font-size: 9pt;
    background-color: alpha(#f5b14c, 0.10); background-image: none;
    border-radius: 6px; padding: 8px 12px;
}
window.clippit-dashboard box.clip-rodape {
    padding: 12px 16px;
    border-top: 1px solid alpha(white, 0.06);
}
window.clippit-dashboard button.clip-chip {
    background-color: alpha(white, 0.06); background-image: none;
    color: @clip_muted;
    border: 1px solid transparent; border-radius: 999px;
    padding: 2px 12px; min-height: 0;
    box-shadow: none; font-weight: 500;
}
window.clippit-dashboard button.clip-chip:hover { background-color: alpha(white, 0.10); background-image: none; color: @clip_text; }
window.clippit-dashboard button.clip-chip:checked {
    background-color: alpha(@clip_accent, 0.16); background-image: none;
    color: @clip_accent; border-color: alpha(@clip_accent, 0.55);
}
window.clippit-dashboard listview.clip-modelos { background-color: transparent; background-image: none; }
window.clippit-dashboard listview.clip-modelos > row {
    margin: 1px 4px; padding: 0; min-height: 0;
    border-radius: 6px; outline: none; box-shadow: none;
    background-color: transparent; background-image: none;
    color: @clip_text;
}
window.clippit-dashboard listview.clip-modelos > row:hover { background-color: alpha(white, 0.05); background-image: none; }
window.clippit-dashboard listview.clip-modelos > row:selected {
    background-color: alpha(@clip_accent, 0.16); background-image: none;
    color: @clip_text;
}
/* Itens dos menus (provedor, ordem, tarefa) */
popover listview > row { border-radius: 6px; margin: 1px 4px; padding: 4px 8px; min-height: 0; }
popover listview > row:hover { background-color: alpha(white, 0.06); background-image: none; }
popover listview > row:selected { background-color: alpha(@clip_accent, 0.16); background-image: none; color: @clip_text; }

/* Texto de apoio solto embaixo de um grupo (kit::linhas::nota). */
window.clippit-dashboard label.clip-nota { color: @clip_muted; font-size: 9pt; margin: 0 12px; }
/* Valor à direita de uma linha que abre outra tela (kit::linhas::linha_link_resumo). */
window.clippit-dashboard label.clip-resumo { color: @clip_muted; font-size: 9pt; margin-right: 4px; }
/* Modelo de uma função (Inteligência artificial): o botão com o nome do modelo e o menu que ele abre. */
window.clippit-dashboard menubutton.clip-modelo > button {
    min-height: 0; padding: 5px 10px; border-radius: 8px; border: none; box-shadow: none;
    background-color: alpha(white, 0.06); background-image: none; color: @clip_text;
}
window.clippit-dashboard menubutton.clip-modelo > button:hover { background-color: alpha(white, 0.11); background-image: none; }
window.clippit-dashboard menubutton.clip-modelo > button:checked { background-color: alpha(@clip_accent, 0.16); background-image: none; }
window.clippit-dashboard label.clip-modelo-nome { color: @clip_text; font-size: 9pt; font-weight: 600; }
window.clippit-dashboard label.clip-modelo-origem { color: @clip_muted; font-size: 8pt; }
window.clippit-dashboard label.clip-modelo-secao { color: @clip_faint; font-size: 8pt; font-weight: 600; margin: 10px 10px 2px 10px; }
window.clippit-dashboard button.clip-modelo-item {
    min-height: 0; padding: 5px 10px; border-radius: 6px; border: none; box-shadow: none;
    background-color: transparent; background-image: none;
}
window.clippit-dashboard button.clip-modelo-item:hover { background-color: alpha(white, 0.06); background-image: none; }
window.clippit-dashboard label.clip-modelo-item-titulo { color: @clip_text; font-size: 9pt; }
window.clippit-dashboard label.clip-modelo-item-detalhe { color: @clip_muted; font-size: 8pt; }
window.clippit-dashboard image.clip-modelo-marca { color: @clip_accent; }
"#;

pub fn install() {
    let provider = gtk::CssProvider::new();
    provider.connect_parsing_error(|_, section, err| {
        eprintln!("⚠️ CSS do painel: {} em {}", err, section);
    });
    provider.load_from_data(CSS);
    if let Some(display) = gdk::Display::default() {
        gtk::style_context_add_provider_for_display(
            &display,
            &provider,
            u32::MAX / 2, // acima do tema do Zorin (a libadwaita dele aplica o azul-claro por cima)
        );
    }
}

/// Seta de uma linha que abre (`ExpanderRow`). O CSS acima esconde a da libadwaita, que usa um ícone
/// que nem todo tema tem; por isso cada linha leva esta no fim (`add_suffix`) e ela vira "para cima"
/// quando a linha abre.
pub fn seta_expansor(linha: &adw::ExpanderRow) -> gtk::Image {
    let seta = gtk::Image::from_icon_name("pan-down-symbolic");
    seta.add_css_class("clip-arrow");
    let na_linha = seta.clone();
    linha.connect_expanded_notify(move |r| {
        na_linha.set_icon_name(Some(if r.is_expanded() {
            "pan-up-symbolic"
        } else {
            "pan-down-symbolic"
        }));
    });
    seta
}

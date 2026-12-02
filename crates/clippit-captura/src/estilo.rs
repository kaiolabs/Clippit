//! O visual da captura: os mesmos tokens do painel do Clippit (cores, raio, fonte), em CSS do GTK.
//!
//! As cores vêm de `crates/clippit-dashboard/src/ui/style.rs`; se o painel mudar de paleta, mude aqui junto.

use gtk::gdk;

pub const CSS: &str = r#"
@define-color clip_bg #1c1c20;
@define-color clip_raised #26262b;
@define-color clip_text #f2f2f2;
@define-color clip_muted #9a9aa0;
@define-color clip_faint #6e6e74;
@define-color clip_accent #4c9dff;
@define-color clip_accent_hover #6aafff;
@define-color clip_danger #ff6b6b;
@define-color clip_warn #f5b14c;

window.captura {
    background-color: #000000;
    font-family: "Inter", "Cantarell", sans-serif;
    font-size: 10pt;
}

.captura-barra {
    background-color: alpha(@clip_bg, 0.96);
    border: 1px solid alpha(white, 0.10);
    border-radius: 12px;
    padding: 4px;
    box-shadow: 0 8px 28px alpha(black, 0.5);
}

.captura-barra button {
    min-width: 34px;
    min-height: 34px;
    padding: 0;
    margin: 1px;
    border-radius: 8px;
    border: none;
    background: none;
    box-shadow: none;
    color: @clip_muted;
}

.captura-barra button:hover {
    background-color: alpha(white, 0.08);
    color: @clip_text;
}

.captura-barra button:active {
    background-color: alpha(white, 0.14);
}

.captura-barra button:checked {
    background-color: alpha(@clip_accent, 0.22);
    color: @clip_accent;
}

.captura-barra button.destaque {
    color: @clip_accent;
}

.captura-barra button.destaque:hover {
    background-color: alpha(@clip_accent, 0.20);
    color: @clip_accent_hover;
}

.captura-barra button.perigo:hover {
    background-color: alpha(@clip_danger, 0.16);
    color: @clip_danger;
}

.captura-barra button:disabled {
    opacity: 0.35;
}

.captura-barra separator {
    background-color: alpha(white, 0.10);
    min-width: 1px;
    min-height: 1px;
    margin: 6px;
}

.captura-etiqueta {
    background-color: alpha(@clip_bg, 0.92);
    color: @clip_text;
    border: 1px solid alpha(white, 0.08);
    border-radius: 6px;
    padding: 2px 8px;
    font-size: 9pt;
    font-weight: 600;
}

.captura-dica {
    background-color: alpha(@clip_bg, 0.92);
    color: @clip_text;
    border: 1px solid alpha(white, 0.10);
    border-radius: 999px;
    padding: 8px 18px;
    box-shadow: 0 8px 28px alpha(black, 0.5);
}

.captura-toast {
    background-color: alpha(@clip_raised, 0.97);
    color: @clip_text;
    border: 1px solid alpha(white, 0.10);
    border-radius: 10px;
    padding: 8px 14px;
    box-shadow: 0 8px 28px alpha(black, 0.5);
}

.captura-toast.erro {
    border-color: alpha(@clip_danger, 0.55);
}

/* O seletor de cor, espessura e preenchimento que abre ao lado da barra de ferramentas. */
popover.captura-popover > contents {
    background-color: alpha(@clip_bg, 0.98);
    color: @clip_text;
    border: 1px solid alpha(white, 0.10);
    border-radius: 12px;
    padding: 12px;
    box-shadow: 0 8px 28px alpha(black, 0.5);
}

popover.captura-popover button.captura-cor {
    min-width: 28px;
    min-height: 28px;
    padding: 0;
    border: none;
    border-radius: 999px;
    background: none;
    box-shadow: none;
}

popover.captura-popover button.captura-cor:hover {
    background-color: alpha(white, 0.10);
}

/* A caixa onde se digita o texto da anotação. A cor e o tamanho da letra vêm do código. */
textview.captura-texto {
    font-family: "Inter", "Cantarell", "Noto Sans", "DejaVu Sans", sans-serif;
    font-weight: 600;
    background: none;
}

textview.captura-texto text {
    padding: 0;
    margin: 0;
    background-color: alpha(black, 0.30);
    box-shadow: 0 0 0 1px alpha(@clip_accent, 0.95);
}

button.captura-texto-ok {
    min-width: 30px;
    min-height: 30px;
    padding: 0;
    border: none;
    border-radius: 999px;
    background-color: @clip_accent;
    background-image: none;
    color: #0b1b33;
    box-shadow: 0 4px 14px alpha(black, 0.45);
}

button.captura-texto-ok:hover {
    background-color: @clip_accent_hover;
}

button.captura-texto-ok:disabled {
    opacity: 0.35;
}

/* O painel de perguntas à IA, ao lado da seleção. */
.captura-painel {
    background-color: alpha(@clip_bg, 0.97);
    color: @clip_text;
    border: 1px solid alpha(white, 0.10);
    border-radius: 14px;
    padding: 12px;
    box-shadow: 0 8px 28px alpha(black, 0.5);
}

.captura-painel .titulo {
    font-weight: 700;
    font-size: 11pt;
}

.captura-painel .marca {
    color: @clip_accent;
}

.captura-painel .destino {
    color: @clip_muted;
    font-size: 9pt;
    font-weight: 600;
}

.captura-painel .destino.nuvem {
    color: @clip_warn;
}

.captura-painel .como {
    color: @clip_faint;
    font-size: 9pt;
}

.captura-painel .como.fraco {
    color: @clip_warn;
}

.captura-painel .privacidade {
    color: @clip_warn;
    background-color: alpha(@clip_warn, 0.10);
    border-radius: 8px;
    padding: 6px 10px;
    font-size: 9pt;
}

.captura-painel .erro {
    color: @clip_danger;
    background-color: alpha(@clip_danger, 0.10);
    border-radius: 8px;
    padding: 6px 10px;
    font-size: 9pt;
}

.captura-painel .pergunta {
    color: @clip_muted;
    font-size: 9pt;
    font-weight: 600;
}

.captura-painel .resposta {
    color: @clip_text;
}

.captura-painel .origem {
    color: @clip_faint;
    font-size: 8pt;
}

.captura-painel .esperando {
    color: @clip_muted;
}

.captura-painel button.plano {
    min-width: 28px;
    min-height: 28px;
    padding: 0;
    border-radius: 8px;
    border: none;
    background: none;
    box-shadow: none;
    color: @clip_muted;
}

.captura-painel button.plano:hover {
    background-color: alpha(white, 0.08);
    color: @clip_text;
}

.captura-painel button.captura-chip {
    min-height: 26px;
    padding: 0 12px;
    border-radius: 999px;
    border: 1px solid alpha(white, 0.12);
    background: alpha(white, 0.04);
    box-shadow: none;
    color: @clip_text;
}

.captura-painel button.captura-chip:hover {
    background-color: alpha(@clip_accent, 0.18);
    border-color: alpha(@clip_accent, 0.55);
}

.captura-painel button.captura-chip.sugerido {
    border-color: @clip_accent;
    color: @clip_accent;
}

.captura-painel button.captura-chip:disabled {
    opacity: 0.4;
}

.captura-painel entry {
    min-height: 34px;
    padding: 0 10px;
    border-radius: 10px;
    border: 1px solid alpha(white, 0.12);
    background: alpha(black, 0.30);
    box-shadow: none;
    color: @clip_text;
    caret-color: @clip_accent;
}

.captura-painel entry:focus-within {
    border-color: @clip_accent;
}

.captura-painel entry:disabled {
    opacity: 0.45;
}
"#;

/// Instala o CSS na tela. Erros de CSS vão para o stderr, que é onde o GTK costuma reclamar.
pub fn instalar() {
    let Some(display) = gdk::Display::default() else {
        return;
    };
    // Fundo preto e barras escuras: a escala e a caixa de marcar do seletor de cor saem no tema escuro.
    if let Some(configuracoes) = gtk::Settings::default() {
        configuracoes.set_gtk_application_prefer_dark_theme(true);
    }
    let provider = gtk::CssProvider::new();
    provider.connect_parsing_error(|_, secao, erro| {
        eprintln!("clippit-captura: CSS inválido em {secao}: {erro}");
    });
    provider.load_from_data(CSS);
    gtk::style_context_add_provider_for_display(
        &display,
        &provider,
        gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
    );
}

#[cfg(test)]
mod testes {
    use super::CSS;

    /// Sem GTK não dá para interpretar o CSS, mas dá para pegar o erro mais comum: chave aberta e não fechada
    /// e cor do painel digitada errada.
    #[test]
    fn chaves_do_css_estao_balanceadas() {
        let abre = CSS.matches('{').count();
        let fecha = CSS.matches('}').count();
        assert_eq!(abre, fecha, "chaves do CSS desbalanceadas");
    }

    #[test]
    fn cor_de_aviso_e_a_mesma_do_dashboard() {
        let painel = include_str!("../../clippit-dashboard/src/ui/style.rs");
        assert!(CSS.contains("@define-color clip_warn #f5b14c;"));
        assert!(
            painel.contains("#f5b14c"),
            "o painel não usa mais #f5b14c nos avisos; atualize a captura"
        );
    }

    #[test]
    fn cores_do_painel_seguem_as_do_dashboard() {
        let painel = include_str!("../../clippit-dashboard/src/ui/style.rs");
        for (nome, cor) in [
            ("clip_bg", "#1c1c20"),
            ("clip_raised", "#26262b"),
            ("clip_text", "#f2f2f2"),
            ("clip_muted", "#9a9aa0"),
            ("clip_accent", "#4c9dff"),
            ("clip_accent_hover", "#6aafff"),
            ("clip_danger", "#ff6b6b"),
        ] {
            let linha = format!("@define-color {nome} {cor};");
            assert!(CSS.contains(&linha), "faltou {linha} na captura");
            assert!(
                painel.contains(&linha),
                "o painel não tem mais {linha}; atualize a captura"
            );
        }
    }
}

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
"#;

/// Instala o CSS na tela. Erros de CSS vão para o stderr, que é onde o GTK costuma reclamar.
pub fn instalar() {
    let Some(display) = gdk::Display::default() else {
        return;
    };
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

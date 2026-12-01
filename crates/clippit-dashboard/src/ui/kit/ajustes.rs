//! Gravação das configurações. Há dois arquivos (o `config.toml` do Clippit e o `corretor.conf` que a extensão e
//! a IA também leem); as páginas gravam sempre por aqui, e quem falhar é avisado na tela, não só no terminal.

use super::toast;
use crate::ui::conf;
use clippit_core::Config;
use rust_i18n::t;

/// Grava uma chave do `corretor.conf`.
pub fn salvar_conf(chave: &str, valor: &str) {
    if let Err(e) = conf::set_many(&[(chave, valor)]) {
        eprintln!("❌ Não gravei {chave} no corretor.conf: {e}");
        toast::erro(&t!("kit.erro_salvar"));
    }
}

/// Grava vários valores do `corretor.conf` de uma vez (um arquivo só, uma troca só).
pub fn salvar_conf_varios(valores: &[(&str, &str)]) {
    if let Err(e) = conf::set_many(valores) {
        eprintln!("❌ Não gravei o corretor.conf: {e}");
        toast::erro(&t!("kit.erro_salvar"));
    }
}

/// Relê o `config.toml`, aplica a mudança e grava (relê antes para não apagar o que outra janela mudou).
/// Devolve `true` se gravou.
pub fn salvar_config(mudanca: impl FnOnce(&mut Config)) -> bool {
    let resultado = Config::load().and_then(|mut cfg| {
        mudanca(&mut cfg);
        cfg.save()
    });
    match resultado {
        Ok(()) => true,
        Err(e) => {
            eprintln!("❌ Não gravei o config.toml: {e}");
            toast::erro(&t!("kit.erro_salvar"));
            false
        }
    }
}

pub fn texto_bool(valor: bool) -> &'static str {
    if valor {
        "true"
    } else {
        "false"
    }
}

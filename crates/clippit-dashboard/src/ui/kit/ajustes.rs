//! Gravação das configurações. Há dois arquivos (o `config.toml` do Clippit e o `corretor.conf` que a extensão e
//! a IA também leem); as páginas gravam sempre por aqui, e quem falhar é avisado na tela, não só no terminal.
//! As funções `salvar_*` não devolvem nada, para caber direto no fechamento de um interruptor, de uma escolha ou de
//! um número (`|v| ajustes::salvar_conf("chave", v)`); se a gravação falhar, o usuário é avisado por um aviso na
//! tela. As `tentar_salvar_*` fazem o mesmo e devolvem `true` se gravou, para a tela que depende do resultado
//! (fechar uma janela, mostrar "salvo") decidir o que fazer.

use super::toast;
use crate::ui::conf;
use clippit_core::Config;
use rust_i18n::t;

/// Grava uma chave do `corretor.conf`.
pub fn salvar_conf(chave: &str, valor: &str) {
    salvar_conf_varios(&[(chave, valor)]);
}

/// Grava vários valores do `corretor.conf` de uma vez (um arquivo só, uma troca só).
pub fn salvar_conf_varios(valores: &[(&str, &str)]) {
    tentar_salvar_conf_varios(valores);
}

/// Como `salvar_conf_varios`, devolvendo se gravou.
pub fn tentar_salvar_conf_varios(valores: &[(&str, &str)]) -> bool {
    match conf::set_many(valores) {
        Ok(()) => true,
        Err(e) => {
            let chaves: Vec<&str> = valores.iter().map(|(chave, _)| *chave).collect();
            eprintln!("❌ Não gravei {} no corretor.conf: {e}", chaves.join(", "));
            toast::erro(&t!("kit.erro_salvar"));
            false
        }
    }
}

/// Relê o `config.toml`, aplica a mudança e grava (relê antes para não apagar o que outra janela mudou).
pub fn salvar_config(mudanca: impl FnOnce(&mut Config)) {
    tentar_salvar_config(mudanca);
}

/// Como `salvar_config`, devolvendo se gravou.
pub fn tentar_salvar_config(mudanca: impl FnOnce(&mut Config)) -> bool {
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

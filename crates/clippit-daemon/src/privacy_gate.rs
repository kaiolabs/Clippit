//! Agrega regras de privacidade antes de gravar no histórico.

use clippit_core::privacy::{app_deve_ser_ignorado, texto_parece_segredo, FonteCopiaLeitor};
use clippit_core::PrivacyConfig;
use tracing::info;

use crate::x11_selection::SelectionTargetsProbe;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MotivoDescarte {
    AvisoSenha,
    FonteSensivel,
    ProprioClippit,
    AppIgnorado,
    SegredoNoTexto,
}

impl MotivoDescarte {
    fn log(self) {
        info!(
            "Conteúdo do clipboard ignorado por privacidade ({:?})",
            self
        );
    }
}

pub struct PrivacyGate<'a> {
    pub config: &'a PrivacyConfig,
    pub fonte: &'a mut FonteCopiaLeitor,
    pub targets: &'a dyn SelectionTargetsProbe,
}

impl PrivacyGate<'_> {
    pub fn descartar_novo_texto(&mut self, text: &str) -> Option<MotivoDescarte> {
        if let Some(m) = self.checar_fonte_e_aviso() {
            return Some(m);
        }
        if self.config.detect_secrets && texto_parece_segredo(text) {
            return Some(MotivoDescarte::SegredoNoTexto);
        }
        None
    }

    pub fn descartar_nova_imagem(&mut self) -> Option<MotivoDescarte> {
        self.checar_fonte_e_aviso()
    }

    fn checar_fonte_e_aviso(&mut self) -> Option<MotivoDescarte> {
        if self.config.ignore_sensitive_apps {
            if self.targets.clipboard_has_password_hint() {
                return Some(MotivoDescarte::AvisoSenha);
            }
            if let Some(ev) = self.fonte.ler_recente() {
                if ev.sensivel {
                    return Some(MotivoDescarte::FonteSensivel);
                }
                if ev.proprio {
                    return Some(MotivoDescarte::ProprioClippit);
                }
                if app_deve_ser_ignorado(&ev.app_id, &ev.wm_class, &self.config.ignored_apps) {
                    return Some(MotivoDescarte::AppIgnorado);
                }
            }
        }
        None
    }

    pub fn registrar_descarte(motivo: MotivoDescarte) {
        motivo.log();
    }
}

/// Resultado do motor de regras no daemon (sem conteúdo do clipboard no log).
pub struct ResultadoRegras {
    pub ignorar: bool,
    pub texto: String,
    pub fixar: bool,
    pub nomes: Vec<String>,
}

pub fn aplicar_regras(
    motor: &clippit_core::rules::MotorRegras,
    texto: &str,
    app_id: &str,
    wm_class: &str,
) -> ResultadoRegras {
    use clippit_core::rules::{aplicar, EntradaCopia};
    let r = aplicar(
        motor,
        EntradaCopia {
            texto,
            app_id,
            wm_class,
        },
    );
    ResultadoRegras {
        ignorar: r.ignorar,
        texto: r.texto_final,
        fixar: r.fixar,
        nomes: r.regras_aplicadas,
    }
}

pub fn registrar_regras(nomes: &[String]) {
    for nome in nomes {
        info!("Regra ao copiar aplicada: {nome}");
    }
}

pub fn registrar_ignorado_por_regra(nomes: &[String]) {
    for nome in nomes {
        info!("Conteúdo do clipboard ignorado por regra ({nome})");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::x11_selection::NoopSelectionTargets;
    use clippit_core::privacy::default_ignored_apps;

    #[test]
    fn detecta_segredo_akia() {
        let mut fonte = FonteCopiaLeitor::default();
        let targets = NoopSelectionTargets;
        let cfg = PrivacyConfig {
            ignore_sensitive_apps: true,
            ignored_apps: default_ignored_apps(),
            detect_secrets: true,
            clear_on_exit: false,
            auto_delete_days: 0,
            enable_image_capture: true,
            max_image_size_mb: 10,
        };
        let mut gate = PrivacyGate {
            config: &cfg,
            fonte: &mut fonte,
            targets: &targets,
        };
        assert_eq!(
            gate.descartar_novo_texto(&["AK", "IAIOSFODNN7EXAMPLE"].concat()),
            Some(MotivoDescarte::SegredoNoTexto)
        );
    }
}

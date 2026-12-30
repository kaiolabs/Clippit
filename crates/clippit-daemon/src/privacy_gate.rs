//! Agrega regras de privacidade antes de gravar no histórico.

use clippit_core::privacy::{app_deve_ser_ignorado, texto_parece_segredo, FonteCopiaLeitor};
use clippit_core::PrivacyConfig;
use tracing::info;

/// Avisos de privacidade do clipboard, independentes do protocolo do desktop.
pub trait SelectionTargetsProbe: Send {
    fn clipboard_has_password_hint(&self) -> bool;
}

#[cfg(test)]
pub struct NoopSelectionTargets;

#[cfg(test)]
impl SelectionTargetsProbe for NoopSelectionTargets {
    fn clipboard_has_password_hint(&self) -> bool {
        false
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MotivoDescarte {
    AvisoSenha,
    FonteSensivel,
    ProprioClippit,
    AppIgnorado,
    SegredoNoTexto,
    /// A cópia saiu do cofre (a pessoa copiou um segredo guardado): nunca vai para o histórico.
    SegredoDoCofre,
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
        // Vale mesmo com "ignorar apps sensíveis" desligado: guardar no cofre e deixar o mesmo texto cair em
        // claro no histórico quando a pessoa o copia de volta anularia o cofre.
        if self.fonte.ler_recente().is_some_and(|ev| ev.segredo) {
            return Some(MotivoDescarte::SegredoDoCofre);
        }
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
    use clippit_core::privacy::{default_ignored_apps, FonteCopia};

    fn config_sem_nenhuma_protecao() -> PrivacyConfig {
        PrivacyConfig {
            ignore_sensitive_apps: false,
            ignored_apps: Vec::new(),
            detect_secrets: false,
            clear_on_exit: false,
            auto_delete_days: 0,
            enable_image_capture: true,
            max_image_size_mb: 10,
        }
    }

    fn evento(json: &str) -> FonteCopia {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn copia_que_saiu_do_cofre_nunca_vai_para_o_historico_mesmo_sem_nenhuma_protecao() {
        let cfg = config_sem_nenhuma_protecao();
        let targets = NoopSelectionTargets;
        let mut fonte = FonteCopiaLeitor::com_evento(Some(evento(
            r#"{"seq":1,"sessao":"s","ts_ms":1,"segredo":true}"#,
        )));
        let mut gate = PrivacyGate {
            config: &cfg,
            fonte: &mut fonte,
            targets: &targets,
        };
        assert_eq!(
            gate.descartar_novo_texto("qualquer texto que veio do cofre"),
            Some(MotivoDescarte::SegredoDoCofre)
        );
        // E a mesma cópia como imagem (texto e imagem da mesma rodada veem o mesmo evento).
        assert_eq!(
            gate.descartar_nova_imagem(),
            Some(MotivoDescarte::SegredoDoCofre)
        );
    }

    #[test]
    fn copia_comum_continua_sendo_gravada() {
        let cfg = config_sem_nenhuma_protecao();
        let targets = NoopSelectionTargets;
        for json in [
            r#"{"seq":1,"sessao":"s","ts_ms":1,"segredo":false}"#,
            r#"{"seq":1,"sessao":"s","ts_ms":1}"#,
        ] {
            let mut fonte = FonteCopiaLeitor::com_evento(Some(evento(json)));
            let mut gate = PrivacyGate {
                config: &cfg,
                fonte: &mut fonte,
                targets: &targets,
            };
            assert_eq!(gate.descartar_novo_texto("texto normal"), None, "{json}");
        }
        // Sem nenhum evento de fonte (extensão ausente): também grava.
        let mut fonte = FonteCopiaLeitor::com_evento(None);
        let mut gate = PrivacyGate {
            config: &cfg,
            fonte: &mut fonte,
            targets: &targets,
        };
        assert_eq!(gate.descartar_novo_texto("texto normal"), None);
    }

    #[test]
    fn copia_do_cofre_tambem_e_descartada_com_a_protecao_ligada() {
        let mut cfg = config_sem_nenhuma_protecao();
        cfg.ignore_sensitive_apps = true;
        cfg.detect_secrets = true;
        let targets = NoopSelectionTargets;
        let mut fonte = FonteCopiaLeitor::com_evento(Some(evento(
            r#"{"seq":1,"sessao":"s","ts_ms":1,"segredo":true,"app_id":"org.gnome.Shell"}"#,
        )));
        let mut gate = PrivacyGate {
            config: &cfg,
            fonte: &mut fonte,
            targets: &targets,
        };
        assert_eq!(
            gate.descartar_novo_texto("texto"),
            Some(MotivoDescarte::SegredoDoCofre)
        );
    }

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

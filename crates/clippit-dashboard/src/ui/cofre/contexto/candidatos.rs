//! Sugestões para guardar e mover para o cofre.

use super::super::auxiliar::{confirmar, em_fundo, texto_origem};
use super::super::logic::{
    interpretar_saida_mover, mensagem_erro, resultado_mover_ui, texto_motivo_exibicao,
    ResultadoMoverUi,
};
use crate::ui::kit::linhas::{botao, linha_info, Estilo};
use adw::prelude::*;
use clippit_core::tools;
use clippit_ipc::VaultCandidate;
use gtk::prelude::*;
use libadwaita as adw;
use rust_i18n::t;
use std::cell::RefCell;
use std::rc::Rc;

use super::{limpar_lista, ContextoUi};

impl ContextoUi {
    fn executar_mover_cli(
        referencia: &str,
    ) -> Result<crate::ui::cofre::logic::ResultadoMover, String> {
        let exe = tools::tool("clippit-cofre");
        let out = std::process::Command::new(&exe)
            .args(["mover", referencia])
            .output()
            .map_err(|_| t!("dash.cofre.erro_ferramenta_cofre").into_owned())?;
        Ok(interpretar_saida_mover(
            &String::from_utf8_lossy(&out.stdout),
            &String::from_utf8_lossy(&out.stderr),
            out.status.success(),
        ))
    }

    pub(super) fn aplicar_resultado_mover(
        self: &Rc<Self>,
        r: &crate::ui::cofre::logic::ResultadoMover,
    ) {
        match resultado_mover_ui(r) {
            ResultadoMoverUi::Ok => self.recarregar(),
            ResultadoMoverUi::GuardadoSemApagarHistorico { mensagem } => {
                self.mostrar_erro(&mensagem);
                self.recarregar();
            }
            ResultadoMoverUi::Erro { mensagem } => self.mostrar_erro(&mensagem),
        }
    }
    pub(super) fn preencher_candidatos(self: &Rc<Self>, items: &[VaultCandidate]) {
        limpar_lista(&self.lista_cand);
        if items.is_empty() {
            let vazio = linha_info(
                &t!("dash.cofre.cand_vazio_titulo"),
                &t!("dash.cofre.cand_vazio_desc"),
            );
            vazio.set_activatable(false);
            self.lista_cand.append(&vazio);
            return;
        }
        for c in items {
            let linha = linha_info(
                &c.preview,
                &t!(
                    "dash.cofre.candidate_sub",
                    reason = texto_motivo_exibicao(&c.reason),
                    origin = texto_origem(&c.origin),
                    chars = c.chars
                ),
            );
            let btn = botao(&t!("dash.cofre.move_to_vault"), Estilo::Normal);
            let referencia = c.reference.clone();
            let ctx = Rc::clone(self);
            btn.connect_clicked(move |b| ctx.mover_candidato(&referencia, b));
            linha.add_suffix(&btn);
            linha.set_activatable(false);
            self.lista_cand.append(&linha);
        }
    }
    pub(super) fn dialogo_destravar(
        self: &Rc<Self>,
        widget: &impl IsA<gtk::Widget>,
        depois: impl FnOnce() + 'static,
    ) {
        let depois = Rc::new(RefCell::new(Some(depois)));
        self.abrir_destravar(
            widget,
            Some(Rc::new(move || {
                if let Some(f) = depois.borrow_mut().take() {
                    f();
                }
            })),
        );
    }

    fn confirmar_e_mover(self: &Rc<Self>, referencia: &str) {
        let parent = self.raiz();
        let ctx = Rc::clone(self);
        let referencia = referencia.to_string();
        confirmar(
            parent.as_ref(),
            &t!("dash.cofre.move_title"),
            &t!("dash.cofre.move_body"),
            move |ok| {
                if !ok {
                    return;
                }
                let ctx2 = Rc::clone(&ctx);
                let referencia2 = referencia.clone();
                em_fundo(
                    move || Self::executar_mover_cli(&referencia2),
                    move |r| match r {
                        Ok(res) => ctx2.aplicar_resultado_mover(&res),
                        Err(e) => ctx2.mostrar_erro(&e),
                    },
                );
            },
        );
    }

    fn mover_candidato(self: &Rc<Self>, referencia: &str, widget: &impl IsA<gtk::Widget>) {
        let ctx = Rc::clone(self);
        let referencia = referencia.to_string();
        let widget = widget.clone();
        let cli = self.cliente.clone();
        em_fundo(
            move || {
                let st = cli.status().map_err(|e| mensagem_erro(&e))?;
                Ok((st.exists, st.unlocked))
            },
            move |r| match r {
                Ok((existe, destravado)) => {
                    let seguir = {
                        let ctx2 = Rc::clone(&ctx);
                        let referencia2 = referencia.clone();
                        move || ctx2.confirmar_e_mover(&referencia2)
                    };
                    if existe && !destravado {
                        ctx.dialogo_destravar(&widget, seguir);
                    } else {
                        seguir();
                    }
                }
                Err(e) => ctx.mostrar_erro(&e),
            },
        );
    }
}

//! Status, fase e recarga da página Cofre.

use super::super::auxiliar::em_fundo;
use super::super::logic::{fase_de_estado, mensagem_erro, texto_trava_restante, FaseCofre};
use crate::ui::kit::selos;
use crate::ui::kit::toast;
use adw::prelude::*;
use gtk::prelude::*;
use libadwaita as adw;
use rust_i18n::t;
use std::rc::Rc;

use super::ContextoUi;

impl ContextoUi {
    pub(super) fn raiz(&self) -> Option<gtk::Window> {
        self.banner_servico.root().and_downcast::<gtk::Window>()
    }

    pub(super) fn mostrar_erro(self: &Rc<Self>, msg: &str) {
        let servico = t!("dash.cofre.erro_servico");
        let fora = !msg.is_empty() && msg == servico.as_ref();
        if msg.is_empty() {
            self.banner_servico.set_revealed(false);
            for g in &self.grupos_conteudo {
                g.set_visible(true);
            }
            return;
        }
        if fora {
            eprintln!("IPC cofre indisponível");
            self.banner_servico.set_revealed(true);
            for g in &self.grupos_conteudo {
                g.set_visible(false);
            }
        } else {
            self.banner_servico.set_revealed(false);
            for g in &self.grupos_conteudo {
                g.set_visible(true);
            }
            toast::erro(msg);
        }
    }

    fn aplicar_fase(self: &Rc<Self>, fase: FaseCofre, existe: bool) {
        *self.fase.borrow_mut() = fase;
        *self.cofre_existe.borrow_mut() = existe;
        let aberto = fase == FaseCofre::Aberto;
        self.g_itens.set_visible(aberto);
        self.g_cand.set_visible(aberto);
        self.g_senha.set_visible(existe);
        self.linha_troca.set_visible(existe);
        self.linha_exp.set_visible(existe);
        self.linha_import_estado.set_visible(!existe);
    }

    fn atualizar_botao_principal(&self, fase: FaseCofre) {
        let (rotulo, classe) = match fase {
            FaseCofre::SemCofre => (t!("dash.cofre.create_dots").to_string(), "clip-primary"),
            FaseCofre::Travado => (t!("dash.cofre.unlock_dots").to_string(), "clip-primary"),
            FaseCofre::Aberto => (t!("dash.cofre.lock").to_string(), "clip-btn"),
        };
        self.botao_principal.set_label(&rotulo);
        self.botao_principal.remove_css_class("clip-btn");
        self.botao_principal.remove_css_class("clip-primary");
        self.botao_principal.remove_css_class("clip-danger");
        self.botao_principal.add_css_class(classe);
    }

    fn atualizar_status(
        self: &Rc<Self>,
        fase: FaseCofre,
        itens: Option<usize>,
        trava_em: Option<u64>,
        auto_lock_minutos: u32,
        existe: bool,
    ) {
        let (titulo, subtitulo) = match fase {
            FaseCofre::SemCofre => (
                t!("dash.cofre.estado_sem_titulo").into_owned(),
                t!("dash.cofre.estado_sem_desc").into_owned(),
            ),
            FaseCofre::Travado => (
                t!("dash.cofre.estado_travado_titulo").into_owned(),
                t!("dash.cofre.estado_travado_desc").into_owned(),
            ),
            FaseCofre::Aberto => {
                let n = itens.unwrap_or(0);
                let base = if n == 1 {
                    t!("dash.cofre.estado_aberto_um", n = n).into_owned()
                } else {
                    t!("dash.cofre.estado_aberto_varios", n = n).into_owned()
                };
                let trava = texto_trava_restante(auto_lock_minutos, trava_em);
                let sub = if base.is_empty() {
                    trava
                } else {
                    format!("{base} · {trava}")
                };
                (t!("dash.cofre.estado_aberto_titulo").into_owned(), sub)
            }
        };
        self.linha_estado.set_title(&titulo);
        self.linha_estado
            .set_subtitle(if subtitulo.is_empty() { "" } else { &subtitulo });
        let rotulo = match fase {
            FaseCofre::SemCofre => t!("dash.cofre.status_selo_sem"),
            FaseCofre::Travado => t!("dash.cofre.status_selo_travado"),
            FaseCofre::Aberto => t!("dash.cofre.status_selo_aberto"),
        };
        let tom = match fase {
            FaseCofre::SemCofre => selos::Tom::Neutro,
            FaseCofre::Travado => selos::Tom::Aviso,
            FaseCofre::Aberto => selos::Tom::Ligado,
        };
        selos::atualizar(&self.selo_estado, &rotulo, tom);
        self.atualizar_botao_principal(fase);
        self.aplicar_fase(fase, existe);
    }
    pub(crate) fn recarregar(self: &Rc<Self>) {
        let ctx = Rc::clone(self);
        let c = self.cliente.clone();
        let geracao = self.ger_estado.nova();
        self.mostrar_erro("");
        em_fundo(
            move || {
                let st = c.status().map_err(|e| mensagem_erro(&e))?;
                let fase = fase_de_estado(&st);
                let itens = if fase == FaseCofre::Aberto {
                    Some(c.listar().map_err(|e| mensagem_erro(&e))?)
                } else {
                    None
                };
                let cand = if fase == FaseCofre::Aberto {
                    Some(c.candidatos().map_err(|e| mensagem_erro(&e))?)
                } else {
                    None
                };
                Ok((st, fase, itens, cand))
            },
            move |r| {
                if !ctx.ger_estado.vale(geracao) {
                    return;
                }
                match r {
                    Ok((st, fase, itens, cand)) => {
                        ctx.atualizar_status(
                            fase,
                            st.items,
                            st.locks_in_secs,
                            st.auto_lock_minutes,
                            st.exists,
                        );
                        if let Some(v) = itens {
                            ctx.preencher_lista(&v);
                        }
                        if let Some(v) = cand {
                            ctx.preencher_candidatos(&v);
                        }
                        ctx.esconder_revelado();
                    }
                    Err(e) => ctx.mostrar_erro(&e),
                }
            },
        );
    }
}

//! Criar, destravar, travar e guardar texto.

use super::super::auxiliar::{aviso, em_fundo, validar_par_senhas};
use super::super::formulario;
use super::super::logic::{mensagem_erro, rotulo_segredo_padrao, FaseCofre};
use clippit_ipc::secret::Secret;
use gtk::prelude::*;
use rust_i18n::t;
use std::rc::Rc;

use super::ContextoUi;

impl ContextoUi {
    fn abrir_criar(self: &Rc<Self>, widget: &impl IsA<gtk::Widget>) {
        let ctx = Rc::clone(self);
        let cli = self.cliente.clone();
        formulario::pedir_senhas(
            widget,
            &t!("dash.cofre.group_create"),
            &t!("dash.cofre.create_dots"),
            &[
                &t!("dash.cofre.passphrase"),
                &t!("dash.cofre.passphrase_confirm"),
            ],
            Some(Rc::new(validar_par_senhas)),
            move |vals| {
                let s = vals[0].clone();
                let ctx2 = Rc::clone(&ctx);
                em_fundo(
                    move || {
                        cli.criar(Secret::new(s)).map_err(|e| mensagem_erro(&e))?;
                        Ok(())
                    },
                    move |r| match r {
                        Ok(()) => ctx2.recarregar(),
                        Err(e) => ctx2.mostrar_erro(&e),
                    },
                );
            },
        );
    }

    pub(super) fn abrir_destravar(
        self: &Rc<Self>,
        widget: &impl IsA<gtk::Widget>,
        depois: Option<Rc<dyn Fn() + 'static>>,
    ) {
        let ctx = Rc::clone(self);
        let cli = self.cliente.clone();
        formulario::pedir_senhas(
            widget,
            &t!("dash.cofre.group_unlock"),
            &t!("dash.cofre.unlock_dots"),
            &[&t!("dash.cofre.passphrase")],
            None,
            move |vals| {
                let s = vals.into_iter().next().unwrap_or_default();
                let ctx2 = Rc::clone(&ctx);
                em_fundo(
                    move || {
                        cli.destravar(Secret::new(s))
                            .map_err(|e| mensagem_erro(&e))?;
                        Ok(())
                    },
                    move |r| match r {
                        Ok(()) => {
                            ctx2.recarregar();
                            if let Some(f) = depois {
                                f();
                            }
                        }
                        Err(e) => ctx2.mostrar_erro(&e),
                    },
                );
            },
        );
    }

    fn travar(self: &Rc<Self>) {
        self.esconder_revelado();
        let ctx = Rc::clone(self);
        let cli = self.cliente.clone();
        em_fundo(
            move || {
                cli.travar().map_err(|e| mensagem_erro(&e))?;
                Ok(())
            },
            move |r| match r {
                Ok(()) => ctx.recarregar(),
                Err(e) => ctx.mostrar_erro(&e),
            },
        );
    }

    pub(super) fn acao_principal(self: &Rc<Self>) {
        match *self.fase.borrow() {
            FaseCofre::SemCofre => self.abrir_criar(&self.botao_principal),
            FaseCofre::Travado => self.abrir_destravar(&self.botao_principal, None),
            FaseCofre::Aberto => self.travar(),
        }
    }
    pub(super) fn abrir_dialogo_guardar_texto(self: &Rc<Self>, widget: &impl IsA<gtk::Widget>) {
        let ctx = Rc::clone(self);
        let cli = self.cliente.clone();
        formulario::pedir_texto_secreto(
            widget,
            &t!("dash.cofre.guardar_titulo"),
            &rotulo_segredo_padrao(),
            move |rot, texto, _ml| {
                let rot = if rot.trim().is_empty() {
                    rotulo_segredo_padrao()
                } else {
                    rot
                };
                let ctx2 = Rc::clone(&ctx);
                em_fundo(
                    move || {
                        let (_, duplicado) = cli
                            .adicionar_texto(Secret::new(texto), &rot, "manual")
                            .map_err(|e| mensagem_erro(&e))?;
                        Ok(duplicado)
                    },
                    move |r| match r {
                        Ok(duplicado) => {
                            ctx2.recarregar();
                            if duplicado {
                                aviso(
                                    ctx2.raiz().as_ref(),
                                    &t!("dash.cofre.done_title"),
                                    &t!("dash.cofre.already_there"),
                                );
                            }
                        }
                        Err(e) => ctx2.mostrar_erro(&e),
                    },
                );
            },
        );
    }
}

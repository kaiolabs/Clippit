//! Trocar senha, exportar e importar backup.

use super::super::auxiliar::{aviso, em_fundo, validar_par_senhas, validar_troca_senha};
use super::super::formulario;
use super::super::logic::mensagem_erro;
use crate::ui::kit::arquivos;
use clippit_ipc::secret::Secret;
use gtk::prelude::*;
use rust_i18n::t;
use std::rc::Rc;

use super::ContextoUi;

impl ContextoUi {
    pub(super) fn trocar_senha(self: &Rc<Self>, widget: &impl IsA<gtk::Widget>) {
        let ctx = Rc::clone(self);
        formulario::pedir_senhas(
            widget,
            &t!("dash.cofre.change_pass_title"),
            &t!("dash.cofre.save"),
            &[
                &t!("dash.cofre.passphrase_current"),
                &t!("dash.cofre.passphrase_new"),
                &t!("dash.cofre.passphrase_new_confirm"),
            ],
            Some(Rc::new(validar_troca_senha)),
            move |vals| {
                if vals.len() < 3 {
                    return;
                }
                let atual = vals[0].clone();
                let nova = vals[1].clone();
                let ctx2 = Rc::clone(&ctx);
                let cli = ctx2.cliente.clone();
                em_fundo(
                    move || {
                        cli.trocar_senha(Secret::new(atual), Secret::new(nova))
                            .map_err(|e| mensagem_erro(&e))?;
                        Ok(())
                    },
                    move |r| match r {
                        Ok(()) => {
                            aviso(
                                ctx2.raiz().as_ref(),
                                &t!("dash.cofre.done_title"),
                                &t!("dash.cofre.pass_changed"),
                            );
                            ctx2.recarregar();
                        }
                        Err(e) => ctx2.mostrar_erro(&e),
                    },
                );
            },
        );
    }

    pub(super) fn exportar(self: &Rc<Self>, widget: &impl IsA<gtk::Widget>) {
        let ctx = Rc::clone(self);
        let origem = widget.clone();
        arquivos::salvar_como(
            widget,
            &t!("dash.cofre.export_title"),
            "clippit-cofre-backup.cofre",
            move |file| {
                let path = file.to_string_lossy().into_owned();
                let ctx2 = Rc::clone(&ctx);
                let cli = ctx2.cliente.clone();
                let ctx_ui = Rc::clone(&ctx);
                let origem = origem.clone();
                formulario::pedir_senhas(
                    &origem,
                    &t!("dash.cofre.export_pass"),
                    &t!("dash.cofre.export"),
                    &[
                        &t!("dash.cofre.passphrase_file"),
                        &t!("dash.cofre.passphrase_file_confirm"),
                    ],
                    Some(Rc::new(validar_par_senhas)),
                    move |vals| {
                        let pass = Secret::new(vals[0].clone());
                        em_fundo(
                            move || {
                                cli.exportar(&path, pass).map_err(|e| mensagem_erro(&e))?;
                                Ok(())
                            },
                            move |r| match r {
                                Ok(()) => aviso(
                                    ctx_ui.raiz().as_ref(),
                                    &t!("dash.cofre.done_title"),
                                    &t!("dash.cofre.exported"),
                                ),
                                Err(e) => ctx_ui.mostrar_erro(&e),
                            },
                        );
                    },
                );
            },
        );
    }

    pub(super) fn importar(self: &Rc<Self>, widget: &impl IsA<gtk::Widget>) {
        let ctx = Rc::clone(self);
        let origem = widget.clone();
        let filtro_nome = t!("dash.cofre.filtro_importar").into_owned();
        arquivos::escolher_arquivo(
            widget,
            &t!("dash.cofre.import_title"),
            Some(arquivos::Filtro {
                nome: filtro_nome.as_str(),
                padroes: &["*.cofre"],
            }),
            move |file| {
                let path = file.to_string_lossy().into_owned();
                let ctx2 = Rc::clone(&ctx);
                let cli = ctx2.cliente.clone();
                let ctx_ui = Rc::clone(&ctx);
                let origem_pedido = origem.clone();
                formulario::pedir_senhas(
                    &origem_pedido,
                    &t!("dash.cofre.import_pass"),
                    &t!("dash.cofre.open"),
                    &[&t!("dash.cofre.passphrase_file")],
                    None,
                    move |vals| {
                        let Some(s) = vals.into_iter().next().filter(|p| !p.is_empty()) else {
                            ctx_ui.mostrar_erro(&t!("dash.cofre.error_pass_empty"));
                            return;
                        };
                        let pass = Secret::new(s);
                        em_fundo(
                            move || {
                                let (a, s) =
                                    cli.importar(&path, pass).map_err(|e| mensagem_erro(&e))?;
                                Ok((a, s))
                            },
                            move |r| match r {
                                Ok((a, s)) => {
                                    aviso(
                                        ctx_ui.raiz().as_ref(),
                                        &t!("dash.cofre.done_title"),
                                        &t!("dash.cofre.imported", added = a, skipped = s),
                                    );
                                    ctx_ui.recarregar();
                                }
                                Err(e) => ctx_ui.mostrar_erro(&e),
                            },
                        );
                    },
                );
            },
        );
    }
}

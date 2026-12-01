//! Lista de itens guardados e revelar.

use super::super::auxiliar::{aviso, confirmar, em_fundo, texto_origem};
use super::super::formulario;
use super::super::logic::{formatar_data_ms, mensagem_erro};
use crate::ui::kit::linhas::menu_da_linha;
use crate::ui::kit::linhas::{botao, linha_info, AcaoMenu, Estilo};
use adw::prelude::*;
use gtk::prelude::*;
use libadwaita as adw;
use rust_i18n::t;
use std::rc::Rc;

use super::{limpar_lista, ContextoUi, LinhaItem};

impl ContextoUi {
    pub(crate) fn esconder_revelado(self: &Rc<Self>) {
        self.ger_revelar.nova();
        if let Some(id) = self.timer_revelar.borrow_mut().take() {
            id.remove();
        }
        let rev = t!("dash.cofre.reveal_short");
        for linha in self.linhas_item.borrow().values() {
            linha.linha.set_subtitle(&linha.resumo);
            linha.linha.remove_css_class("monospace");
            linha.btn_revelar.set_label(&rev);
        }
    }

    pub(crate) fn aplicar_revelado_local(self: &Rc<Self>, id: &str, segredo: &str) {
        let ocultar = t!("dash.cofre.hide");
        if let Some(ui) = self.linhas_item.borrow().get(id) {
            ui.linha.set_subtitle(segredo);
            ui.linha.add_css_class("monospace");
            ui.btn_revelar.set_label(&ocultar);
        }
    }

    pub(super) fn preencher_lista(self: &Rc<Self>, itens: &[clippit_ipc::VaultItemMeta]) {
        self.esconder_revelado();
        self.linhas_item.borrow_mut().clear();
        limpar_lista(&self.lista_itens);
        if itens.is_empty() {
            let vazio = linha_info(
                &t!("dash.cofre.itens_vazio_titulo"),
                &t!("dash.cofre.itens_vazio_desc"),
            );
            vazio.set_activatable(false);
            self.lista_itens.append(&vazio);
            return;
        }
        for meta in itens {
            let resumo = t!(
                "dash.cofre.item_line",
                origin = texto_origem(&meta.origin),
                date = formatar_data_ms(meta.created_ms),
                chars = meta.chars
            )
            .into_owned();
            let linha = linha_info(&meta.label, &resumo);
            let btn_rev = botao(&t!("dash.cofre.reveal_short"), Estilo::Normal);
            let id = meta.id.clone();
            let ctx = Rc::clone(self);
            let id_toggle = meta.id.clone();
            btn_rev.connect_clicked(move |b| {
                let revelado = ctx
                    .linhas_item
                    .borrow()
                    .get(&id_toggle)
                    .is_some_and(|u| u.linha.subtitle().as_deref() != Some(u.resumo.as_str()));
                if revelado {
                    ctx.esconder_item(&id_toggle);
                } else {
                    ctx.revelar_item(&id, b);
                }
            });

            let rotulo = meta.label.clone();
            let id_ren = meta.id.clone();
            let ctx_m = Rc::clone(self);
            let id_del = meta.id.clone();
            let id_copiar = meta.id.clone();
            let ctx_c = Rc::clone(self);
            let ctx_d = Rc::clone(self);
            let dica = t!("dash.cofre.menu_item_tooltip");
            let linha_copiar = linha.clone();
            let linha_renomear = linha.clone();
            let menu = menu_da_linha(
                &dica,
                vec![
                    AcaoMenu::nova(&t!("dash.cofre.copy_menu"), move || {
                        ctx_c.copiar_item(&id_copiar, &linha_copiar);
                    }),
                    AcaoMenu::nova(&t!("dash.cofre.rename_menu"), move || {
                        ctx_m.renomear_item(&id_ren, &linha_renomear);
                    }),
                    AcaoMenu::perigosa(&t!("dash.cofre.delete_menu"), move || {
                        ctx_d.apagar_item(&id_del, &rotulo);
                    }),
                ],
            );
            linha.add_suffix(&btn_rev);
            linha.add_suffix(&menu);
            linha.set_activatable(false);

            self.linhas_item.borrow_mut().insert(
                meta.id.clone(),
                LinhaItem {
                    linha: linha.clone(),
                    resumo: resumo.clone(),
                    btn_revelar: btn_rev.clone(),
                },
            );
            self.lista_itens.append(&linha);
        }
    }

    fn esconder_item(self: &Rc<Self>, id: &str) {
        if let Some(ui) = self.linhas_item.borrow().get(id) {
            ui.linha.set_subtitle(&ui.resumo);
            ui.linha.remove_css_class("monospace");
            ui.btn_revelar.set_label(&t!("dash.cofre.reveal_short"));
        }
    }

    fn copiar_item(self: &Rc<Self>, id: &str, widget: &impl IsA<gtk::Widget>) {
        let cli = self.cliente.clone();
        let ctx = Rc::clone(self);
        let id = id.to_string();
        let widget = widget.clone();
        em_fundo(
            move || {
                let (_, texto) = cli.obter(&id).map_err(|e| mensagem_erro(&e))?;
                Ok(texto.expose().to_string())
            },
            move |r| match r {
                Ok(txt) => {
                    if let Some(win) = widget.root().and_downcast::<gtk::Window>() {
                        win.clipboard().set_text(&txt);
                    }
                }
                Err(e) => ctx.mostrar_erro(&e),
            },
        );
    }
    fn revelar_item(self: &Rc<Self>, id: &str, widget: &impl IsA<gtk::Widget>) {
        let ctx = Rc::clone(self);
        let cli = self.cliente.clone();
        let id = id.to_string();
        let widget = widget.clone();
        self.esconder_revelado();
        let geracao = self.ger_revelar.nova();
        em_fundo(
            move || {
                let (_, texto) = cli.obter(&id).map_err(|e| mensagem_erro(&e))?;
                Ok((id, texto.expose().to_string()))
            },
            move |r| {
                if !ctx.ger_revelar.vale(geracao) {
                    return;
                }
                match r {
                    Ok((id, txt)) => {
                        ctx.aplicar_revelado_local(&id, &txt);
                        let ctx2 = Rc::clone(&ctx);
                        let id_timer = gtk::glib::timeout_add_seconds_local(10, move || {
                            ctx2.esconder_revelado();
                            gtk::glib::ControlFlow::Break
                        });
                        *ctx.timer_revelar.borrow_mut() = Some(id_timer);
                    }
                    Err(e) => {
                        let parent = widget.root().and_downcast::<gtk::Window>();
                        aviso(parent.as_ref(), &t!("dash.cofre.error_title"), &e);
                    }
                }
            },
        );
    }

    fn renomear_item(self: &Rc<Self>, id: &str, widget: &impl IsA<gtk::Widget>) {
        let ctx = Rc::clone(self);
        let id_item = id.to_string();
        let cli = self.cliente.clone();
        formulario::pedir_rotulo(
            widget,
            &t!("dash.cofre.rename_title"),
            &t!("dash.cofre.save"),
            "",
            &t!("dash.cofre.label_placeholder"),
            move |rotulo| {
                let id = id_item.clone();
                let ctx = Rc::clone(&ctx);
                em_fundo(
                    move || {
                        cli.renomear(&id, &rotulo).map_err(|e| mensagem_erro(&e))?;
                        Ok(())
                    },
                    move |r| match r {
                        Ok(()) => ctx.recarregar(),
                        Err(e) => ctx.mostrar_erro(&e),
                    },
                );
            },
        );
    }

    fn apagar_item(self: &Rc<Self>, id: &str, nome: &str) {
        let parent = self.raiz();
        let ctx = Rc::clone(self);
        let id = id.to_string();
        confirmar(
            parent.as_ref(),
            &t!("dash.cofre.delete_title_item", name = nome),
            &t!("dash.cofre.delete_body"),
            move |ok| {
                if !ok {
                    return;
                }
                let cli = ctx.cliente.clone();
                em_fundo(
                    move || {
                        cli.remover(&id).map_err(|e| mensagem_erro(&e))?;
                        Ok(())
                    },
                    move |r| match r {
                        Ok(()) => ctx.recarregar(),
                        Err(e) => ctx.mostrar_erro(&e),
                    },
                );
            },
        );
    }
}

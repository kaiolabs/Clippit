//! Estado da interface e ações da página Cofre.

use super::auxiliar::{
    aviso, confirmar, em_fundo, texto_origem, validar_par_senhas, validar_troca_senha,
};
use super::formulario;
use super::ipc::ClienteCofre;
use super::logic::{
    fase_de_estado, formatar_data_ms, interpretar_saida_mover, mensagem_erro, resultado_mover_ui,
    rotulo_segredo_padrao, FaseCofre, Geracao, ResultadoMoverUi,
};
use crate::ui::kit::arquivos;
use crate::ui::kit::linhas::menu_da_linha;
use crate::ui::kit::linhas::{botao, linha_info, AcaoMenu, Estilo};
use crate::ui::kit::selos;
use crate::ui::kit::toast;
use crate::ui::style;
use adw::prelude::*;
use clippit_core::tools;
use clippit_ipc::secret::Secret;
use clippit_ipc::VaultCandidate;
use gtk::prelude::*;
use libadwaita as adw;
use rust_i18n::t;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

struct LinhaItem {
    expansor: adw::ExpanderRow,
    corpo: gtk::Box,
    texto: gtk::Label,
}

pub(crate) struct ContextoUi {
    cliente: ClienteCofre,
    banner_servico: adw::Banner,
    linha_estado: adw::ActionRow,
    selo_estado: gtk::Label,
    botao_principal: gtk::Button,
    fase: RefCell<FaseCofre>,
    cofre_existe: RefCell<bool>,
    g_itens: adw::PreferencesGroup,
    lista_itens: gtk::ListBox,
    g_cand: adw::PreferencesGroup,
    lista_cand: gtk::ListBox,
    g_senha: adw::PreferencesGroup,
    linha_troca: adw::ActionRow,
    linha_exp: adw::ActionRow,
    grupos_conteudo: Vec<gtk::Widget>,
    linhas_item: RefCell<HashMap<String, LinhaItem>>,
    timer_revelar: Rc<RefCell<Option<gtk::glib::SourceId>>>,
    ger_estado: Geracao,
    ger_revelar: Geracao,
}

impl ContextoUi {
    fn raiz(&self) -> Option<gtk::Window> {
        self.banner_servico.root().and_downcast::<gtk::Window>()
    }

    fn mostrar_erro(self: &Rc<Self>, msg: &str) {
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
        self.g_senha.set_visible(true);
        self.linha_troca.set_visible(existe);
        self.linha_exp.set_visible(existe);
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
                let sub = match trava_em {
                    Some(s) => {
                        if base.is_empty() {
                            t!("dash.cofre.estado_timer_desc", secs = s).into_owned()
                        } else {
                            format!("{base} · {}", t!("dash.cofre.estado_timer_desc", secs = s))
                        }
                    }
                    None => base,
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

    pub(crate) fn esconder_revelado(self: &Rc<Self>) {
        self.ger_revelar.nova();
        if let Some(id) = self.timer_revelar.borrow_mut().take() {
            id.remove();
        }
        for linha in self.linhas_item.borrow().values() {
            linha.texto.set_text("");
            linha.corpo.set_visible(false);
            linha.expansor.set_expanded(false);
        }
    }

    fn executar_mover_cli(referencia: &str) -> Result<super::logic::ResultadoMover, String> {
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

    fn aplicar_resultado_mover(self: &Rc<Self>, r: &super::logic::ResultadoMover) {
        match resultado_mover_ui(r) {
            ResultadoMoverUi::Ok => self.recarregar(),
            ResultadoMoverUi::GuardadoSemApagarHistorico { mensagem } => {
                self.mostrar_erro(&mensagem);
                self.recarregar();
            }
            ResultadoMoverUi::Erro { mensagem } => self.mostrar_erro(&mensagem),
        }
    }

    fn limpar_lista(lista: &gtk::ListBox) {
        while let Some(row) = lista.row_at_index(0) {
            lista.remove(&row);
        }
    }

    fn preencher_lista(self: &Rc<Self>, itens: &[clippit_ipc::VaultItemMeta]) {
        self.esconder_revelado();
        self.linhas_item.borrow_mut().clear();
        Self::limpar_lista(&self.lista_itens);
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
            let exp = adw::ExpanderRow::new();
            exp.set_title(&meta.label);
            exp.set_subtitle(&t!(
                "dash.cofre.item_line",
                origin = texto_origem(&meta.origin),
                date = formatar_data_ms(meta.created_ms),
                chars = meta.chars
            ));
            let btn_rev = botao(&t!("dash.cofre.reveal_short"), Estilo::Normal);
            let id = meta.id.clone();
            let ctx = Rc::clone(self);
            btn_rev.connect_clicked(move |b| ctx.revelar_item(&id, b));

            let rotulo = meta.label.clone();
            let id_ren = meta.id.clone();
            let ctx_m = Rc::clone(self);
            let id_del = meta.id.clone();
            let ctx_d = Rc::clone(self);
            let dica = t!("dash.cofre.menu_item_tooltip");
            let menu = menu_da_linha(
                &dica,
                vec![
                    AcaoMenu::nova(&t!("dash.cofre.rename_menu"), move || {
                        let pai = ctx_m.linha_estado.clone();
                        ctx_m.renomear_item(&id_ren, &pai);
                    }),
                    AcaoMenu::perigosa(&t!("dash.cofre.delete_menu"), move || {
                        ctx_d.apagar_item(&id_del, &rotulo);
                    }),
                ],
            );
            exp.add_suffix(&btn_rev);
            exp.add_suffix(&menu);
            exp.add_suffix(&style::seta_expansor(&exp));

            let corpo = gtk::Box::new(gtk::Orientation::Vertical, 8);
            let texto = gtk::Label::new(None);
            texto.set_wrap(true);
            texto.set_xalign(0.0);
            texto.add_css_class("monospace");
            texto.set_selectable(true);
            let barra = gtk::Box::new(gtk::Orientation::Horizontal, 6);
            let copiar = botao(&t!("dash.cofre.copy"), Estilo::Normal);
            let ocultar = botao(&t!("dash.cofre.hide"), Estilo::Normal);
            let ctx_o = Rc::clone(self);
            ocultar.connect_clicked(move |_| ctx_o.esconder_revelado());
            let texto_c = texto.clone();
            copiar.connect_clicked(move |b| {
                if let Some(win) = b.root().and_downcast::<gtk::Window>() {
                    win.clipboard().set_text(&texto_c.text());
                }
            });
            barra.append(&copiar);
            barra.append(&ocultar);
            corpo.append(&texto);
            corpo.append(&barra);
            corpo.set_visible(false);
            exp.add_row(&corpo);

            self.linhas_item.borrow_mut().insert(
                meta.id.clone(),
                LinhaItem {
                    expansor: exp.clone(),
                    corpo: corpo.clone(),
                    texto: texto.clone(),
                },
            );
            self.lista_itens.append(&exp);
        }
    }

    fn preencher_candidatos(self: &Rc<Self>, items: &[VaultCandidate]) {
        Self::limpar_lista(&self.lista_cand);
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
                    reason = c.reason,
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
                        ctx.atualizar_status(fase, st.items, st.locks_in_secs, st.exists);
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

    fn abrir_destravar(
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

    fn acao_principal(self: &Rc<Self>) {
        match *self.fase.borrow() {
            FaseCofre::SemCofre => self.abrir_criar(&self.botao_principal),
            FaseCofre::Travado => self.abrir_destravar(&self.botao_principal, None),
            FaseCofre::Aberto => self.travar(),
        }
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
                        if let Some(ui) = ctx.linhas_item.borrow().get(&id) {
                            ui.texto.set_text(&txt);
                            ui.corpo.set_visible(true);
                            ui.expansor.set_expanded(true);
                        }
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

    fn dialogo_destravar(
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

    fn abrir_dialogo_guardar_texto(self: &Rc<Self>, widget: &impl IsA<gtk::Widget>) {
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

    fn trocar_senha(self: &Rc<Self>, widget: &impl IsA<gtk::Widget>) {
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

    fn exportar(self: &Rc<Self>, widget: &impl IsA<gtk::Widget>) {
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

    fn importar(self: &Rc<Self>, widget: &impl IsA<gtk::Widget>) {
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

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn montar_campos(
        cliente: ClienteCofre,
        banner_servico: &adw::Banner,
        linha_estado: &adw::ActionRow,
        selo_estado: gtk::Label,
        botao_principal: gtk::Button,
        g_itens: adw::PreferencesGroup,
        lista_itens: gtk::ListBox,
        g_cand: adw::PreferencesGroup,
        lista_cand: gtk::ListBox,
        g_senha: adw::PreferencesGroup,
        linha_troca: adw::ActionRow,
        linha_exp: adw::ActionRow,
        grupos_conteudo: Vec<gtk::Widget>,
        btn_guardar: gtk::Button,
        btn_troca: gtk::Button,
        btn_exp: gtk::Button,
        btn_imp: gtk::Button,
    ) -> Rc<Self> {
        let ctx = Rc::new(Self {
            cliente,
            banner_servico: banner_servico.clone(),
            linha_estado: linha_estado.clone(),
            selo_estado,
            botao_principal: botao_principal.clone(),
            fase: RefCell::new(FaseCofre::SemCofre),
            cofre_existe: RefCell::new(false),
            g_itens: g_itens.clone(),
            lista_itens: lista_itens.clone(),
            g_cand: g_cand.clone(),
            lista_cand: lista_cand.clone(),
            g_senha: g_senha.clone(),
            linha_troca: linha_troca.clone(),
            linha_exp: linha_exp.clone(),
            grupos_conteudo,
            linhas_item: RefCell::new(HashMap::new()),
            timer_revelar: Rc::new(RefCell::new(None)),
            ger_estado: Geracao::default(),
            ger_revelar: Geracao::default(),
        });

        banner_servico.connect_button_clicked({
            let ctx = Rc::clone(&ctx);
            move |_| ctx.recarregar()
        });

        {
            let ctx = Rc::clone(&ctx);
            botao_principal.connect_clicked(move |_| ctx.acao_principal());
        }
        {
            let ctx = Rc::clone(&ctx);
            btn_guardar.connect_clicked(move |b| ctx.abrir_dialogo_guardar_texto(b));
        }
        {
            let ctx = Rc::clone(&ctx);
            btn_troca.connect_clicked(move |b| ctx.trocar_senha(b));
        }
        {
            let ctx = Rc::clone(&ctx);
            btn_exp.connect_clicked(move |b| ctx.exportar(b));
        }
        {
            let ctx = Rc::clone(&ctx);
            btn_imp.connect_clicked(move |b| ctx.importar(b));
        }

        ctx
    }
}

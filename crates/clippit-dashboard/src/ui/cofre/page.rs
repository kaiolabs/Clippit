//! Interface GTK da página Cofre.

use super::ipc::ClienteCofre;
use super::logic::{
    fase_de_estado, formatar_data_ms, interpretar_saida_mover, mensagem_erro, resultado_mover_ui,
    rotulo_origem, rotulo_segredo_padrao, validar_senha_par, FaseCofre, Geracao, ResultadoMoverUi,
};
use crate::ui::janela_de_cima;
use adw::prelude::*;
use clippit_core::{tools, Config};
use clippit_ipc::secret::Secret;
use clippit_ipc::VaultCandidate;
use gtk::prelude::*;
use libadwaita as adw;
use rust_i18n::t;
use std::cell::RefCell;
use std::rc::Rc;

fn limpar_senha(entry: &gtk::PasswordEntry) {
    entry.set_text("");
}

/// Roda `trabalho` numa thread e entrega o resultado a `depois` na thread da interface, sem travar a janela:
/// destravar faz Argon2id (alguns décimos de segundo) e um daemon parado só desiste no tempo limite do IPC.
fn em_fundo<R, F, D>(trabalho: F, depois: D)
where
    F: FnOnce() -> Result<R, String> + Send + 'static,
    R: Send + 'static,
    D: FnOnce(Result<R, String>) + 'static,
{
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(trabalho());
    });
    let depois = RefCell::new(Some(depois));
    gtk::glib::timeout_add_local(std::time::Duration::from_millis(30), move || {
        let r = match rx.try_recv() {
            Ok(r) => r,
            Err(std::sync::mpsc::TryRecvError::Empty) => return gtk::glib::ControlFlow::Continue,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => Err("Operação cancelada.".into()),
        };
        if let Some(f) = depois.borrow_mut().take() {
            f(r);
        }
        gtk::glib::ControlFlow::Break
    });
}

fn texto_origem(origem: &str) -> String {
    match rotulo_origem(origem) {
        "manual" => t!("vault.origin_manual").to_string(),
        "historico" => t!("vault.origin_historico").to_string(),
        "fixado" => t!("vault.origin_fixado").to_string(),
        "importado" => t!("vault.origin_importado").to_string(),
        _ => t!("vault.origin_outro").to_string(),
    }
}

fn aviso(parent: Option<&gtk::Window>, titulo: &str, texto: &str) {
    let dialog = adw::MessageDialog::new(parent, Some(titulo), Some(texto));
    dialog.add_response("ok", &t!("vault.ok"));
    dialog.set_default_response(Some("ok"));
    dialog.set_response_appearance("ok", adw::ResponseAppearance::Suggested);
    dialog.connect_response(None, |_, _| {});
    dialog.present();
}

fn confirmar(
    parent: Option<&gtk::Window>,
    titulo: &str,
    texto: &str,
    depois: impl FnOnce(bool) + 'static,
) {
    let dialog = adw::MessageDialog::new(parent, Some(titulo), Some(texto));
    dialog.add_response("cancelar", &t!("vault.cancel"));
    dialog.add_response("confirmar", &t!("vault.confirm"));
    dialog.set_default_response(Some("confirmar"));
    dialog.set_response_appearance("confirmar", adw::ResponseAppearance::Destructive);
    let ao = Rc::new(RefCell::new(Some(depois)));
    dialog.connect_response(None, move |_, resp| {
        if let Some(f) = ao.borrow_mut().take() {
            f(resp == "confirmar");
        }
    });
    dialog.present();
}

struct ContextoUi {
    cliente: ClienteCofre,
    erro: gtk::Label,
    status: gtk::Label,
    g_sem: adw::PreferencesGroup,
    g_trav: adw::PreferencesGroup,
    g_aberto: adw::PreferencesGroup,
    lista: gtk::ListBox,
    candidatos: gtk::ListBox,
    revelado: gtk::Label,
    timer_revelar: Rc<RefCell<Option<gtk::glib::SourceId>>>,
    /// Pedidos de estado em andamento (`recarregar`): só o mais recente pode desenhar a página.
    ger_estado: Geracao,
    /// Pedidos de revelar em andamento: esconder o texto (travar, recarregar, sair da aba) cancela os que faltam.
    ger_revelar: Geracao,
}

impl ContextoUi {
    fn raiz(&self) -> Option<gtk::Window> {
        self.erro.root().and_downcast::<gtk::Window>()
    }

    fn mostrar_erro(&self, msg: &str) {
        self.erro.set_text(msg);
        self.erro.set_visible(!msg.is_empty());
    }

    fn aplicar_fase(&self, fase: FaseCofre) {
        self.g_sem.set_visible(fase == FaseCofre::SemCofre);
        self.g_trav.set_visible(fase == FaseCofre::Travado);
        self.g_aberto.set_visible(fase == FaseCofre::Aberto);
    }

    fn atualizar_status(&self, fase: FaseCofre, itens: Option<usize>, trava_em: Option<u64>) {
        let texto = match fase {
            FaseCofre::SemCofre => t!("vault.status_none").to_string(),
            FaseCofre::Travado => t!("vault.status_locked").to_string(),
            FaseCofre::Aberto => {
                let n = itens.unwrap_or(0);
                match trava_em {
                    Some(s) => t!("vault.status_unlocked_timer", count = n, secs = s).to_string(),
                    None => t!("vault.status_unlocked", count = n).to_string(),
                }
            }
        };
        self.status.set_text(&texto);
        self.aplicar_fase(fase);
    }

    fn esconder_revelado(&self) {
        // Uma resposta de «Revelar» que ainda esteja a caminho chegaria depois, com o cofre já travado.
        self.ger_revelar.nova();
        if let Some(id) = self.timer_revelar.borrow_mut().take() {
            id.remove();
        }
        self.revelado.set_text("");
        self.revelado.set_visible(false);
    }

    fn executar_mover_cli(referencia: &str) -> Result<super::logic::ResultadoMover, String> {
        let exe = tools::tool("clippit-cofre");
        let out = std::process::Command::new(&exe)
            .args(["mover", referencia])
            .output()
            .map_err(|_| "Não achei clippit-cofre.".to_string())?;
        Ok(interpretar_saida_mover(
            &String::from_utf8_lossy(&out.stdout),
            &String::from_utf8_lossy(&out.stderr),
            out.status.success(),
        ))
    }

    fn aplicar_resultado_mover(&self, r: &super::logic::ResultadoMover) {
        match resultado_mover_ui(r) {
            ResultadoMoverUi::Ok => self.recarregar(),
            ResultadoMoverUi::GuardadoSemApagarHistorico { mensagem } => {
                self.mostrar_erro(&mensagem);
                self.recarregar();
            }
            ResultadoMoverUi::Erro { mensagem } => self.mostrar_erro(&mensagem),
        }
    }

    fn preencher_lista(&self, itens: &[clippit_ipc::VaultItemMeta]) {
        self.esconder_revelado();
        while let Some(row) = self.lista.row_at_index(0) {
            self.lista.remove(&row);
        }
        for meta in itens {
            let row = gtk::ListBoxRow::new();
            let bx = gtk::Box::new(gtk::Orientation::Vertical, 4);
            let tit = gtk::Label::new(Some(&meta.label));
            tit.set_xalign(0.0);
            tit.add_css_class("heading");
            let sub = gtk::Label::new(Some(&t!(
                "vault.item_line",
                origin = texto_origem(&meta.origin),
                date = formatar_data_ms(meta.created_ms),
                chars = meta.chars
            )));
            sub.set_xalign(0.0);
            sub.add_css_class("dim-label");
            let botoes = gtk::Box::new(gtk::Orientation::Horizontal, 6);
            let id = meta.id.clone();
            let ctx = self.clone_ctx();
            let btn_rev = gtk::Button::with_label(&t!("vault.reveal"));
            btn_rev.add_css_class("flat");
            btn_rev.connect_clicked(move |b| ctx.revelar_item(&id, b));
            let ctx2 = self.clone_ctx();
            let id2 = meta.id.clone();
            let btn_ren = gtk::Button::with_label(&t!("vault.rename"));
            btn_ren.add_css_class("flat");
            btn_ren.connect_clicked(move |_| ctx2.renomear_item(&id2));
            let ctx3 = self.clone_ctx();
            let id3 = meta.id.clone();
            let btn_del = gtk::Button::with_label(&t!("vault.delete"));
            btn_del.add_css_class("flat");
            btn_del.add_css_class("destructive-action");
            btn_del.connect_clicked(move |_| ctx3.apagar_item(&id3));
            botoes.append(&btn_rev);
            botoes.append(&btn_ren);
            botoes.append(&btn_del);
            bx.append(&tit);
            bx.append(&sub);
            bx.append(&botoes);
            row.set_child(Some(&bx));
            row.set_activatable(false);
            self.lista.append(&row);
        }
    }

    fn preencher_candidatos(&self, items: &[VaultCandidate]) {
        while let Some(row) = self.candidatos.row_at_index(0) {
            self.candidatos.remove(&row);
        }
        if items.is_empty() {
            let vazio = gtk::Label::new(Some(&t!("vault.candidates_empty")));
            vazio.set_xalign(0.0);
            vazio.add_css_class("dim-label");
            let row = gtk::ListBoxRow::new();
            row.set_child(Some(&vazio));
            row.set_activatable(false);
            self.candidatos.append(&row);
            return;
        }
        for c in items {
            let row = gtk::ListBoxRow::new();
            let bx = gtk::Box::new(gtk::Orientation::Vertical, 4);
            let linha = gtk::Label::new(Some(&t!(
                "vault.candidate_line",
                preview = c.preview,
                reason = c.reason,
                chars = c.chars,
                origin = texto_origem(&c.origin)
            )));
            linha.set_xalign(0.0);
            linha.set_wrap(true);
            let btn = gtk::Button::with_label(&t!("vault.move_to_vault"));
            btn.add_css_class("suggested-action");
            btn.set_halign(gtk::Align::Start);
            let referencia = c.reference.clone();
            let ctx = self.clone_ctx();
            btn.connect_clicked(move |b| ctx.mover_candidato(&referencia, b));
            bx.append(&linha);
            bx.append(&btn);
            row.set_child(Some(&bx));
            row.set_activatable(false);
            self.candidatos.append(&row);
        }
    }

    fn clone_ctx(&self) -> Rc<ContextoUi> {
        Rc::new(ContextoUi {
            cliente: self.cliente.clone(),
            erro: self.erro.clone(),
            status: self.status.clone(),
            g_sem: self.g_sem.clone(),
            g_trav: self.g_trav.clone(),
            g_aberto: self.g_aberto.clone(),
            lista: self.lista.clone(),
            candidatos: self.candidatos.clone(),
            revelado: self.revelado.clone(),
            timer_revelar: self.timer_revelar.clone(),
            ger_estado: self.ger_estado.clone(),
            ger_revelar: self.ger_revelar.clone(),
        })
    }

    fn recarregar(&self) {
        let ctx = self.clone_ctx();
        let c = self.cliente.clone();
        // Vários recarregares podem estar no ar (travar e destravar em seguida, voltar à aba): o último a chegar
        // não pode ser um mais antigo que ainda rodava.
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
                        ctx.atualizar_status(fase, st.items, st.locks_in_secs);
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

    fn criar_cofre(&self, senha: &gtk::PasswordEntry, confirma: &gtk::PasswordEntry) {
        let s = senha.text().to_string();
        let c = confirma.text().to_string();
        if let Err(code) = validar_senha_par(&s, &c) {
            let msg = match code {
                "weak" => t!("vault.error_weak").to_string(),
                _ => t!("vault.error_mismatch").to_string(),
            };
            self.mostrar_erro(&msg);
            limpar_senha(senha);
            limpar_senha(confirma);
            return;
        }
        let ctx = self.clone_ctx();
        let cli = self.cliente.clone();
        limpar_senha(senha);
        limpar_senha(confirma);
        em_fundo(
            move || {
                cli.criar(Secret::new(s)).map_err(|e| mensagem_erro(&e))?;
                Ok(())
            },
            move |r| match r {
                Ok(()) => ctx.recarregar(),
                Err(e) => ctx.mostrar_erro(&e),
            },
        );
    }

    fn destravar(&self, senha: &gtk::PasswordEntry) {
        // Qualquer tamanho vai ao daemon: uma senha errada e curta também é só uma tentativa, quem decide é ele.
        let s = senha.text().to_string();
        let ctx = self.clone_ctx();
        let cli = self.cliente.clone();
        limpar_senha(senha);
        em_fundo(
            move || {
                cli.destravar(Secret::new(s))
                    .map_err(|e| mensagem_erro(&e))?;
                Ok(())
            },
            move |r| match r {
                Ok(()) => ctx.recarregar(),
                Err(e) => ctx.mostrar_erro(&e),
            },
        );
    }

    fn travar(&self) {
        self.esconder_revelado();
        let ctx = self.clone_ctx();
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

    fn revelar_item(&self, id: &str, widget: &impl IsA<gtk::Widget>) {
        let ctx = self.clone_ctx();
        let cli = self.cliente.clone();
        let id = id.to_string();
        let widget = widget.clone();
        // Esconder o que já estava à mostra também cancela qualquer «Revelar» ainda a caminho.
        self.esconder_revelado();
        let geracao = self.ger_revelar.nova();
        em_fundo(
            move || {
                let (_, texto) = cli.obter(&id).map_err(|e| mensagem_erro(&e))?;
                Ok(texto.expose().to_string())
            },
            move |r| {
                // Travou, recarregou ou o usuário pediu outro item enquanto a resposta vinha: ela não vale mais, e
                // mostrar o segredo agora o deixaria na tela com o cofre já travado.
                if !ctx.ger_revelar.vale(geracao) {
                    return;
                }
                match r {
                    Ok(txt) => {
                        ctx.revelado.set_text(&txt);
                        ctx.revelado.set_visible(true);
                        let ctx2 = ctx.clone_ctx();
                        let id = gtk::glib::timeout_add_seconds_local(10, move || {
                            ctx2.esconder_revelado();
                            gtk::glib::ControlFlow::Break
                        });
                        *ctx.timer_revelar.borrow_mut() = Some(id);
                    }
                    Err(e) => {
                        let parent = widget.root().and_downcast::<gtk::Window>();
                        aviso(parent.as_ref(), &t!("vault.error_title"), &e);
                    }
                }
            },
        );
    }

    fn renomear_item(&self, id: &str) {
        let dialogo = gtk::Dialog::builder()
            .title(t!("vault.rename_title").to_string())
            .modal(true)
            .build();
        if let Some(w) = self.raiz() {
            dialogo.set_transient_for(Some(&w));
        }
        let entry = gtk::Entry::new();
        entry.set_placeholder_text(Some(&t!("vault.label_placeholder")));
        let content = dialogo.content_area();
        content.set_margin_top(12);
        content.set_margin_bottom(12);
        content.set_margin_start(12);
        content.set_margin_end(12);
        content.append(&entry);
        dialogo.add_button(&t!("vault.cancel"), gtk::ResponseType::Cancel);
        dialogo.add_button(&t!("vault.save"), gtk::ResponseType::Accept);
        let ctx = self.clone_ctx();
        let id_item = id.to_string();
        dialogo.connect_response(move |d, resp| {
            if resp == gtk::ResponseType::Accept {
                let rotulo = entry.text().to_string();
                let id = id_item.clone();
                let ctx = ctx.clone_ctx();
                let cli = ctx.cliente.clone();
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
            }
            d.close();
        });
        dialogo.present();
    }

    fn apagar_item(&self, id: &str) {
        let parent = self.raiz();
        let ctx = self.clone_ctx();
        let id = id.to_string();
        confirmar(
            parent.as_ref(),
            &t!("vault.delete_title"),
            &t!("vault.delete_body"),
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

    fn dialogo_destravar(&self, widget: &impl IsA<gtk::Widget>, depois: impl FnOnce() + 'static) {
        let parent = janela_de_cima(widget).or_else(|| self.raiz());
        let dialogo = gtk::Dialog::builder()
            .title(t!("vault.unlock").to_string())
            .modal(true)
            .build();
        if let Some(ref w) = parent {
            dialogo.set_transient_for(Some(w));
        }
        let bx = gtk::Box::new(gtk::Orientation::Vertical, 8);
        bx.set_margin_top(12);
        bx.set_margin_bottom(12);
        bx.set_margin_start(12);
        bx.set_margin_end(12);
        let dica = gtk::Label::new(Some(&t!("vault.unlock_before_move")));
        dica.set_wrap(true);
        dica.set_xalign(0.0);
        bx.append(&dica);
        let senha = gtk::PasswordEntry::new();
        senha.set_show_peek_icon(true);
        senha.set_placeholder_text(Some(&t!("vault.passphrase")));
        bx.append(&senha);
        let err_lbl = gtk::Label::new(None);
        err_lbl.set_wrap(true);
        err_lbl.set_xalign(0.0);
        err_lbl.add_css_class("error");
        err_lbl.set_visible(false);
        bx.append(&err_lbl);
        dialogo.content_area().append(&bx);
        dialogo.add_button(&t!("vault.cancel"), gtk::ResponseType::Cancel);
        dialogo.add_button(&t!("vault.unlock"), gtk::ResponseType::Accept);
        dialogo.set_default_response(gtk::ResponseType::Accept);
        let ctx = self.clone_ctx();
        let ao = Rc::new(RefCell::new(Some(depois)));
        dialogo.connect_response(move |d, resp| {
            if resp == gtk::ResponseType::Cancel {
                limpar_senha(&senha);
                d.destroy();
                return;
            }
            if resp != gtk::ResponseType::Accept {
                return;
            }
            let s = senha.text().to_string();
            let cli = ctx.cliente.clone();
            let err_lbl = err_lbl.clone();
            let senha = senha.clone();
            let d = d.clone();
            let ao = ao.clone();
            d.set_response_sensitive(gtk::ResponseType::Accept, false);
            em_fundo(
                move || {
                    cli.destravar(Secret::new(s))
                        .map_err(|e| mensagem_erro(&e))?;
                    Ok(())
                },
                move |r| {
                    d.set_response_sensitive(gtk::ResponseType::Accept, true);
                    match r {
                        Ok(()) => {
                            limpar_senha(&senha);
                            d.destroy();
                            if let Some(f) = ao.borrow_mut().take() {
                                f();
                            }
                        }
                        Err(e) => {
                            limpar_senha(&senha);
                            err_lbl.set_text(&e);
                            err_lbl.set_visible(true);
                        }
                    }
                },
            );
        });
        dialogo.present();
    }

    fn confirmar_e_mover(&self, referencia: &str) {
        let parent = self.raiz();
        let ctx = self.clone_ctx();
        let referencia = referencia.to_string();
        confirmar(
            parent.as_ref(),
            &t!("vault.move_title"),
            &t!("vault.move_body"),
            move |ok| {
                if !ok {
                    return;
                }
                let ctx2 = ctx.clone_ctx();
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

    fn mover_candidato(&self, referencia: &str, widget: &impl IsA<gtk::Widget>) {
        let ctx = self.clone_ctx();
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
                        let ctx2 = ctx.clone_ctx();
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

    fn abrir_dialogo_guardar_texto(&self) {
        let parent = self.raiz();
        let dialogo = gtk::Dialog::builder()
            .title(t!("vault.group_add").to_string())
            .modal(true)
            .build();
        if let Some(ref w) = parent {
            dialogo.set_transient_for(Some(w));
        }
        let bx = gtk::Box::new(gtk::Orientation::Vertical, 10);
        bx.set_margin_top(12);
        bx.set_margin_bottom(12);
        bx.set_margin_start(12);
        bx.set_margin_end(12);
        let rotulo = gtk::Entry::new();
        rotulo.set_text(&rotulo_segredo_padrao());
        rotulo.set_placeholder_text(Some(&t!("vault.label_placeholder")));
        bx.append(&rotulo);
        let sw = gtk::Switch::new();
        sw.set_valign(gtk::Align::Center);
        let row_ml = adw::ActionRow::new();
        row_ml.set_title(&t!("vault.multiline_switch"));
        row_ml.add_suffix(&sw);
        row_ml.set_activatable_widget(Some(&sw));
        bx.append(&row_ml);
        let aviso_ml = gtk::Label::new(Some(&t!("vault.multiline_warn")));
        aviso_ml.set_wrap(true);
        aviso_ml.set_xalign(0.0);
        aviso_ml.add_css_class("warning");
        aviso_ml.set_visible(false);
        bx.append(&aviso_ml);
        let senha_linha = gtk::PasswordEntry::new();
        senha_linha.set_show_peek_icon(true);
        senha_linha.set_placeholder_text(Some(&t!("vault.secret_text")));
        bx.append(&senha_linha);
        let texto_ml = gtk::TextView::new();
        texto_ml.set_height_request(100);
        texto_ml.set_monospace(true);
        texto_ml.set_visible(false);
        let scroll_ml = gtk::ScrolledWindow::builder()
            .child(&texto_ml)
            .min_content_height(100)
            .build();
        scroll_ml.set_visible(false);
        bx.append(&scroll_ml);
        let texto_ml_clone = texto_ml.clone();
        sw.connect_active_notify({
            let aviso_ml = aviso_ml.clone();
            let senha_linha = senha_linha.clone();
            let scroll_ml = scroll_ml.clone();
            let texto_ml = texto_ml_clone.clone();
            move |s| {
                let on = s.is_active();
                aviso_ml.set_visible(on);
                scroll_ml.set_visible(on);
                senha_linha.set_visible(!on);
                if !on {
                    texto_ml.buffer().set_text("");
                } else {
                    limpar_senha(&senha_linha);
                }
            }
        });
        dialogo.content_area().append(&bx);
        dialogo.add_button(&t!("vault.cancel"), gtk::ResponseType::Cancel);
        dialogo.add_button(&t!("vault.save"), gtk::ResponseType::Accept);
        let ctx = self.clone_ctx();
        dialogo.connect_response(move |d, resp| {
            let limpar = || {
                rotulo.set_text("");
                limpar_senha(&senha_linha);
                texto_ml.buffer().set_text("");
                sw.set_active(false);
            };
            if resp == gtk::ResponseType::Accept {
                let s = if sw.is_active() {
                    let buffer = texto_ml.buffer();
                    let (a, b) = buffer.bounds();
                    buffer.text(&a, &b, true).to_string()
                } else {
                    senha_linha.text().to_string()
                };
                if s.is_empty() {
                    ctx.mostrar_erro(&t!("vault.error_empty_text"));
                    limpar();
                    d.destroy();
                    return;
                }
                let rot = rotulo.text().to_string();
                let rot = if rot.trim().is_empty() {
                    rotulo_segredo_padrao()
                } else {
                    rot
                };
                let cli = ctx.cliente.clone();
                let ctx2 = ctx.clone_ctx();
                limpar();
                d.destroy();
                em_fundo(
                    move || {
                        let (_, duplicado) = cli
                            .adicionar_texto(Secret::new(s), &rot, "manual")
                            .map_err(|e| mensagem_erro(&e))?;
                        Ok(duplicado)
                    },
                    move |r| match r {
                        Ok(duplicado) => {
                            ctx2.recarregar();
                            // O cofre não guarda o mesmo texto duas vezes: sem este aviso, parece que nada aconteceu.
                            if duplicado {
                                aviso(
                                    ctx2.raiz().as_ref(),
                                    &t!("vault.done_title"),
                                    &t!("vault.already_there"),
                                );
                            }
                        }
                        Err(e) => ctx2.mostrar_erro(&e),
                    },
                );
            } else {
                limpar();
                d.destroy();
            }
        });
        dialogo.present();
    }

    /// Pede senhas, uma por texto de `dicas` (cada campo diz o que é). Devolve na mesma ordem.
    fn dialogo_senha(
        &self,
        titulo: &str,
        dicas: &[String],
        depois: impl FnOnce(Vec<Secret>) + 'static,
    ) {
        let dialogo = gtk::Dialog::builder().title(titulo).modal(true).build();
        if let Some(w) = self.raiz() {
            dialogo.set_transient_for(Some(&w));
        }
        let bx = gtk::Box::new(gtk::Orientation::Vertical, 8);
        bx.set_margin_top(12);
        bx.set_margin_bottom(12);
        bx.set_margin_start(12);
        bx.set_margin_end(12);
        let mut campos = Vec::new();
        for dica in dicas {
            let e = gtk::PasswordEntry::new();
            e.set_placeholder_text(Some(dica));
            bx.append(&e);
            campos.push(e);
        }
        dialogo.content_area().append(&bx);
        dialogo.add_button(&t!("vault.cancel"), gtk::ResponseType::Cancel);
        dialogo.add_button(&t!("vault.ok"), gtk::ResponseType::Accept);
        let ao_aceitar = Rc::new(RefCell::new(Some(depois)));
        dialogo.connect_response(move |d, resp| {
            if resp == gtk::ResponseType::Accept {
                let secrets: Vec<Secret> = campos
                    .iter()
                    .map(|c| Secret::new(c.text().to_string()))
                    .collect();
                for c in &campos {
                    limpar_senha(c);
                }
                if let Some(f) = ao_aceitar.borrow_mut().take() {
                    f(secrets);
                }
            } else {
                for c in &campos {
                    limpar_senha(c);
                }
            }
            d.close();
        });
        dialogo.present();
    }

    fn trocar_senha(&self) {
        let ctx = self.clone_ctx();
        let dicas = [
            t!("vault.passphrase_current").to_string(),
            t!("vault.passphrase_new").to_string(),
            t!("vault.passphrase_new_confirm").to_string(),
        ];
        self.dialogo_senha(&t!("vault.change_pass_title"), &dicas, move |senhas| {
            if senhas.len() < 3 {
                return;
            }
            let atual = senhas[0].expose().to_string();
            let nova = senhas[1].expose().to_string();
            let conf = senhas[2].expose().to_string();
            if let Err(code) = validar_senha_par(&nova, &conf) {
                let msg = match code {
                    "weak" => t!("vault.error_weak").to_string(),
                    _ => t!("vault.error_mismatch").to_string(),
                };
                ctx.mostrar_erro(&msg);
                return;
            }
            let ctx2 = ctx.clone_ctx();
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
                            &t!("vault.done_title"),
                            &t!("vault.pass_changed"),
                        );
                        ctx2.recarregar();
                    }
                    Err(e) => ctx2.mostrar_erro(&e),
                },
            );
        });
    }

    fn exportar(&self, widget: &impl IsA<gtk::Widget>) {
        let parent = janela_de_cima(widget);
        let chooser = gtk::FileChooserNative::new(
            Some(&t!("vault.export_title")),
            parent.as_ref(),
            gtk::FileChooserAction::Save,
            Some(&t!("vault.save")),
            Some(&t!("vault.cancel")),
        );
        chooser.set_current_name("clippit-cofre-backup.cofre");
        let ctx = self.clone_ctx();
        chooser.connect_response(move |c, resp| {
            if resp != gtk::ResponseType::Accept {
                c.destroy();
                return;
            }
            let Some(file) = c.file().and_then(|f| f.path()) else {
                c.destroy();
                return;
            };
            let path = file.to_string_lossy().into_owned();
            c.destroy();
            let ctx2 = ctx.clone_ctx();
            let cli = ctx2.cliente.clone();
            let ctx_ui = ctx2.clone_ctx();
            let dicas = [
                t!("vault.passphrase_file").to_string(),
                t!("vault.passphrase_file_confirm").to_string(),
            ];
            ctx2.dialogo_senha(&t!("vault.export_pass"), &dicas, move |senhas| {
                // Duas vezes: um erro de digitação aqui deixaria o backup impossível de abrir.
                let mut it = senhas.into_iter();
                let (Some(pass), Some(confirma)) = (it.next(), it.next()) else {
                    return;
                };
                if let Err(code) = validar_senha_par(pass.expose(), confirma.expose()) {
                    let msg = match code {
                        "weak" => t!("vault.error_weak").to_string(),
                        _ => t!("vault.error_mismatch").to_string(),
                    };
                    ctx_ui.mostrar_erro(&msg);
                    return;
                }
                em_fundo(
                    move || {
                        cli.exportar(&path, pass).map_err(|e| mensagem_erro(&e))?;
                        Ok(())
                    },
                    move |r| match r {
                        Ok(()) => aviso(
                            ctx_ui.raiz().as_ref(),
                            &t!("vault.done_title"),
                            &t!("vault.exported"),
                        ),
                        Err(e) => ctx_ui.mostrar_erro(&e),
                    },
                );
            });
        });
    }

    fn importar(&self, widget: &impl IsA<gtk::Widget>) {
        let parent = janela_de_cima(widget);
        let chooser = gtk::FileChooserNative::new(
            Some(&t!("vault.import_title")),
            parent.as_ref(),
            gtk::FileChooserAction::Open,
            Some(&t!("vault.open")),
            Some(&t!("vault.cancel")),
        );
        let filtro = gtk::FileFilter::new();
        filtro.add_pattern("*.cofre");
        filtro.set_name(Some("Clippit cofre"));
        chooser.add_filter(&filtro);
        let ctx = self.clone_ctx();
        chooser.connect_response(move |c, resp| {
            if resp != gtk::ResponseType::Accept {
                c.destroy();
                return;
            }
            let Some(file) = c.file().and_then(|f| f.path()) else {
                c.destroy();
                return;
            };
            let path = file.to_string_lossy().into_owned();
            c.destroy();
            let ctx2 = ctx.clone_ctx();
            let cli = ctx2.cliente.clone();
            let ctx_ui = ctx2.clone_ctx();
            let dicas = [t!("vault.passphrase_file").to_string()];
            ctx2.dialogo_senha(&t!("vault.import_pass"), &dicas, move |senhas| {
                // Sem o campo (ou sem nada digitado) não há o que tentar: não vai um pedido de senha vazia ao daemon.
                let Some(pass) = senhas.into_iter().next().filter(|p| !p.expose().is_empty())
                else {
                    ctx_ui.mostrar_erro(&t!("vault.error_pass_empty"));
                    return;
                };
                em_fundo(
                    move || {
                        let (a, s) = cli.importar(&path, pass).map_err(|e| mensagem_erro(&e))?;
                        Ok((a, s))
                    },
                    move |r| match r {
                        Ok((a, s)) => {
                            aviso(
                                ctx_ui.raiz().as_ref(),
                                &t!("vault.done_title"),
                                &t!("vault.imported", added = a, skipped = s),
                            );
                            ctx_ui.recarregar();
                        }
                        Err(e) => ctx_ui.mostrar_erro(&e),
                    },
                );
            });
        });
    }
}

pub fn create_page() -> gtk::Widget {
    create_page_for(ClienteCofre::padrao())
}

pub fn create_page_for(cliente: ClienteCofre) -> gtk::Widget {
    let page = adw::PreferencesPage::new();
    page.set_hexpand(true);
    page.set_vexpand(true);
    page.set_width_request(680);

    page.add(&super::ativacao::grupo_ativacao());

    let g_info = adw::PreferencesGroup::new();
    g_info.set_title(&t!("vault.group_about"));
    let info = gtk::Label::new(Some(&t!("vault.about")));
    info.set_wrap(true);
    info.set_xalign(0.0);
    info.set_margin_start(18);
    info.set_margin_end(18);
    info.add_css_class("dim-label");
    g_info.add(&info);
    page.add(&g_info);

    let g_status = adw::PreferencesGroup::new();
    let status = gtk::Label::new(Some(""));
    status.set_xalign(0.0);
    status.set_margin_start(18);
    status.set_margin_end(18);
    status.add_css_class("heading");
    g_status.add(&status);
    let erro = gtk::Label::new(Some(""));
    erro.set_xalign(0.0);
    erro.set_margin_start(18);
    erro.set_margin_end(18);
    erro.set_wrap(true);
    erro.add_css_class("error");
    erro.set_visible(false);
    g_status.add(&erro);
    page.add(&g_status);

    // --- Sem cofre
    let g_sem = adw::PreferencesGroup::new();
    g_sem.set_title(&t!("vault.group_create"));
    let senha1 = gtk::PasswordEntry::new();
    senha1.set_placeholder_text(Some(&t!("vault.passphrase")));
    let senha2 = gtk::PasswordEntry::new();
    senha2.set_placeholder_text(Some(&t!("vault.passphrase_confirm")));
    g_sem.add(&senha1);
    g_sem.add(&senha2);
    let btn_criar = gtk::Button::with_label(&t!("vault.create"));
    btn_criar.add_css_class("suggested-action");
    btn_criar.set_margin_start(18);
    btn_criar.set_halign(gtk::Align::Start);
    g_sem.add(&btn_criar);
    page.add(&g_sem);

    // --- Travado
    let g_trav = adw::PreferencesGroup::new();
    g_trav.set_title(&t!("vault.group_unlock"));
    let senha_u = gtk::PasswordEntry::new();
    senha_u.set_placeholder_text(Some(&t!("vault.passphrase")));
    g_trav.add(&senha_u);
    let btn_des = gtk::Button::with_label(&t!("vault.unlock"));
    btn_des.add_css_class("suggested-action");
    btn_des.set_margin_start(18);
    btn_des.set_halign(gtk::Align::Start);
    g_trav.add(&btn_des);
    page.add(&g_trav);

    // --- Aberto
    let g_aberto = adw::PreferencesGroup::new();
    g_aberto.set_title(&t!("vault.group_items"));
    let lista = gtk::ListBox::new();
    lista.set_selection_mode(gtk::SelectionMode::None);
    g_aberto.add(&lista);
    let revelado = gtk::Label::new(None);
    revelado.set_wrap(true);
    revelado.set_xalign(0.0);
    revelado.set_margin_start(18);
    revelado.set_margin_end(18);
    revelado.add_css_class("monospace");
    revelado.set_visible(false);
    g_aberto.add(&revelado);

    let g_add = adw::PreferencesGroup::new();
    g_add.set_title(&t!("vault.group_add"));
    let btn_add = gtk::Button::with_label(&t!("vault.save_text"));
    btn_add.add_css_class("suggested-action");
    btn_add.set_margin_start(18);
    btn_add.set_halign(gtk::Align::Start);
    g_add.add(&btn_add);
    g_aberto.add(&g_add);

    let g_cand = adw::PreferencesGroup::new();
    g_cand.set_title(&t!("vault.group_candidates"));
    g_cand.set_description(Some(&t!("vault.candidates_desc")));
    let candidatos = gtk::ListBox::new();
    candidatos.set_selection_mode(gtk::SelectionMode::None);
    g_cand.add(&candidatos);
    g_aberto.add(&g_cand);

    let g_acoes = adw::PreferencesGroup::new();
    let btn_travar = gtk::Button::with_label(&t!("vault.lock"));
    btn_travar.add_css_class("destructive-action");
    btn_travar.set_margin_start(18);
    btn_travar.set_halign(gtk::Align::Start);
    let bx_ac = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let btn_troca = gtk::Button::with_label(&t!("vault.change_pass"));
    let btn_exp = gtk::Button::with_label(&t!("vault.export"));
    let btn_imp = gtk::Button::with_label(&t!("vault.import"));
    bx_ac.append(&btn_travar);
    bx_ac.append(&btn_troca);
    bx_ac.append(&btn_exp);
    bx_ac.append(&btn_imp);
    bx_ac.set_margin_start(18);
    g_acoes.add(&bx_ac);
    g_aberto.add(&g_acoes);
    page.add(&g_aberto);

    let ctx = Rc::new(ContextoUi {
        cliente,
        erro: erro.clone(),
        status: status.clone(),
        g_sem: g_sem.clone(),
        g_trav: g_trav.clone(),
        g_aberto: g_aberto.clone(),
        lista: lista.clone(),
        candidatos: candidatos.clone(),
        revelado: revelado.clone(),
        timer_revelar: Rc::new(RefCell::new(None)),
        ger_estado: Geracao::default(),
        ger_revelar: Geracao::default(),
    });

    btn_criar.connect_clicked({
        let ctx = ctx.clone();
        let senha1 = senha1.clone();
        let senha2 = senha2.clone();
        move |_| ctx.criar_cofre(&senha1, &senha2)
    });
    btn_des.connect_clicked({
        let ctx = ctx.clone();
        let senha_u = senha_u.clone();
        move |_| ctx.destravar(&senha_u)
    });
    btn_travar.connect_clicked({
        let ctx = ctx.clone();
        move |_| ctx.travar()
    });
    btn_add.connect_clicked({
        let ctx = ctx.clone();
        move |_| ctx.abrir_dialogo_guardar_texto()
    });
    btn_troca.connect_clicked({
        let ctx = ctx.clone();
        move |_| ctx.trocar_senha()
    });
    btn_exp.connect_clicked({
        let ctx = ctx.clone();
        move |b| ctx.exportar(b)
    });
    btn_imp.connect_clicked({
        let ctx = ctx.clone();
        move |b| ctx.importar(b)
    });

    g_sem.set_visible(false);
    g_trav.set_visible(false);
    g_aberto.set_visible(false);

    let ctx_refresh = ctx.clone();
    page.connect_map(move |_| ctx_refresh.recarregar());
    let ctx_unmap = ctx.clone();
    page.connect_unmap(move |_| {
        ctx_unmap.esconder_revelado();
        // Quem digitou a senha e saiu da aba sem confirmar não a deixa guardada no campo até voltar.
        limpar_senha(&senha1);
        limpar_senha(&senha2);
        limpar_senha(&senha_u);
    });

    let cfg = Config::load().unwrap_or_default();
    let g_auto = adw::PreferencesGroup::new();
    g_auto.set_title(&t!("vault.group_auto_lock"));
    let spin = gtk::SpinButton::with_range(0.0, 24.0 * 60.0, 1.0);
    spin.set_value(cfg.vault.auto_lock_minutes as f64);
    spin.set_valign(gtk::Align::Center);
    // O «trava em N s» do status vem do daemon, que lê a configuração a cada consulta: depois de mudar o tempo
    // pede o status de novo (uma vez só, esperando a pessoa parar de clicar nas setas).
    let timer_status: Rc<RefCell<Option<gtk::glib::SourceId>>> = Rc::new(RefCell::new(None));
    spin.connect_value_changed({
        let ctx = ctx.clone();
        move |s| {
            let v = s.value() as u32;
            if let Ok(mut c) = Config::load() {
                c.vault.auto_lock_minutes = v;
                let _ = c.save();
            }
            if let Some(id) = timer_status.borrow_mut().take() {
                id.remove();
            }
            let ctx = ctx.clone();
            let guardado = timer_status.clone();
            let id = gtk::glib::timeout_add_local_once(
                std::time::Duration::from_millis(600),
                move || {
                    guardado.borrow_mut().take();
                    ctx.recarregar();
                },
            );
            *timer_status.borrow_mut() = Some(id);
        }
    });
    let bloco_auto = gtk::Box::new(gtk::Orientation::Vertical, 6);
    bloco_auto.set_margin_start(18);
    bloco_auto.set_margin_end(18);
    bloco_auto.set_margin_top(6);
    bloco_auto.set_margin_bottom(6);
    let tit_auto = gtk::Label::new(Some(&t!("vault.auto_lock")));
    tit_auto.set_xalign(0.0);
    tit_auto.add_css_class("title-4");
    let desc_auto = gtk::Label::new(Some(&t!("vault.auto_lock_desc")));
    desc_auto.set_xalign(0.0);
    desc_auto.set_wrap(true);
    desc_auto.set_wrap_mode(pango::WrapMode::Word);
    desc_auto.set_max_width_chars(60);
    desc_auto.add_css_class("dim-label");
    spin.set_halign(gtk::Align::Start);
    bloco_auto.append(&tit_auto);
    bloco_auto.append(&desc_auto);
    bloco_auto.append(&spin);
    g_auto.add(&bloco_auto);
    page.add(&g_auto);

    page.upcast()
}

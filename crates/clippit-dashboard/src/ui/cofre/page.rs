//! Interface GTK da página Cofre.

use super::formulario;
use super::ipc::ClienteCofre;
use super::logic::{
    fase_de_estado, formatar_data_ms, interpretar_saida_mover, mensagem_erro, resultado_mover_ui,
    rotulo_origem, rotulo_segredo_padrao, validar_senha_par, FaseCofre, Geracao, ResultadoMoverUi,
};
use crate::ui::kit::ajustes;
use crate::ui::kit::arquivos;
use crate::ui::kit::dialogos;
use crate::ui::kit::estados;
use crate::ui::kit::linhas::{grupo, linha_acao, linha_info, linha_numero, Estilo};
use crate::ui::kit::selos;
use crate::ui::kit::toast;
use crate::ui::kit::Pagina;
use adw::prelude::*;
use clippit_core::{tools, Config};
use clippit_ipc::secret::Secret;
use clippit_ipc::VaultCandidate;
use gtk::prelude::*;
use libadwaita as adw;
use rust_i18n::t;
use std::cell::RefCell;
use std::rc::Rc;

type ValidarSenhas = Rc<dyn Fn(&[String], &gtk::Label) -> bool>;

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
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                Err(t!("dash.cofre.operacao_cancelada").into_owned())
            }
        };
        if let Some(f) = depois.borrow_mut().take() {
            f(r);
        }
        gtk::glib::ControlFlow::Break
    });
}

fn texto_origem(origem: &str) -> String {
    match rotulo_origem(origem) {
        "manual" => t!("dash.cofre.origin_manual").to_string(),
        "historico" => t!("dash.cofre.origin_historico").to_string(),
        "fixado" => t!("dash.cofre.origin_fixado").to_string(),
        "importado" => t!("dash.cofre.origin_importado").to_string(),
        _ => t!("dash.cofre.origin_outro").to_string(),
    }
}

fn aviso(parent: Option<&gtk::Window>, titulo: &str, texto: &str) {
    if let Some(p) = parent {
        dialogos::informar(p, titulo, texto);
    } else {
        eprintln!("{titulo}: {texto}");
    }
}

fn confirmar(
    parent: Option<&gtk::Window>,
    titulo: &str,
    texto: &str,
    depois: impl FnOnce(bool) + 'static,
) {
    let Some(p) = parent else {
        depois(false);
        return;
    };
    dialogos::confirmar(
        p,
        titulo,
        texto,
        &t!("dash.cofre.confirm"),
        true,
        move || depois(true),
    );
}

struct ContextoUi {
    cliente: ClienteCofre,
    banner_servico: adw::Banner,
    status_selos: adw::ActionRow,
    selo_estado: gtk::Label,
    g_sem: adw::PreferencesGroup,
    g_trav: adw::PreferencesGroup,
    g_aberto: adw::PreferencesGroup,
    g_add: adw::PreferencesGroup,
    g_cand: adw::PreferencesGroup,
    g_acoes: adw::PreferencesGroup,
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
        self.banner_servico.root().and_downcast::<gtk::Window>()
    }

    fn mostrar_erro(&self, msg: &str) {
        let servico = t!("dash.cofre.erro_servico");
        if msg.is_empty() {
            self.banner_servico.set_revealed(false);
            return;
        }
        if msg == servico.as_ref() {
            eprintln!("IPC cofre indisponível");
            self.banner_servico.set_revealed(true);
        } else {
            self.banner_servico.set_revealed(false);
            toast::erro(msg);
        }
    }

    fn aplicar_fase(&self, fase: FaseCofre) {
        self.g_sem.set_visible(fase == FaseCofre::SemCofre);
        self.g_trav.set_visible(fase == FaseCofre::Travado);
        let aberto = fase == FaseCofre::Aberto;
        self.g_aberto.set_visible(aberto);
        self.g_add.set_visible(aberto);
        self.g_cand.set_visible(aberto);
        self.g_acoes.set_visible(aberto);
    }

    fn atualizar_status(&self, fase: FaseCofre, itens: Option<usize>, trava_em: Option<u64>) {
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
                let chave_itens = if n == 1 {
                    t!("dash.cofre.estado_item_um", n = n).into_owned()
                } else {
                    t!("dash.cofre.estado_item_varios", n = n).into_owned()
                };
                let sub = match trava_em {
                    Some(s) => t!("dash.cofre.estado_timer_desc", secs = s).into_owned(),
                    None => String::new(),
                };
                (chave_itens, sub)
            }
        };
        self.status_selos.set_title(&titulo);
        self.status_selos
            .set_subtitle(if subtitulo.is_empty() { "" } else { &subtitulo });
        let rotulo = match fase {
            FaseCofre::SemCofre => t!("dash.cofre.status_selo_sem"),
            FaseCofre::Travado => t!("dash.cofre.status_selo_travado"),
            FaseCofre::Aberto => t!("dash.cofre.status_selo_destravado"),
        };
        let tom = match fase {
            FaseCofre::SemCofre => selos::Tom::Neutro,
            FaseCofre::Travado => selos::Tom::Aviso,
            FaseCofre::Aberto => selos::Tom::Ligado,
        };
        self.selo_estado.set_text(&rotulo);
        for classe in ["selo", "selo-ligado", "selo-aviso", "selo-destaque"] {
            self.selo_estado.remove_css_class(classe);
        }
        let _ = tom;
        self.selo_estado.add_css_class("selo");
        match tom {
            selos::Tom::Ligado => self.selo_estado.add_css_class("selo-ligado"),
            selos::Tom::Aviso => self.selo_estado.add_css_class("selo-aviso"),
            selos::Tom::Destaque => self.selo_estado.add_css_class("selo-destaque"),
            selos::Tom::Neutro => {}
        }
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
            .map_err(|_| t!("dash.cofre.erro_ferramenta_cofre").into_owned())?;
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
                "dash.cofre.item_line",
                origin = texto_origem(&meta.origin),
                date = formatar_data_ms(meta.created_ms),
                chars = meta.chars
            )));
            sub.set_xalign(0.0);
            sub.add_css_class("dim-label");
            let botoes = gtk::Box::new(gtk::Orientation::Horizontal, 6);
            let id = meta.id.clone();
            let ctx = self.clone_ctx();
            let btn_rev = gtk::Button::with_label(&t!("dash.cofre.reveal"));
            btn_rev.add_css_class("flat");
            btn_rev.connect_clicked(move |b| ctx.revelar_item(&id, b));
            let ctx2 = self.clone_ctx();
            let id2 = meta.id.clone();
            let btn_ren = gtk::Button::with_label(&t!("dash.cofre.rename"));
            btn_ren.add_css_class("flat");
            btn_ren.connect_clicked(move |b| ctx2.renomear_item(&id2, b));
            let ctx3 = self.clone_ctx();
            let id3 = meta.id.clone();
            let btn_del = gtk::Button::with_label(&t!("dash.cofre.delete"));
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
            let vazio = gtk::Label::new(Some(&t!("dash.cofre.candidates_empty")));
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
                "dash.cofre.candidate_line",
                preview = c.preview,
                reason = c.reason,
                chars = c.chars,
                origin = texto_origem(&c.origin)
            )));
            linha.set_xalign(0.0);
            linha.set_wrap(true);
            let btn = gtk::Button::with_label(&t!("dash.cofre.move_to_vault"));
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
            banner_servico: self.banner_servico.clone(),
            status_selos: self.status_selos.clone(),
            selo_estado: self.selo_estado.clone(),
            g_sem: self.g_sem.clone(),
            g_trav: self.g_trav.clone(),
            g_aberto: self.g_aberto.clone(),
            g_add: self.g_add.clone(),
            g_cand: self.g_cand.clone(),
            g_acoes: self.g_acoes.clone(),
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

    fn abrir_criar(&self, widget: &impl IsA<gtk::Widget>) {
        let ctx = self.clone_ctx();
        let cli = self.cliente.clone();
        formulario::pedir_senhas(
            widget,
            &t!("dash.cofre.group_create"),
            &t!("dash.cofre.create"),
            &[
                &t!("dash.cofre.passphrase"),
                &t!("dash.cofre.passphrase_confirm"),
            ],
            Some(Rc::new(|vals, err| {
                if let Err(code) = validar_senha_par(&vals[0], &vals[1]) {
                    let msg = match code {
                        "weak" => t!("dash.cofre.error_weak"),
                        _ => t!("dash.cofre.error_mismatch"),
                    };
                    err.set_text(&msg);
                    err.set_visible(true);
                    return false;
                }
                err.set_visible(false);
                true
            })),
            move |vals| {
                let s = vals[0].clone();
                let ctx2 = ctx.clone_ctx();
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
        &self,
        widget: &impl IsA<gtk::Widget>,
        depois: Option<Rc<dyn Fn() + 'static>>,
    ) {
        let ctx = self.clone_ctx();
        let cli = self.cliente.clone();
        formulario::pedir_senhas(
            widget,
            &t!("dash.cofre.group_unlock"),
            &t!("dash.cofre.unlock"),
            &[&t!("dash.cofre.passphrase")],
            None,
            move |vals| {
                let s = vals.into_iter().next().unwrap_or_default();
                let ctx2 = ctx.clone_ctx();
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
                        aviso(parent.as_ref(), &t!("dash.cofre.error_title"), &e);
                    }
                }
            },
        );
    }

    fn renomear_item(&self, id: &str, widget: &impl IsA<gtk::Widget>) {
        let ctx = self.clone_ctx();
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
                let ctx = ctx.clone_ctx();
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

    fn apagar_item(&self, id: &str) {
        let parent = self.raiz();
        let ctx = self.clone_ctx();
        let id = id.to_string();
        confirmar(
            parent.as_ref(),
            &t!("dash.cofre.delete_title"),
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

    fn dialogo_destravar(&self, widget: &impl IsA<gtk::Widget>, depois: impl FnOnce() + 'static) {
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

    fn confirmar_e_mover(&self, referencia: &str) {
        let parent = self.raiz();
        let ctx = self.clone_ctx();
        let referencia = referencia.to_string();
        confirmar(
            parent.as_ref(),
            &t!("dash.cofre.move_title"),
            &t!("dash.cofre.move_body"),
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

    fn abrir_dialogo_guardar_texto(&self, widget: &impl IsA<gtk::Widget>) {
        let ctx = self.clone_ctx();
        let cli = self.cliente.clone();
        formulario::pedir_texto_secreto(
            widget,
            &t!("dash.cofre.group_add"),
            &rotulo_segredo_padrao(),
            move |rot, texto, _ml| {
                let rot = if rot.trim().is_empty() {
                    rotulo_segredo_padrao()
                } else {
                    rot
                };
                let ctx2 = ctx.clone_ctx();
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

    fn pedir_senhas_secrets(
        &self,
        widget: &impl IsA<gtk::Widget>,
        titulo: &str,
        verbo: &str,
        rotulos: &[&str],
        validar: Option<ValidarSenhas>,
        depois: impl FnOnce(Vec<Secret>) + 'static,
    ) {
        let depois = Rc::new(RefCell::new(Some(depois)));
        formulario::pedir_senhas(widget, titulo, verbo, rotulos, validar, move |vals| {
            let secrets: Vec<Secret> = vals.into_iter().map(Secret::new).collect();
            if let Some(f) = depois.borrow_mut().take() {
                f(secrets);
            }
        });
    }

    fn trocar_senha(&self, widget: &impl IsA<gtk::Widget>) {
        let ctx = self.clone_ctx();
        self.pedir_senhas_secrets(
            widget,
            &t!("dash.cofre.change_pass_title"),
            &t!("dash.cofre.save"),
            &[
                &t!("dash.cofre.passphrase_current"),
                &t!("dash.cofre.passphrase_new"),
                &t!("dash.cofre.passphrase_new_confirm"),
            ],
            Some(Rc::new(|vals, err| {
                if vals.len() < 3 {
                    return false;
                }
                if let Err(code) = validar_senha_par(&vals[1], &vals[2]) {
                    let msg = match code {
                        "weak" => t!("dash.cofre.error_weak"),
                        _ => t!("dash.cofre.error_mismatch"),
                    };
                    err.set_text(&msg);
                    err.set_visible(true);
                    return false;
                }
                err.set_visible(false);
                true
            })),
            move |senhas| {
                if senhas.len() < 3 {
                    return;
                }
                let atual = senhas[0].expose().to_string();
                let nova = senhas[1].expose().to_string();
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

    fn exportar(&self, widget: &impl IsA<gtk::Widget>) {
        let ctx = self.clone_ctx();
        let origem = widget.clone();
        arquivos::salvar_como(
            widget,
            &t!("dash.cofre.export_title"),
            "clippit-cofre-backup.cofre",
            move |file| {
                let path = file.to_string_lossy().into_owned();
                let ctx2 = ctx.clone_ctx();
                let cli = ctx2.cliente.clone();
                let ctx_ui = ctx2.clone_ctx();
                let origem = origem.clone();
                ctx2.pedir_senhas_secrets(
                    &origem,
                    &t!("dash.cofre.export_pass"),
                    &t!("dash.cofre.export"),
                    &[
                        &t!("dash.cofre.passphrase_file"),
                        &t!("dash.cofre.passphrase_file_confirm"),
                    ],
                    Some(Rc::new(|vals, err| {
                        if vals.len() < 2 {
                            return false;
                        }
                        if let Err(code) = validar_senha_par(&vals[0], &vals[1]) {
                            let msg = match code {
                                "weak" => t!("dash.cofre.error_weak"),
                                _ => t!("dash.cofre.error_mismatch"),
                            };
                            err.set_text(&msg);
                            err.set_visible(true);
                            return false;
                        }
                        err.set_visible(false);
                        true
                    })),
                    move |senhas| {
                        let mut it = senhas.into_iter();
                        let Some(pass) = it.next() else {
                            return;
                        };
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

    fn importar(&self, widget: &impl IsA<gtk::Widget>) {
        let ctx = self.clone_ctx();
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
                let ctx2 = ctx.clone_ctx();
                let cli = ctx2.cliente.clone();
                let ctx_ui = ctx2.clone_ctx();
                let origem_pedido = origem.clone();
                ctx2.pedir_senhas_secrets(
                    &origem_pedido,
                    &t!("dash.cofre.import_pass"),
                    &t!("dash.cofre.open"),
                    &[&t!("dash.cofre.passphrase_file")],
                    None,
                    move |senhas| {
                        let Some(pass) =
                            senhas.into_iter().next().filter(|p| !p.expose().is_empty())
                        else {
                            ctx_ui.mostrar_erro(&t!("dash.cofre.error_pass_empty"));
                            return;
                        };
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

pub fn create_page() -> gtk::Widget {
    create_page_for(ClienteCofre::padrao())
}

pub fn create_page_for(cliente: ClienteCofre) -> gtk::Widget {
    let banner_servico = estados::aviso_com_acao(
        &t!("dash.cofre.erro_servico"),
        &t!("dash.cofre.tentar_novamente"),
        || {},
    );
    banner_servico.set_revealed(false);

    let protege = grupo(
        &t!("dash.cofre.protege_titulo"),
        Some(&t!("dash.cofre.protege_desc")),
    );
    protege.add(&linha_info(
        &t!("dash.cofre.protege_backup"),
        &t!("dash.cofre.protege_backup_desc"),
    ));
    let limites = grupo(
        &t!("dash.cofre.protege_nao_titulo"),
        Some(&t!("dash.cofre.nao_protege_desc")),
    );
    limites.add(&linha_info(
        &t!("dash.cofre.protege_aberto"),
        &t!("dash.cofre.protege_aberto_desc"),
    ));
    limites.add(&linha_info(
        &t!("dash.cofre.protege_disco"),
        &t!("dash.cofre.protege_disco_desc"),
    ));

    let status_selos = adw::ActionRow::new();
    let selo_estado = selos::selo(&t!("dash.cofre.status_selo_sem"), selos::Tom::Neutro);
    status_selos.add_suffix(&selo_estado);

    let g_estado = grupo(&t!("dash.cofre.estado_grupo"), None);
    g_estado.add(&status_selos);

    let g_sem = grupo(
        &t!("dash.cofre.group_create"),
        Some(&t!("dash.cofre.criar_grupo_desc")),
    );
    let linha_criar = linha_acao(
        &t!("dash.cofre.criar_linha_titulo"),
        &t!("dash.cofre.criar_linha_desc"),
        &t!("dash.cofre.create"),
        Estilo::Principal,
        |_| {},
    );
    g_sem.add(&linha_criar);

    let g_trav = grupo(
        &t!("dash.cofre.group_unlock"),
        Some(&t!("dash.cofre.destravar_grupo_desc")),
    );
    let linha_destravar = linha_acao(
        &t!("dash.cofre.destravar_linha_titulo"),
        &t!("dash.cofre.destravar_linha_desc"),
        &t!("dash.cofre.unlock"),
        Estilo::Principal,
        |_| {},
    );
    g_trav.add(&linha_destravar);

    let g_aberto = adw::PreferencesGroup::new();
    g_aberto.set_title(&t!("dash.cofre.group_items"));

    let lista = gtk::ListBox::new();
    lista.set_selection_mode(gtk::SelectionMode::None);
    lista.add_css_class("boxed-list");
    g_aberto.add(&lista);

    let revelado = gtk::Label::new(None);
    revelado.set_wrap(true);
    revelado.set_xalign(0.0);
    revelado.set_margin_start(18);
    revelado.set_margin_end(18);
    revelado.add_css_class("monospace");
    revelado.set_visible(false);
    g_aberto.add(&revelado);

    let g_add = grupo(&t!("dash.cofre.group_add"), None);
    let linha_guardar = linha_acao(
        &t!("dash.cofre.guardar_linha_titulo"),
        &t!("dash.cofre.guardar_linha_desc"),
        &t!("dash.cofre.save_text"),
        Estilo::Normal,
        |_| {},
    );
    g_add.add(&linha_guardar);

    let g_cand = grupo(
        &t!("dash.cofre.group_candidates"),
        Some(&t!("dash.cofre.candidates_desc")),
    );
    let candidatos = gtk::ListBox::new();
    candidatos.set_selection_mode(gtk::SelectionMode::None);
    candidatos.add_css_class("boxed-list");
    g_cand.add(&candidatos);

    let g_acoes = grupo(
        &t!("dash.cofre.acoes_grupo"),
        Some(&t!("dash.cofre.acoes_grupo_desc")),
    );
    let linha_travar = linha_acao(
        &t!("dash.cofre.travar_linha_titulo"),
        &t!("dash.cofre.travar_linha_desc"),
        &t!("dash.cofre.lock"),
        Estilo::Perigo,
        |_| {},
    );
    let linha_troca = linha_acao(
        &t!("dash.cofre.trocar_linha_titulo"),
        &t!("dash.cofre.trocar_senha_desc"),
        &t!("dash.cofre.change_pass"),
        Estilo::Normal,
        |_| {},
    );
    let linha_exp = linha_acao(
        &t!("dash.cofre.export"),
        &t!("dash.cofre.export_desc"),
        &t!("dash.cofre.export"),
        Estilo::Normal,
        |_| {},
    );
    let linha_imp = linha_acao(
        &t!("dash.cofre.import"),
        &t!("dash.cofre.import_desc"),
        &t!("dash.cofre.import"),
        Estilo::Normal,
        |_| {},
    );
    g_acoes.add(&linha_travar);
    g_acoes.add(&linha_troca);
    g_acoes.add(&linha_exp);
    g_acoes.add(&linha_imp);

    let cfg = Config::load().unwrap_or_default();
    let g_auto = grupo(
        &t!("dash.cofre.group_auto_lock"),
        Some(&t!("dash.cofre.auto_lock_desc")),
    );
    let timer_status: Rc<RefCell<Option<gtk::glib::SourceId>>> = Rc::new(RefCell::new(None));

    let mut pagina = Pagina::nova()
        .com(&super::ativacao::grupo_ativacao())
        .com(&banner_servico)
        .com(&protege)
        .com(&limites)
        .com(&g_estado)
        .com(&g_sem)
        .com(&g_trav)
        .com(&g_aberto)
        .com(&g_add)
        .com(&g_cand)
        .com(&g_acoes);

    let ctx = Rc::new(ContextoUi {
        cliente,
        banner_servico: banner_servico.clone(),
        status_selos: status_selos.clone(),
        selo_estado,
        g_sem: g_sem.clone(),
        g_trav: g_trav.clone(),
        g_aberto: g_aberto.clone(),
        g_add: g_add.clone(),
        g_cand: g_cand.clone(),
        g_acoes: g_acoes.clone(),
        lista: lista.clone(),
        candidatos: candidatos.clone(),
        revelado: revelado.clone(),
        timer_revelar: Rc::new(RefCell::new(None)),
        ger_estado: Geracao::default(),
        ger_revelar: Geracao::default(),
    });

    banner_servico.connect_button_clicked({
        let ctx = ctx.clone();
        move |_| ctx.recarregar()
    });

    fn botao_da_linha(row: &adw::ActionRow) -> Option<gtk::Button> {
        row.activatable_widget()
            .and_then(|w| w.downcast::<gtk::Button>().ok())
    }
    if let Some(btn) = botao_da_linha(&linha_criar) {
        let ctx = ctx.clone();
        btn.connect_clicked(move |b| ctx.abrir_criar(b));
    }
    if let Some(btn) = botao_da_linha(&linha_destravar) {
        let ctx = ctx.clone();
        btn.connect_clicked(move |b| ctx.abrir_destravar(b, None));
    }
    if let Some(btn) = botao_da_linha(&linha_guardar) {
        let ctx = ctx.clone();
        btn.connect_clicked(move |b| ctx.abrir_dialogo_guardar_texto(b));
    }
    if let Some(btn) = botao_da_linha(&linha_travar) {
        let ctx = ctx.clone();
        btn.connect_clicked(move |_| ctx.travar());
    }
    if let Some(btn) = botao_da_linha(&linha_troca) {
        let ctx = ctx.clone();
        btn.connect_clicked(move |b| ctx.trocar_senha(b));
    }
    if let Some(btn) = botao_da_linha(&linha_exp) {
        let ctx = ctx.clone();
        btn.connect_clicked(move |b| ctx.exportar(b));
    }
    if let Some(btn) = botao_da_linha(&linha_imp) {
        let ctx = ctx.clone();
        btn.connect_clicked(move |b| ctx.importar(b));
    }

    g_sem.set_visible(false);
    g_trav.set_visible(false);
    g_aberto.set_visible(false);
    g_add.set_visible(false);
    g_cand.set_visible(false);
    g_acoes.set_visible(false);

    let ctx_timer = ctx.clone();
    let timer_guard = timer_status.clone();
    g_auto.add(&linha_numero(
        &t!("dash.cofre.auto_lock"),
        &t!("dash.cofre.trava_subtitulo"),
        0.0,
        24.0 * 60.0,
        1.0,
        cfg.vault.auto_lock_minutes as f64,
        move |v| {
            ajustes::salvar_config(|c| c.vault.auto_lock_minutes = v as u32);
            if let Some(id) = timer_guard.borrow_mut().take() {
                id.remove();
            }
            let ctx = ctx_timer.clone();
            let guardado = timer_status.clone();
            let id = gtk::glib::timeout_add_local_once(
                std::time::Duration::from_millis(600),
                move || {
                    guardado.borrow_mut().take();
                    ctx.recarregar();
                },
            );
            *timer_status.borrow_mut() = Some(id);
        },
    ));
    pagina = pagina.com(&g_auto);

    let ctx_refresh = ctx.clone();
    let ctx_unmap = ctx.clone();
    let widget = pagina.construir();
    widget.connect_map(move |_| ctx_refresh.recarregar());
    widget.connect_unmap(move |_| ctx_unmap.esconder_revelado());
    widget
}

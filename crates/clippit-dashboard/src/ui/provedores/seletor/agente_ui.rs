//! Cartão "Acesso do agente" e modo Conversa|Terminal no seletor.

use super::agente::{Agente, CHAVE_AGENTE_COMPLETO, MODO_CONVERSA, MODO_TERMINAL};
use crate::ui::conf;

/// Valor inicial de `acesso_escolhido` (não confundir com `modo_chat`).
pub(crate) const ACESSO_INICIAL: &str = "perguntar";
use adw::prelude::*;
use gtk::prelude::*;
use libadwaita as adw;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

pub struct ControleAgente {
    pub raiz: gtk::Box,
    menu_acesso: gtk::DropDown,
    texto_acesso: gtk::Label,
    conversa: gtk::ToggleButton,
    terminal: gtk::ToggleButton,
    ajuda_modo: gtk::Label,
    completo_linha: gtk::Box,
    titulo_completo: gtk::Label,
    completo: gtk::Switch,
    completo_ligado: Rc<RefCell<bool>>,
    agente: Rc<RefCell<Option<Agente>>>,
    acesso_escolhido: Rc<RefCell<String>>,
    modo_escolhido: Rc<RefCell<String>>,
    acesso_antes_risco: Rc<RefCell<String>>,
    montando: Rc<Cell<bool>>,
}

impl ControleAgente {
    pub fn novo() -> Rc<Self> {
        let raiz = gtk::Box::new(gtk::Orientation::Vertical, 0);
        raiz.add_css_class("clip-card");
        raiz.set_size_request(300, -1);
        raiz.set_hexpand(false);
        raiz.set_visible(false);

        let corpo = gtk::Box::new(gtk::Orientation::Vertical, 10);
        corpo.set_margin_start(16);
        corpo.set_margin_end(16);
        corpo.set_margin_top(14);
        corpo.set_margin_bottom(14);
        raiz.append(&corpo);

        let titulo = gtk::Label::new(Some("Acesso do agente"));
        titulo.add_css_class("clip-nome");
        titulo.set_xalign(0.0);
        corpo.append(&titulo);

        let menu_acesso = gtk::DropDown::from_strings(&[]);
        menu_acesso.set_hexpand(true);
        corpo.append(&menu_acesso);

        let texto_acesso = gtk::Label::new(None);
        texto_acesso.add_css_class("clip-muted");
        texto_acesso.set_wrap(true);
        texto_acesso.set_xalign(0.0);
        texto_acesso.set_height_request(40);
        corpo.append(&texto_acesso);

        // As duas formas de conversar com o programa: no chat do Clippit (o Clippit mostra o que ele faz e
        // pergunta as aprovações) ou no terminal do próprio programa.
        let modo_linha = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        modo_linha.set_margin_top(4);
        let conversa = gtk::ToggleButton::with_label("Conversa no Clippit");
        conversa.add_css_class("clip-chip");
        let terminal = gtk::ToggleButton::with_label("Terminal");
        terminal.add_css_class("clip-chip");
        conversa.set_group(Some(&terminal));
        modo_linha.append(&conversa);
        modo_linha.append(&terminal);
        corpo.append(&modo_linha);

        let ajuda_modo = gtk::Label::new(None);
        ajuda_modo.add_css_class("clip-muted");
        ajuda_modo.set_wrap(true);
        ajuda_modo.set_xalign(0.0);
        corpo.append(&ajuda_modo);

        let completo_linha = gtk::Box::new(gtk::Orientation::Vertical, 4);
        completo_linha.set_margin_top(6);
        let titulo_completo = gtk::Label::new(None);
        titulo_completo.add_css_class("clip-nome");
        titulo_completo.set_xalign(0.0);
        titulo_completo.set_wrap(true);
        completo_linha.append(&titulo_completo);
        let sub_compl = gtk::Label::new(Some(
            "Mais ferramentas, porém mais lento. Desligado, o agente usa só o necessário e as ferramentas do Clippit.",
        ));
        sub_compl.add_css_class("clip-muted");
        sub_compl.set_wrap(true);
        sub_compl.set_xalign(0.0);
        completo_linha.append(&sub_compl);
        let completo = gtk::Switch::new();
        completo.set_halign(gtk::Align::Start);
        completo.set_margin_top(4);
        completo_linha.append(&completo);
        corpo.append(&completo_linha);

        Rc::new(ControleAgente {
            raiz,
            menu_acesso,
            texto_acesso,
            conversa,
            terminal,
            ajuda_modo,
            completo_linha,
            titulo_completo,
            completo,
            completo_ligado: Rc::new(RefCell::new(false)),
            agente: Rc::new(RefCell::new(None)),
            acesso_escolhido: Rc::new(RefCell::new(ACESSO_INICIAL.to_string())),
            modo_escolhido: Rc::new(RefCell::new(MODO_CONVERSA.to_string())),
            acesso_antes_risco: Rc::new(RefCell::new(String::new())),
            montando: Rc::new(Cell::new(false)),
        })
    }

    pub fn definir(
        &self,
        agente: Option<&Agente>,
        acesso_inicial: &str,
        modo_inicial: &str,
        nome_programa: &str,
    ) {
        *self.agente.borrow_mut() = agente.cloned();
        let mostrar = agente.is_some();
        self.raiz.set_visible(mostrar);
        let Some(ag) = agente else {
            self.completo_linha.set_visible(false);
            return;
        };

        self.titulo_completo.set_text(&format!(
            "Usar também os plugins e MCPs do meu {nome_programa}"
        ));
        self.completo_linha.set_visible(true);
        let ligado = conf::get_bool(CHAVE_AGENTE_COMPLETO, false);
        self.montando.set(true);
        self.completo.set_active(ligado);
        *self.completo_ligado.borrow_mut() = ligado;
        let nomes: Vec<&str> = ag.acessos.iter().map(|a| a.nome.as_str()).collect();
        self.menu_acesso
            .set_model(Some(&gtk::StringList::new(&nomes)));
        let pos = ag
            .acessos
            .iter()
            .position(|a| a.id == acesso_inicial)
            .unwrap_or(0);
        self.menu_acesso.set_selected(pos as u32);
        *self.acesso_escolhido.borrow_mut() = acesso_inicial.to_string();
        *self.acesso_antes_risco.borrow_mut() = acesso_inicial.to_string();

        self.mostrar_descricao_acesso(ag, pos);
        let terminal_vis = ag.terminal;
        if let Some(b) = self.conversa.parent().and_then(|p| p.parent()) {
            b.set_visible(terminal_vis);
        }
        self.ajuda_modo.set_visible(terminal_vis);
        let modo = if terminal_vis && modo_inicial == MODO_TERMINAL {
            MODO_TERMINAL
        } else {
            MODO_CONVERSA
        };
        *self.modo_escolhido.borrow_mut() = modo.to_string();
        self.conversa.set_active(modo == MODO_CONVERSA);
        self.terminal.set_active(modo == MODO_TERMINAL);
        self.atualizar_ajuda_modo(modo);
        self.montando.set(false);
    }

    fn mostrar_descricao_acesso(&self, ag: &Agente, pos: usize) {
        if let Some(a) = ag.acessos.get(pos) {
            self.texto_acesso.set_text(&a.descricao);
            for classe in ["destructive", "error"] {
                self.texto_acesso.remove_css_class(classe);
            }
            if a.risco {
                self.texto_acesso.add_css_class("error");
            }
        }
    }

    fn atualizar_ajuda_modo(&self, modo: &str) {
        let texto = if modo == MODO_TERMINAL {
            "Abre o programa no terminal com a sua pergunta."
        } else {
            "Você vê o que o programa faz e responde às aprovações no chat do Clippit."
        };
        self.ajuda_modo.set_text(texto);
    }

    pub fn acesso(&self) -> String {
        self.acesso_escolhido.borrow().clone()
    }

    pub fn modo(&self) -> String {
        self.modo_escolhido.borrow().clone()
    }

    pub fn agente_completo(&self) -> bool {
        *self.completo_ligado.borrow()
    }

    pub fn ligar(self: &Rc<Self>, ao_mudar: Rc<dyn Fn()>, widget_confirm: gtk::Widget) {
        let fraco = Rc::downgrade(self);
        self.menu_acesso.connect_selected_notify({
            let ao_mudar = ao_mudar.clone();
            let widget = widget_confirm.clone();
            move |menu| {
                let Some(ctrl) = fraco.upgrade() else {
                    return;
                };
                if ctrl.montando.get() {
                    return;
                }
                let pos = menu.selected() as usize;
                let Some(ag) = ctrl.agente.borrow().clone() else {
                    return;
                };
                let Some(acesso) = ag.acessos.get(pos) else {
                    return;
                };
                if acesso.risco {
                    let id_novo = acesso.id.clone();
                    let id_anterior = ctrl.acesso_escolhido.borrow().clone();
                    let pos_anterior = ag
                        .acessos
                        .iter()
                        .position(|a| a.id == id_anterior)
                        .unwrap_or(0);
                    let menu = menu.clone();
                    let ctrl2 = ctrl.clone();
                    let ao_mudar2 = ao_mudar.clone();
                    let parent = widget.root().and_downcast::<gtk::Window>();
                    let dialog = adw::MessageDialog::new(
                        parent.as_ref(),
                        Some("Acesso total?"),
                        Some(
                            "O agente poderá fazer qualquer coisa neste computador sem perguntar. Só use se confiar no que está pedindo.",
                        ),
                    );
                    dialog.add_response("cancelar", "Cancelar");
                    dialog.add_response("ok", "Permitir acesso total");
                    dialog.set_response_appearance("ok", adw::ResponseAppearance::Destructive);
                    dialog.set_default_response(Some("cancelar"));
                    dialog.connect_response(None, move |d, resp| {
                        if resp == "ok" {
                            *ctrl2.acesso_escolhido.borrow_mut() = id_novo.clone();
                            *ctrl2.acesso_antes_risco.borrow_mut() = id_novo.clone();
                            ctrl2.mostrar_descricao_acesso(&ag, pos);
                            ao_mudar2();
                        } else {
                            ctrl2.montando.set(true);
                            menu.set_selected(pos_anterior as u32);
                            ctrl2.mostrar_descricao_acesso(&ag, pos_anterior);
                            ctrl2.montando.set(false);
                        }
                        d.close();
                    });
                    dialog.present();
                    return;
                }
                *ctrl.acesso_escolhido.borrow_mut() = acesso.id.clone();
                *ctrl.acesso_antes_risco.borrow_mut() = acesso.id.clone();
                ctrl.mostrar_descricao_acesso(&ag, pos);
                ao_mudar();
            }
        });

        {
            let fraco = Rc::downgrade(self);
            let modo = MODO_CONVERSA.to_string();
            let ao_mudar = ao_mudar.clone();
            self.conversa.connect_toggled(move |b| {
                if !b.is_active() {
                    return;
                }
                let Some(ctrl) = fraco.upgrade() else {
                    return;
                };
                if ctrl.montando.get() {
                    return;
                }
                *ctrl.modo_escolhido.borrow_mut() = modo.clone();
                ctrl.atualizar_ajuda_modo(&modo);
                ao_mudar();
            });
        }
        {
            let fraco = Rc::downgrade(self);
            let modo = MODO_TERMINAL.to_string();
            let ao_mudar = ao_mudar.clone();
            self.terminal.connect_toggled(move |b| {
                if !b.is_active() {
                    return;
                }
                let Some(ctrl) = fraco.upgrade() else {
                    return;
                };
                if ctrl.montando.get() {
                    return;
                }
                *ctrl.modo_escolhido.borrow_mut() = modo.clone();
                ctrl.atualizar_ajuda_modo(&modo);
                ao_mudar();
            });
        }
        {
            let fraco = Rc::downgrade(self);
            let ao_mudar = ao_mudar.clone();
            self.completo.connect_state_set(move |sw, on| {
                let Some(ctrl) = fraco.upgrade() else {
                    return gtk::glib::Propagation::Proceed;
                };
                if ctrl.montando.get() {
                    return gtk::glib::Propagation::Proceed;
                }
                *ctrl.completo_ligado.borrow_mut() = on;
                sw.set_active(on);
                ao_mudar();
                gtk::glib::Propagation::Stop
            });
        }
    }
}

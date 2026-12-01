//! Estado da interface e ações da página Cofre.

use super::ipc::ClienteCofre;
use super::logic::{FaseCofre, Geracao};
use gtk::prelude::*;
use libadwaita as adw;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

pub(super) struct LinhaItem {
    linha: adw::ActionRow,
    resumo: String,
    btn_revelar: gtk::Button,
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
    linha_import_estado: adw::ActionRow,
    grupos_conteudo: Vec<gtk::Widget>,
    linhas_item: RefCell<HashMap<String, LinhaItem>>,
    timer_revelar: Rc<RefCell<Option<gtk::glib::SourceId>>>,
    ger_estado: Geracao,
    ger_revelar: Geracao,
}

mod candidatos;
mod estado;
mod fluxo;
mod itens;
mod senha_backup;

pub(super) fn limpar_lista(lista: &gtk::ListBox) {
    while let Some(row) = lista.row_at_index(0) {
        lista.remove(&row);
    }
}

impl ContextoUi {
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
        linha_import_estado: adw::ActionRow,
        grupos_conteudo: Vec<gtk::Widget>,
        btn_guardar: gtk::Button,
        btn_troca: gtk::Button,
        btn_exp: gtk::Button,
        btn_import_estado: gtk::Button,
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
            linha_import_estado: linha_import_estado.clone(),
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
            btn_import_estado.connect_clicked(move |b| ctx.importar(b));
        }

        ctx
    }
}

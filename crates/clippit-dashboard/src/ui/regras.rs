//! Página Regras ao copiar (contrato C11).

use super::janela_de_cima;
use super::regras_form::{formatar_erro, formatar_resumo_regra, indice_tipo_opcao, tipo_de_indice};
use adw::prelude::*;
use clippit_core::rules::{
    acoes_de_regra, adicionar_sugestoes, aplicar, arquivo_regras_path, gravar_arquivo,
    partes_resumo, pode_adicionar_regra, regra_com_acoes, reordenar, sugestoes_desligadas,
    tentar_ler, validar_regex_campo, validar_regex_substituir, validar_regra, AcoesForm,
    ArquivoRegras, EntradaCopia, FazerToml, LeituraRegras, MotorRegras, MoverDirecao, QuandoToml,
    RegraToml, MAX_TEXTO_TESTE,
};
use gtk::prelude::*;
use libadwaita as adw;
use rust_i18n::t;
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

#[derive(Clone)]
struct EstadoPagina {
    arq: ArquivoRegras,
    /// Arquivo no disco está corrompido: exige confirmação antes da primeira gravação.
    disco_invalido: bool,
    disco_invalido_msg: Option<String>,
}

impl EstadoPagina {
    fn carregar(path: &Path) -> Self {
        match tentar_ler(path) {
            LeituraRegras::Ausente => Self {
                arq: ArquivoRegras::default(),
                disco_invalido: false,
                disco_invalido_msg: None,
            },
            LeituraRegras::Ok(arq) => Self {
                arq,
                disco_invalido: false,
                disco_invalido_msg: None,
            },
            LeituraRegras::ErroLeitura(e) | LeituraRegras::ErroParse(e) => Self {
                arq: ArquivoRegras::default(),
                disco_invalido: true,
                disco_invalido_msg: Some(e),
            },
        }
    }
}

fn path_regras() -> PathBuf {
    arquivo_regras_path()
}

fn validar_arquivo(arq: &ArquivoRegras) -> Result<(), String> {
    if arq.regra.len() > 100 {
        return Err(t!("rules.limit_rules").to_string());
    }
    for regra in &arq.regra {
        let erros = validar_regra(regra);
        if let Some(e) = erros.into_iter().next() {
            return Err(formatar_erro(&e));
        }
    }
    Ok(())
}

fn gravar_estado(
    path: &Rc<PathBuf>,
    est: &EstadoPagina,
    substituir_confirmado: bool,
) -> Result<(), String> {
    if est.disco_invalido && !substituir_confirmado {
        return Err(t!(
            "rules.read_error",
            detail = est.disco_invalido_msg.as_deref().unwrap_or("")
        )
        .to_string());
    }
    validar_arquivo(&est.arq)?;
    gravar_arquivo(path, &est.arq).map_err(|e| t!("rules.save_error", detail = e).to_string())
}

fn mostrar_erro_ler(est: &EstadoPagina, aviso: &gtk::Label) {
    if est.disco_invalido {
        let det = est.disco_invalido_msg.as_deref().unwrap_or("TOML");
        aviso.set_text(&t!("rules.read_error", detail = det));
        aviso.set_visible(true);
    } else {
        aviso.set_visible(false);
    }
}

/// Aplica `mudanca` numa cópia do estado, grava o arquivo e só então adota a cópia.
///
/// Se a gravação falhar (disco cheio, sem permissão, arquivo ilegível ainda sem confirmação), o estado em
/// memória fica como estava: a lista continua igual ao que está no disco e tentar de novo não repete a mudança.
fn aplicar_e_gravar(
    path: &Rc<PathBuf>,
    estado: &Rc<RefCell<EstadoPagina>>,
    substituir_confirmado: bool,
    mudanca: impl FnOnce(&mut ArquivoRegras),
) -> Result<(), String> {
    let mut novo = estado.borrow().clone();
    mudanca(&mut novo.arq);
    gravar_estado(path, &novo, substituir_confirmado)?;
    // O arquivo agora é um TOML válido, escrito por nós.
    novo.disco_invalido = false;
    novo.disco_invalido_msg = None;
    *estado.borrow_mut() = novo;
    Ok(())
}

/// Redesenha a lista a partir do estado (se a gravação falhou, é o de antes e o interruptor volta ao lugar) e só
/// depois mostra o erro: `redesenhar_lista` esconde o aviso anterior e apagaria a mensagem recém-criada.
fn depois_de_gravar(
    resultado: Result<(), String>,
    lista: &gtk::ListBox,
    err: &gtk::Label,
    path: &Rc<PathBuf>,
    estado: &Rc<RefCell<EstadoPagina>>,
    substituir_ok: &Rc<RefCell<bool>>,
    aviso_disco: &gtk::Label,
) {
    {
        let st = estado.borrow();
        mostrar_erro_ler(&st, aviso_disco);
        redesenhar_lista(lista, &st, err, path, estado, substituir_ok, aviso_disco);
    }
    if let Err(e) = resultado {
        err.set_text(&e);
        err.set_visible(true);
    }
}

#[allow(clippy::too_many_arguments)]
fn redesenhar_lista(
    lista: &gtk::ListBox,
    est: &EstadoPagina,
    err: &gtk::Label,
    path: &Rc<PathBuf>,
    estado: &Rc<RefCell<EstadoPagina>>,
    substituir_ok: &Rc<RefCell<bool>>,
    aviso_disco: &gtk::Label,
) {
    while let Some(row) = lista.row_at_index(0) {
        lista.remove(&row);
    }
    err.set_visible(false);
    let arq = &est.arq;
    if arq.regra.is_empty() {
        let row = adw::ActionRow::new();
        row.set_title(&t!("rules.empty_title"));
        row.set_subtitle(&t!("rules.empty_desc"));
        row.set_activatable(false);
        lista.append(&row);
        return;
    }
    for (i, regra) in arq.regra.iter().enumerate() {
        let partes = partes_resumo(regra);
        let resumo = formatar_resumo_regra(regra, &partes);
        let row = adw::ActionRow::new();
        row.set_title(&regra.nome);
        row.set_subtitle(&resumo);

        let sw = gtk::Switch::new();
        sw.set_active(regra.ativa);
        sw.set_valign(gtk::Align::Center);
        let idx = i;
        let lista_c = lista.clone();
        let err_c = err.clone();
        let path_c = path.clone();
        let estado_c = estado.clone();
        let sub_ok = substituir_ok.clone();
        let aviso_c = aviso_disco.clone();
        sw.connect_active_notify(move |s| {
            let ativa = s.is_active();
            let resultado = aplicar_e_gravar(&path_c, &estado_c, *sub_ok.borrow(), |arq| {
                if let Some(a) = arq.regra.get_mut(idx) {
                    a.ativa = ativa;
                }
            });
            depois_de_gravar(
                resultado, &lista_c, &err_c, &path_c, &estado_c, &sub_ok, &aviso_c,
            );
        });
        row.add_suffix(&sw);

        let del = gtk::Button::from_icon_name("user-trash-symbolic");
        del.set_valign(gtk::Align::Center);
        let lista_d = lista.clone();
        let err_d = err.clone();
        let path_d = path.clone();
        let estado_d = estado.clone();
        let sub_d = substituir_ok.clone();
        let aviso_d = aviso_disco.clone();
        let nome_del = regra.nome.clone();
        del.connect_clicked(move |b| {
            let parent = janela_de_cima(b);
            let dialog = adw::MessageDialog::new(
                parent.as_ref(),
                Some(&t!("rules.delete_confirm_title")),
                Some(&t!("rules.delete_confirm_body", name = nome_del)),
            );
            dialog.add_response("cancel", &t!("rules.cancel"));
            dialog.add_response("ok", &t!("rules.delete"));
            dialog.set_response_appearance("ok", adw::ResponseAppearance::Destructive);
            let lista_i = lista_d.clone();
            let err_i = err_d.clone();
            let path_i = path_d.clone();
            let estado_i = estado_d.clone();
            let sub_i = sub_d.clone();
            let aviso_i = aviso_d.clone();
            dialog.connect_response(None, move |_, r| {
                if r != "ok" {
                    return;
                }
                let resultado = aplicar_e_gravar(&path_i, &estado_i, *sub_i.borrow(), |arq| {
                    if idx < arq.regra.len() {
                        arq.regra.remove(idx);
                    }
                });
                depois_de_gravar(
                    resultado, &lista_i, &err_i, &path_i, &estado_i, &sub_i, &aviso_i,
                );
            });
            dialog.present();
        });
        row.add_suffix(&del);

        let up = gtk::Button::from_icon_name("go-up-symbolic");
        up.set_sensitive(i > 0);
        up.set_valign(gtk::Align::Center);
        let lista_u = lista.clone();
        let err_u = err.clone();
        let path_u = path.clone();
        let estado_u = estado.clone();
        let sub_u = substituir_ok.clone();
        let aviso_u = aviso_disco.clone();
        up.connect_clicked(move |_| {
            let resultado = aplicar_e_gravar(&path_u, &estado_u, *sub_u.borrow(), |arq| {
                reordenar(&mut arq.regra, idx, MoverDirecao::Cima);
            });
            depois_de_gravar(
                resultado, &lista_u, &err_u, &path_u, &estado_u, &sub_u, &aviso_u,
            );
        });
        row.add_suffix(&up);

        let down = gtk::Button::from_icon_name("go-down-symbolic");
        down.set_sensitive(i + 1 < arq.regra.len());
        down.set_valign(gtk::Align::Center);
        let lista_dn = lista.clone();
        let err_dn = err.clone();
        let path_dn = path.clone();
        let estado_dn = estado.clone();
        let sub_dn = substituir_ok.clone();
        let aviso_dn = aviso_disco.clone();
        down.connect_clicked(move |_| {
            let resultado = aplicar_e_gravar(&path_dn, &estado_dn, *sub_dn.borrow(), |arq| {
                reordenar(&mut arq.regra, idx, MoverDirecao::Baixo);
            });
            depois_de_gravar(
                resultado, &lista_dn, &err_dn, &path_dn, &estado_dn, &sub_dn, &aviso_dn,
            );
        });
        row.add_suffix(&down);

        let edit = gtk::Button::from_icon_name("document-edit-symbolic");
        edit.set_valign(gtk::Align::Center);
        let estado_e = estado.clone();
        let path_e = path.clone();
        let lista_e = lista.clone();
        let err_e = err.clone();
        let sub_e = substituir_ok.clone();
        let aviso_e = aviso_disco.clone();
        edit.connect_clicked(move |b| {
            abrir_editor(
                b,
                Some(idx),
                &estado_e,
                &path_e,
                &lista_e,
                &err_e,
                &sub_e,
                &aviso_e,
            );
        });
        row.add_suffix(&edit);

        lista.append(&row);
    }
}

pub fn create_page() -> gtk::Widget {
    let path = Rc::new(path_regras());
    let estado = Rc::new(RefCell::new(EstadoPagina::carregar(&path)));
    let substituir_ok = Rc::new(RefCell::new(false));

    let page = adw::PreferencesPage::new();

    let intro = adw::PreferencesGroup::new();
    intro.set_title(&t!("rules.page_title"));
    intro.set_description(Some(&t!("rules.page_desc")));

    let aviso = gtk::Label::new(Some(&t!("rules.clipboard_notice")));
    aviso.set_wrap(true);
    aviso.set_xalign(0.0);
    aviso.set_margin_start(18);
    aviso.set_margin_end(18);
    aviso.add_css_class("dim-label");
    intro.add(&aviso);

    let err_lbl = gtk::Label::new(None);
    err_lbl.add_css_class("error");
    err_lbl.set_wrap(true);
    err_lbl.set_visible(false);
    err_lbl.set_xalign(0.0);
    err_lbl.set_margin_start(18);
    err_lbl.set_margin_end(18);
    intro.add(&err_lbl);

    let aviso_disco = gtk::Label::new(None);
    aviso_disco.set_wrap(true);
    aviso_disco.add_css_class("warning");
    aviso_disco.set_visible(false);
    aviso_disco.set_xalign(0.0);
    aviso_disco.set_margin_start(18);
    aviso_disco.set_margin_end(18);
    intro.add(&aviso_disco);

    page.add(&intro);

    let lista_grp = adw::PreferencesGroup::new();
    lista_grp.set_title(&t!("rules.group_list"));
    let lista = gtk::ListBox::new();
    lista.add_css_class("boxed-list");
    lista.set_selection_mode(gtk::SelectionMode::None);
    lista_grp.add(&lista);
    page.add(&lista_grp);

    let barra = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    barra.set_margin_start(18);
    barra.set_margin_end(18);
    barra.set_margin_top(6);
    let btn_nova = gtk::Button::with_label(&t!("rules.btn_new"));
    let btn_sug = gtk::Button::with_label(&t!("rules.btn_suggestions"));
    let btn_test = gtk::Button::with_label(&t!("rules.btn_test"));
    btn_nova.add_css_class("suggested-action");
    barra.append(&btn_nova);
    barra.append(&btn_sug);
    barra.append(&btn_test);
    intro.add(&barra);

    mostrar_erro_ler(&estado.borrow(), &aviso_disco);
    redesenhar_lista(
        &lista,
        &estado.borrow(),
        &err_lbl,
        &path,
        &estado,
        &substituir_ok,
        &aviso_disco,
    );

    let estado_n = estado.clone();
    let path_n = path.clone();
    let lista_n = lista.clone();
    let err_n = err_lbl.clone();
    let sub_n = substituir_ok.clone();
    let aviso_n = aviso_disco.clone();
    btn_nova.connect_clicked(move |b| {
        let st = estado_n.borrow();
        if !pode_adicionar_regra(st.arq.regra.len()) {
            err_n.set_text(&t!("rules.limit_rules"));
            err_n.set_visible(true);
            return;
        }
        drop(st);
        abrir_editor(
            b, None, &estado_n, &path_n, &lista_n, &err_n, &sub_n, &aviso_n,
        );
    });

    let estado_s = estado.clone();
    let path_s = path.clone();
    let lista_s = lista.clone();
    let err_s = err_lbl.clone();
    let sub_s = substituir_ok.clone();
    let aviso_s = aviso_disco.clone();
    btn_sug.connect_clicked(move |_| {
        let resultado = aplicar_e_gravar(&path_s, &estado_s, *sub_s.borrow(), |arq| {
            adicionar_sugestoes(arq, sugestoes_desligadas())
        });
        depois_de_gravar(
            resultado, &lista_s, &err_s, &path_s, &estado_s, &sub_s, &aviso_s,
        );
    });

    btn_test.connect_clicked(move |b| {
        if let Some(win) = janela_de_cima(b) {
            abrir_teste(&win, &estado);
        }
    });

    page.upcast()
}

#[allow(clippy::too_many_arguments)]
fn salvar_apos_edicao(
    novo: bool,
    indice: Option<usize>,
    r: RegraToml,
    estado: &Rc<RefCell<EstadoPagina>>,
    path: &Rc<PathBuf>,
    substituir_ok: &Rc<RefCell<bool>>,
    dialog: &gtk::Window,
    lista: &gtk::ListBox,
    err_global: &gtk::Label,
    aviso_disco: &gtk::Label,
    err_local: &gtk::Label,
) {
    // Trabalha numa cópia: se a gravação falhar, o estado da página não ganha a regra e salvar de novo
    // (depois de liberar espaço, por exemplo) não a duplica.
    let mut st = estado.borrow().clone();
    if novo {
        if !pode_adicionar_regra(st.arq.regra.len()) {
            err_local.set_text(&t!("rules.limit_rules"));
            err_local.set_visible(true);
            return;
        }
        st.arq.regra.push(r);
    } else if let Some(i) = indice {
        if let Some(slot) = st.arq.regra.get_mut(i) {
            let ativa = slot.ativa;
            let mut regra = r;
            regra.ativa = ativa;
            *slot = regra;
        }
    }
    let confirma = *substituir_ok.borrow();
    if st.disco_invalido && !confirma {
        err_local.set_text(&t!("rules.replace_file_body"));
        err_local.set_visible(true);
        return;
    }
    // Substituir o arquivo ilegível já foi confirmado: depois de gravar ele passa a ser um TOML válido nosso.
    st.disco_invalido = false;
    st.disco_invalido_msg = None;
    match gravar_estado(path, &st, true) {
        Ok(()) => {
            *estado.borrow_mut() = st;
            *substituir_ok.borrow_mut() = true;
            dialog.close();
            let st = estado.borrow();
            mostrar_erro_ler(&st, aviso_disco);
            redesenhar_lista(
                lista,
                &st,
                err_global,
                path,
                estado,
                substituir_ok,
                aviso_disco,
            );
        }
        Err(e) => {
            err_local.set_text(&e);
            err_local.set_visible(true);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn abrir_editor(
    widget: &impl IsA<gtk::Widget>,
    indice: Option<usize>,
    estado: &Rc<RefCell<EstadoPagina>>,
    path: &Rc<PathBuf>,
    lista: &gtk::ListBox,
    err_global: &gtk::Label,
    substituir_ok: &Rc<RefCell<bool>>,
    aviso_disco: &gtk::Label,
) {
    let parent = janela_de_cima(widget);
    let rascunho = match indice {
        Some(i) => estado
            .borrow()
            .arq
            .regra
            .get(i)
            .cloned()
            .unwrap_or_else(|| RegraToml {
                nome: String::new(),
                ativa: true,
                reescrever: false,
                quando: QuandoToml::default(),
                fazer: vec![],
                de: String::new(),
                para: String::new(),
            }),
        None => RegraToml {
            nome: t!("rules.new_rule_default_name").to_string(),
            ativa: true,
            reescrever: false,
            quando: QuandoToml::default(),
            fazer: vec![FazerToml::Nome("aparar".into())],
            de: String::new(),
            para: String::new(),
        },
    };
    let novo = indice.is_none();

    let titulo = if novo {
        t!("rules.edit_title_new").to_string()
    } else {
        t!("rules.edit_title_edit").to_string()
    };
    let dialog = gtk::Window::builder()
        .modal(true)
        .default_width(640)
        .default_height(620)
        .build();
    dialog.set_title(Some(&titulo));
    if let Some(p) = parent.as_ref() {
        dialog.set_transient_for(Some(p));
    }

    let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
    let header = adw::HeaderBar::new();
    let btn_save = gtk::Button::with_label(&t!("rules.save"));
    btn_save.add_css_class("suggested-action");
    header.pack_end(&btn_save);
    root.append(&header);

    let scroll = gtk::ScrolledWindow::builder()
        .vexpand(true)
        .margin_top(6)
        .margin_bottom(6)
        .build();

    let content = gtk::Box::new(gtk::Orientation::Vertical, 12);
    content.set_margin_start(18);
    content.set_margin_end(18);

    let err_local = gtk::Label::new(None);
    err_local.set_wrap(true);
    err_local.add_css_class("error");
    err_local.set_visible(false);
    err_local.set_xalign(0.0);
    content.append(&err_local);

    let grp_nome = adw::PreferencesGroup::new();
    let row_nome = adw::EntryRow::new();
    row_nome.set_title(&t!("rules.field_name"));
    row_nome.set_text(&rascunho.nome);
    grp_nome.add(&row_nome);
    content.append(&grp_nome);

    let grp_quando = adw::PreferencesGroup::new();
    grp_quando.set_title(&t!("rules.group_when"));
    let row_app = adw::EntryRow::new();
    row_app.set_title(&t!("rules.field_app"));
    row_app.set_text(&rascunho.quando.app);
    row_app.set_show_apply_button(false);
    grp_quando.add(&row_app);

    let row_tipo = adw::ComboRow::new();
    let tipos = gtk::StringList::new(&[
        &t!("rules.type_any"),
        &t!("rules.type_text"),
        &t!("rules.type_url"),
        &t!("rules.type_email"),
        &t!("rules.type_color"),
        &t!("rules.type_code"),
        &t!("rules.type_path"),
    ]);
    row_tipo.set_model(Some(&tipos));
    row_tipo.set_title(&t!("rules.field_type"));
    row_tipo.set_selected(indice_tipo_opcao(&rascunho.quando.tipo));
    grp_quando.add(&row_tipo);

    let row_contem = adw::EntryRow::new();
    row_contem.set_title(&t!("rules.field_contains"));
    row_contem.set_text(&rascunho.quando.contem);
    grp_quando.add(&row_contem);

    let row_regex = adw::EntryRow::new();
    row_regex.set_title(&t!("rules.field_regex"));
    row_regex.set_text(&rascunho.quando.regex);
    grp_quando.add(&row_regex);

    let regex_err = gtk::Label::new(None);
    regex_err.set_wrap(true);
    regex_err.add_css_class("error");
    regex_err.set_visible(false);
    regex_err.set_xalign(0.0);
    grp_quando.add(&regex_err);
    content.append(&grp_quando);

    let grp_acoes = adw::PreferencesGroup::new();
    grp_acoes.set_title(&t!("rules.group_actions"));

    let acoes = acoes_de_regra(&rascunho);

    fn acao_row(
        title: &str,
        subtitle: &str,
        ativo: bool,
        grp: &adw::PreferencesGroup,
    ) -> gtk::Switch {
        let row = adw::ActionRow::new();
        row.set_title(title);
        row.set_subtitle(subtitle);
        let sw = gtk::Switch::new();
        sw.set_active(ativo);
        sw.set_valign(gtk::Align::Center);
        row.add_suffix(&sw);
        row.set_activatable_widget(Some(&sw));
        grp.add(&row);
        sw
    }

    let sw_ignorar = acao_row(
        &t!("rules.action_ignore"),
        &t!("rules.action_ignore_desc"),
        acoes.ignorar,
        &grp_acoes,
    );
    let sw_limpar = acao_row(
        &t!("rules.action_clean_url"),
        &t!("rules.action_clean_url_desc"),
        acoes.limpar_url,
        &grp_acoes,
    );
    let sw_aparar = acao_row(
        &t!("rules.action_trim"),
        &t!("rules.action_trim_desc"),
        acoes.aparar,
        &grp_acoes,
    );
    let sw_subst = acao_row(
        &t!("rules.action_replace"),
        &t!("rules.action_replace_desc"),
        acoes.substituir,
        &grp_acoes,
    );
    let sw_fixar = acao_row(
        &t!("rules.action_pin"),
        &t!("rules.action_pin_desc"),
        acoes.fixar,
        &grp_acoes,
    );

    let hint_ignorar = gtk::Label::new(Some(&t!("rules.ignore_blocks_hint")));
    hint_ignorar.set_wrap(true);
    hint_ignorar.set_xalign(0.0);
    hint_ignorar.add_css_class("dim-label");
    hint_ignorar.set_visible(acoes.ignorar);
    grp_acoes.add(&hint_ignorar);

    let grp_subst = adw::PreferencesGroup::new();
    let row_de = adw::EntryRow::new();
    row_de.set_title(&t!("rules.field_replace_from"));
    row_de.set_text(&rascunho.de);
    grp_subst.add(&row_de);
    let row_para = adw::EntryRow::new();
    row_para.set_title(&t!("rules.field_replace_to"));
    row_para.set_text(&rascunho.para);
    grp_subst.add(&row_para);
    let subst_err = gtk::Label::new(None);
    subst_err.set_wrap(true);
    subst_err.add_css_class("error");
    subst_err.set_visible(false);
    subst_err.set_xalign(0.0);
    grp_subst.add(&subst_err);
    grp_subst.set_visible(acoes.substituir);
    content.append(&grp_acoes);
    content.append(&grp_subst);

    scroll.set_child(Some(&content));
    root.append(&scroll);
    dialog.set_child(Some(&root));

    fn le_acoes(
        sw_ignorar: &gtk::Switch,
        sw_limpar: &gtk::Switch,
        sw_aparar: &gtk::Switch,
        sw_subst: &gtk::Switch,
        sw_fixar: &gtk::Switch,
    ) -> AcoesForm {
        AcoesForm {
            ignorar: sw_ignorar.is_active(),
            limpar_url: sw_limpar.is_active(),
            aparar: sw_aparar.is_active(),
            substituir: sw_subst.is_active(),
            fixar: sw_fixar.is_active(),
        }
    }

    fn aplicar_estado_acoes(
        acoes: &AcoesForm,
        sw_limpar: &gtk::Switch,
        sw_aparar: &gtk::Switch,
        sw_subst: &gtk::Switch,
        sw_fixar: &gtk::Switch,
        grp_subst: &adw::PreferencesGroup,
        hint: &gtk::Label,
    ) {
        let bloqueado = acoes.ignorar;
        for sw in [sw_limpar, sw_aparar, sw_subst, sw_fixar] {
            sw.set_sensitive(!bloqueado);
            if bloqueado {
                sw.set_active(false);
            }
        }
        grp_subst.set_visible(acoes.substituir && !bloqueado);
        hint.set_visible(bloqueado);
    }

    fn montar_rascunho(
        row_nome: &adw::EntryRow,
        row_app: &adw::EntryRow,
        row_tipo: &adw::ComboRow,
        row_contem: &adw::EntryRow,
        row_regex: &adw::EntryRow,
        row_de: &adw::EntryRow,
        row_para: &adw::EntryRow,
        base: &RegraToml,
        acoes: &AcoesForm,
    ) -> RegraToml {
        let mut r = base.clone();
        r.nome = row_nome.text().to_string();
        r.quando.app = row_app.text().to_string();
        r.quando.tipo = tipo_de_indice(row_tipo.selected());
        r.quando.contem = row_contem.text().to_string();
        r.quando.regex = row_regex.text().to_string();
        r = regra_com_acoes(&r, acoes);
        if acoes.substituir {
            r.de = row_de.text().to_string();
            r.para = row_para.text().to_string();
        }
        r
    }

    fn atualizar_validacao(
        rascunho: &RegraToml,
        btn_save: &gtk::Button,
        err_local: &gtk::Label,
        regex_err: &gtk::Label,
        subst_err: &gtk::Label,
        row_regex: &adw::EntryRow,
        row_de: &adw::EntryRow,
        acoes: &AcoesForm,
    ) {
        regex_err.set_visible(false);
        subst_err.set_visible(false);
        err_local.set_visible(false);
        if let Some(e) = validar_regex_campo(&row_regex.text()) {
            regex_err.set_text(&formatar_erro(&e));
            regex_err.set_visible(true);
        }
        if acoes.substituir {
            if let Some(e) = validar_regex_substituir(&row_de.text()) {
                subst_err.set_text(&formatar_erro(&e));
                subst_err.set_visible(true);
            }
        }
        let erros = validar_regra(rascunho);
        let bloqueia = !erros.is_empty()
            || regex_err.is_visible()
            || (acoes.substituir && subst_err.is_visible());
        btn_save.set_sensitive(!bloqueia);
        if let Some(e) = erros.first() {
            err_local.set_text(&formatar_erro(e));
            err_local.set_visible(true);
        }
    }

    {
        let btn_save = btn_save.clone();
        let err_local = err_local.clone();
        let regex_err = regex_err.clone();
        let subst_err = subst_err.clone();
        let row_nome = row_nome.clone();
        let row_app = row_app.clone();
        let row_tipo = row_tipo.clone();
        let row_contem = row_contem.clone();
        let row_regex = row_regex.clone();
        let row_de = row_de.clone();
        let row_para = row_para.clone();
        let sw_ignorar_v = sw_ignorar.clone();
        let sw_limpar_v = sw_limpar.clone();
        let sw_aparar_v = sw_aparar.clone();
        let sw_subst_v = sw_subst.clone();
        let sw_fixar_v = sw_fixar.clone();
        let grp_subst_v = grp_subst.clone();
        let hint_ignorar_v = hint_ignorar.clone();
        let row_nome_v = row_nome.clone();
        let row_app_v = row_app.clone();
        let row_tipo_v = row_tipo.clone();
        let row_contem_v = row_contem.clone();
        let row_regex_v = row_regex.clone();
        let row_de_v = row_de.clone();
        let row_para_v = row_para.clone();
        let btn_save_v = btn_save.clone();
        let err_local_v = err_local.clone();
        let regex_err_v = regex_err.clone();
        let subst_err_v = subst_err.clone();
        let base = rascunho.clone();
        let refresh = move || {
            let acoes = le_acoes(
                &sw_ignorar_v,
                &sw_limpar_v,
                &sw_aparar_v,
                &sw_subst_v,
                &sw_fixar_v,
            );
            aplicar_estado_acoes(
                &acoes,
                &sw_limpar_v,
                &sw_aparar_v,
                &sw_subst_v,
                &sw_fixar_v,
                &grp_subst_v,
                &hint_ignorar_v,
            );
            let r = montar_rascunho(
                &row_nome_v,
                &row_app_v,
                &row_tipo_v,
                &row_contem_v,
                &row_regex_v,
                &row_de_v,
                &row_para_v,
                &base,
                &acoes,
            );
            atualizar_validacao(
                &r,
                &btn_save_v,
                &err_local_v,
                &regex_err_v,
                &subst_err_v,
                &row_regex_v,
                &row_de_v,
                &acoes,
            );
        };
        for w in [
            sw_ignorar.clone(),
            sw_limpar.clone(),
            sw_aparar.clone(),
            sw_subst.clone(),
            sw_fixar.clone(),
        ] {
            let refresh = refresh.clone();
            w.connect_active_notify(move |_| refresh());
        }
        for row in [
            row_nome.clone(),
            row_app.clone(),
            row_contem.clone(),
            row_regex.clone(),
            row_de.clone(),
            row_para.clone(),
        ] {
            let refresh = refresh.clone();
            row.connect_changed(move |_| refresh());
        }
        {
            let refresh = refresh.clone();
            row_tipo.connect_notify_local(Some("selected"), move |_, _| refresh());
        }
        refresh();
    }

    let estado_c = estado.clone();
    let path_c = path.clone();
    let lista_c = lista.clone();
    let err_g = err_global.clone();
    let sub_c = substituir_ok.clone();
    let aviso_c = aviso_disco.clone();
    let dialog_c = dialog.clone();
    let parent_save = parent.clone();
    let err_loc = err_local.clone();

    let sw_i = sw_ignorar.clone();
    let sw_l = sw_limpar.clone();
    let sw_a = sw_aparar.clone();
    let sw_s = sw_subst.clone();
    let sw_f = sw_fixar.clone();
    let rn = row_nome.clone();
    let ra = row_app.clone();
    let rt = row_tipo.clone();
    let rc = row_contem.clone();
    let rrx = row_regex.clone();
    let rd = row_de.clone();
    let rp = row_para.clone();

    btn_save.connect_clicked(move |_| {
        let acoes = le_acoes(&sw_i, &sw_l, &sw_a, &sw_s, &sw_f);
        let r = montar_rascunho(&rn, &ra, &rt, &rc, &rrx, &rd, &rp, &rascunho, &acoes);
        let erros = validar_regra(&r);
        if !erros.is_empty() {
            err_loc.set_text(&formatar_erro(&erros[0]));
            err_loc.set_visible(true);
            return;
        }
        let precisa_confirmar = estado_c.borrow().disco_invalido && !*sub_c.borrow();
        if precisa_confirmar {
            let confirm = adw::MessageDialog::new(
                parent_save.as_ref(),
                Some(&t!("rules.replace_file_title")),
                Some(&t!("rules.replace_file_body")),
            );
            confirm.add_response("cancel", &t!("rules.cancel"));
            confirm.add_response("ok", &t!("rules.replace"));
            confirm.set_response_appearance("ok", adw::ResponseAppearance::Destructive);
            let estado_x = estado_c.clone();
            let path_x = path_c.clone();
            let sub_x = sub_c.clone();
            let dlg_x = dialog_c.clone();
            let lista_x = lista_c.clone();
            let err_gx = err_g.clone();
            let aviso_x = aviso_c.clone();
            let err_lx = err_loc.clone();
            let regra_confirmar = r.clone();
            confirm.connect_response(None, move |_, resp| {
                if resp != "ok" {
                    return;
                }
                *sub_x.borrow_mut() = true;
                salvar_apos_edicao(
                    novo,
                    indice,
                    regra_confirmar.clone(),
                    &estado_x,
                    &path_x,
                    &sub_x,
                    &dlg_x,
                    &lista_x,
                    &err_gx,
                    &aviso_x,
                    &err_lx,
                );
            });
            confirm.present();
            return;
        }
        salvar_apos_edicao(
            novo, indice, r, &estado_c, &path_c, &sub_c, &dialog_c, &lista_c, &err_g, &aviso_c,
            &err_loc,
        );
    });

    dialog.present();
}

fn rodar_teste(entrada: &gtk::TextView, app: &gtk::Entry, res: &gtk::Label, estado: &EstadoPagina) {
    let buf = entrada.buffer();
    let (start, end) = buf.bounds();
    let texto = buf.text(&start, &end, true).to_string();
    if texto.chars().count() > MAX_TEXTO_TESTE {
        res.set_text(&t!("rules.test_too_long", max = MAX_TEXTO_TESTE));
        return;
    }
    let app_t = app.text().to_string();
    let motor = MotorRegras::from_arquivo(estado.arq.clone()).0;
    let r = aplicar(
        &motor,
        EntradaCopia {
            texto: &texto,
            app_id: &app_t,
            wm_class: &app_t,
        },
    );
    if r.regras_aplicadas.is_empty() {
        res.set_text(&t!("rules.test_no_match"));
        return;
    }
    let nomes = r.regras_aplicadas.join(", ");
    if r.ignorar {
        res.set_text(&format!(
            "{}\n{}",
            t!("rules.test_matched", names = nomes),
            t!("rules.test_ignored")
        ));
    } else {
        res.set_text(&format!(
            "{}\n{}\n{}",
            t!("rules.test_matched", names = nomes),
            t!("rules.test_result"),
            r.texto_final
        ));
    }
}

fn abrir_teste(parent: &gtk::Window, estado: &Rc<RefCell<EstadoPagina>>) {
    let dlg = gtk::Window::builder()
        .modal(true)
        .transient_for(parent)
        .default_width(560)
        .default_height(480)
        .build();
    dlg.set_title(Some(&t!("rules.test_title")));

    let root = gtk::Box::new(gtk::Orientation::Vertical, 8);
    root.set_margin_top(12);
    root.set_margin_bottom(12);
    root.set_margin_start(18);
    root.set_margin_end(18);

    let intro = gtk::Label::new(Some(&t!("rules.test_intro")));
    intro.set_wrap(true);
    intro.set_xalign(0.0);
    root.append(&intro);

    let app = gtk::Entry::new();
    app.set_placeholder_text(Some(&t!("rules.test_app_hint")));
    root.append(&app);

    let entrada = gtk::TextView::new();
    entrada.set_height_request(140);
    entrada.set_wrap_mode(gtk::WrapMode::Word);
    let scroll_in = gtk::ScrolledWindow::new();
    scroll_in.set_child(Some(&entrada));
    root.append(&scroll_in);

    let res = gtk::Label::new(None);
    res.set_wrap(true);
    res.set_xalign(0.0);
    res.set_selectable(true);
    res.add_css_class("monospace");
    root.append(&res);

    dlg.set_child(Some(&root));

    rodar_teste(&entrada, &app, &res, &estado.borrow());
    {
        let buf = entrada.buffer();
        let app_c = app.clone();
        let res_c = res.clone();
        let entrada_b = entrada.clone();
        let estado_b = estado.clone();
        buf.connect_changed(move |_| {
            rodar_teste(&entrada_b, &app_c, &res_c, &estado_b.borrow());
        });
        let entrada_a = entrada.clone();
        let app_h = app.clone();
        let res_a = res.clone();
        let estado_a = estado.clone();
        app.connect_changed(move |_| {
            rodar_teste(&entrada_a, &app_h, &res_a, &estado_a.borrow());
        });
    }
    dlg.present();
}

#[cfg(test)]
mod testes {
    use super::*;

    fn regra(nome: &str) -> RegraToml {
        RegraToml {
            nome: nome.to_string(),
            ativa: true,
            reescrever: false,
            quando: QuandoToml::default(),
            fazer: vec![FazerToml::Nome("aparar".to_string())],
            de: String::new(),
            para: String::new(),
        }
    }

    fn pasta(nome: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!(
            "clippit-regras-ui-{nome}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    fn estado_com(regras: &[&str]) -> Rc<RefCell<EstadoPagina>> {
        let arq = ArquivoRegras {
            regra: regras.iter().map(|n| regra(n)).collect(),
        };
        Rc::new(RefCell::new(EstadoPagina {
            arq,
            disco_invalido: false,
            disco_invalido_msg: None,
        }))
    }

    fn nomes(estado: &Rc<RefCell<EstadoPagina>>) -> Vec<String> {
        estado
            .borrow()
            .arq
            .regra
            .iter()
            .map(|r| r.nome.clone())
            .collect()
    }

    #[test]
    fn grava_e_adota_a_mudanca() {
        let dir = pasta("ok");
        let path = Rc::new(dir.join("regras.toml"));
        let estado = estado_com(&["a", "b"]);
        aplicar_e_gravar(&path, &estado, false, |arq| {
            arq.regra.remove(0);
        })
        .unwrap();
        assert_eq!(nomes(&estado), ["b"]);
        let no_disco = tentar_ler(&path);
        assert!(
            matches!(&no_disco, LeituraRegras::Ok(a) if a.regra.len() == 1),
            "{no_disco:?}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn falha_na_gravacao_deixa_o_estado_como_estava() {
        let dir = pasta("falha");
        // O "diretório" de config é um arquivo comum: criar a pasta e gravar falham.
        let arquivo = dir.join("nao-e-pasta");
        std::fs::write(&arquivo, b"x").unwrap();
        let path = Rc::new(arquivo.join("regras.toml"));
        let estado = estado_com(&["a", "b"]);

        let erro = aplicar_e_gravar(&path, &estado, false, |arq| {
            arq.regra.push(regra("nova"));
            arq.regra.remove(0);
        })
        .unwrap_err();

        assert!(!erro.is_empty());
        assert_eq!(
            nomes(&estado),
            ["a", "b"],
            "a lista não pode divergir do disco"
        );
        // Tentar de novo depois de resolver o problema não duplica nada.
        let ok = Rc::new(dir.join("regras.toml"));
        aplicar_e_gravar(&ok, &estado, false, |arq| arq.regra.push(regra("nova"))).unwrap();
        assert_eq!(nomes(&estado), ["a", "b", "nova"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn arquivo_ilegivel_so_e_substituido_com_confirmacao() {
        let dir = pasta("invalido");
        let path = Rc::new(dir.join("regras.toml"));
        std::fs::write(&*path, "[[regra]\nlixo").unwrap();
        let estado = Rc::new(RefCell::new(EstadoPagina::carregar(&path)));
        assert!(estado.borrow().disco_invalido);

        let sem_confirmar =
            aplicar_e_gravar(&path, &estado, false, |arq| arq.regra.push(regra("x")));
        assert!(sem_confirmar.is_err());
        assert!(
            estado.borrow().arq.regra.is_empty(),
            "nada entra no estado sem a confirmação"
        );
        assert_eq!(std::fs::read_to_string(&*path).unwrap(), "[[regra]\nlixo");

        aplicar_e_gravar(&path, &estado, true, |arq| arq.regra.push(regra("x"))).unwrap();
        assert_eq!(nomes(&estado), ["x"]);
        assert!(
            !estado.borrow().disco_invalido,
            "depois de gravar o arquivo é válido"
        );
        assert!(matches!(tentar_ler(&path), LeituraRegras::Ok(_)));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

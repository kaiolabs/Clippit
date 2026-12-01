//! Página "Modelos de IA": onde roda, o modelo padrão, um modelo para cada
//! tarefa, visão e busca, e baixar modelos (catálogo ou qualquer .gguf do
//! Hugging Face). Quem sabe de tudo é o `clippit-correct --modelos` (JSON).

use super::backend::{corrector, run_async, stream};
use super::conf;
use super::esforco;
use super::ia_ref::{
    chave_e_tarefa_modelo, corretor_rejeita_referencia, descricao_tarefa, iguais_outras_tarefas,
    is_referencia_nuvem, mapa_rapido_de_provedores, nome_programa_corretor, nome_tarefa,
    parse_referencia_nuvem, rotulo_curto_nuvem, texto_aviso_corretor, OPCAO_NUVEM,
};
use super::kit::ajustes;
use super::kit::arquivos::{escolher_arquivo, Filtro};
use super::kit::dialogos::informar;
use super::kit::linhas::{botao, grupo, linha_acao, linha_com_selos, linha_link, Estilo};
use super::kit::nav::Destino;
use super::kit::pagina::Pagina;
use super::kit::selos::{selo, Tom};
use super::provedores;
use super::provedores::seletor::agente::{
    rotulo_acesso_id, rotulo_modo_curto, CHAVE_ACESSO, CHAVE_MODO,
};
use super::style;
use adw::prelude::*;
use gtk::prelude::*;
use libadwaita as adw;
use rust_i18n::t;
use serde_json::Value;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

const PICK: &str = "__escolher__";
/// Largura (em caracteres) da linha fechada de uma escolha de modelo: acima disso o nome é cortado no meio.
/// Cabe "Claude Code · claude-opus-4-7 · esforço Extra alto", que leva o provedor, o modelo e o esforço.
const MAX_CHARS_COMPACTO: i32 = 46;

pub use super::backend::restart_ai;

pub fn info() -> Value {
    std::process::Command::new(corrector())
        .arg("--modelos")
        .output()
        .ok()
        .and_then(|o| serde_json::from_slice(&o.stdout).ok())
        .unwrap_or(Value::Null)
}

/// Placas que o llama.cpp enxerga nesta máquina (nvidia, amd, intel).
pub fn gpus(info: &Value) -> Vec<String> {
    info["placas"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|v| v.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default()
}

/// Uma lista de modelos ligada a uma chave do corretor.conf.
/// Quem refaz o rótulo do modelo quando o atalho de esforço muda o nível.
type Refazer = Rc<RefCell<Option<Rc<dyn Fn()>>>>;

struct ModelChoice {
    row: adw::ComboRow,
    key: &'static str,
    kind: &'static str,            // texto, visao ou embed
    default_label: Option<String>, // opção sem arquivo (valor vazio)
    permite_nuvem: bool,
    /// Terceiro campo: copiar `esforco_<tarefa>` desta tarefa ao escolher.
    options: RefCell<Vec<(String, String, Option<&'static str>)>>,
    filling: Cell<bool>,
    /// O atalho do esforço, ao lado do modelo (só nas tarefas que podem usar a nuvem): "Esforço · Baixo" abre as
    /// pílulas sem passar pelo seletor grande.
    chip: Option<gtk::MenuButton>,
    /// Atalho "Escolher arquivo…" quando não há modelos locais na lista.
    btn_arquivo: RefCell<Option<gtk::Button>>,
    /// Refaz o rótulo do modelo (que leva o nível) depois que o atalho muda o esforço.
    refazer: Refazer,
}

impl ModelChoice {
    fn fill(
        &self,
        locals: &[Value],
        catalog: &[Value],
        fallback: &str,
        rapido: &HashMap<String, bool>,
        refresh: Rc<dyn Fn()>,
    ) {
        let mut opts: Vec<(String, String, Option<&'static str>)> = Vec::new();
        if let Some(d) = &self.default_label {
            opts.push((d.clone(), String::new(), None));
        }
        for m in locals
            .iter()
            .filter(|m| m["tipo"].as_str() == Some(self.kind))
        {
            opts.push((
                model_label(m, catalog),
                m["caminho"].as_str().unwrap_or("").to_string(),
                None,
            ));
        }
        let home = dirs::home_dir()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string();
        let cur = conf::get(self.key).unwrap_or_else(|| fallback.to_string());
        let cur_full = if let Some(rest) = cur.strip_prefix('~') {
            format!("{home}{rest}")
        } else {
            cur.clone()
        };
        if is_referencia_nuvem(&cur) {
            // O nível de esforço não entra no nome: o atalho "Esforço · …" ao lado já o mostra.
            opts.push((rotulo_curto_nuvem(&cur, None), cur.clone(), None));
        } else if !cur.is_empty() && !opts.iter().any(|o| o.1 == cur || o.1 == cur_full) {
            let name = std::path::Path::new(&cur_full)
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default();
            opts.push((
                t!("dash.modelos.arquivo_escolhido", nome = name).into(),
                cur.clone(),
                None,
            ));
        }
        if self.permite_nuvem {
            for (origem, rotulo, referencia) in iguais_outras_tarefas(self.key, Some(rapido)) {
                if referencia != cur && !opts.iter().any(|o| o.1 == referencia) {
                    opts.push((rotulo, referencia, Some(origem)));
                }
            }
            opts.push((
                t!("dash.modelos.opcao_escolher_modelo").into(),
                OPCAO_NUVEM.into(),
                None,
            ));
        }
        opts.push((
            t!("dash.modelos.opcao_escolher_arquivo").into(),
            PICK.into(),
            None,
        ));
        self.filling.set(true);
        // Sem nenhum modelo no computador a única opção da lista seria "Escolher arquivo…", o mesmo texto do botão
        // que aparece ao lado: o valor mostrado passa a ser "Nenhum modelo" (a lista mantém o mesmo tamanho).
        let so_arquivo = self.so_oferece_arquivo(&opts);
        let sem_modelo = t!("dash.modelos.nenhum_modelo");
        let names: Vec<&str> = opts
            .iter()
            .map(|o| {
                if so_arquivo && o.1 == PICK {
                    sem_modelo.as_ref()
                } else {
                    o.0.as_str()
                }
            })
            .collect();
        self.row.set_model(Some(&gtk::StringList::new(&names)));
        let sel = opts
            .iter()
            .position(|o| o.1 == cur || o.1 == cur_full)
            .unwrap_or(0);
        self.row.set_selected(sel as u32);
        self.ajustar_botao_arquivo(&opts, refresh);
        *self.options.borrow_mut() = opts;
        self.filling.set(false);
        if self.key == "modelo_chat" {
            self.row
                .set_subtitle(&subtitulo_chat(&subtitulo_chat_agente()));
        }
        self.atualizar_chip();
    }

    fn so_escolher_arquivo(opts: &[(String, String, Option<&'static str>)]) -> bool {
        opts.iter().all(|o| o.1.is_empty() || o.1 == PICK) && opts.iter().any(|o| o.1 == PICK)
    }

    /// Nos seletores de modelo da placa e do processador: a lista só oferece "Escolher arquivo…".
    fn so_oferece_arquivo(&self, opts: &[(String, String, Option<&'static str>)]) -> bool {
        (self.key == "model_gpu" || self.key == "model_cpu") && Self::so_escolher_arquivo(opts)
    }

    fn ajustar_botao_arquivo(
        &self,
        opts: &[(String, String, Option<&'static str>)],
        refresh: Rc<dyn Fn()>,
    ) {
        if let Some(b) = self.btn_arquivo.borrow_mut().take() {
            self.row.remove(&b);
            self.row.set_activatable_widget(None::<&gtk::Button>);
        }
        if !self.so_oferece_arquivo(opts) {
            return;
        }
        let btn = botao(&t!("dash.modelos.opcao_escolher_arquivo"), Estilo::Normal);
        btn.set_valign(gtk::Align::Center);
        let key = self.key;
        let row = self.row.clone();
        btn.connect_clicked(move |_| pick_file(&row, key, refresh.clone()));
        self.row.add_suffix(&btn);
        self.row.set_activatable_widget(Some(&btn));
        *self.btn_arquivo.borrow_mut() = Some(btn);
    }

    /// Refaz o atalho de esforço com os níveis do modelo que a tarefa usa agora e o nível guardado. Some quando a
    /// tarefa não usa um modelo de nuvem ou não se sabe os níveis dele.
    fn atualizar_chip(&self) {
        let Some(chip) = &self.chip else {
            return;
        };
        let atual = conf::get(self.key).unwrap_or_default();
        let tarefa = chave_e_tarefa_modelo(self.key).map(|(id, _)| id);
        let niveis = match (tarefa, parse_referencia_nuvem(&atual)) {
            (Some(_), Some((prov, modelo))) => esforco::niveis_guardados(prov, modelo),
            _ => Vec::new(),
        };
        let Some(tarefa) = tarefa.filter(|_| !niveis.is_empty()) else {
            chip.set_visible(false);
            return;
        };
        let chave = esforco::chave(tarefa);
        let guardado = conf::get(&chave)
            .map(|n| n.trim().to_string())
            .filter(|n| !n.is_empty());
        let nivel = guardado.as_deref().map_or_else(
            || t!("dash.modelos.esforco_auto").into(),
            esforco::rotulo_pilula,
        );
        chip.set_label(&t!("dash.modelos.esforco_chip_rotulo", nivel = nivel));
        chip.set_popover(Some(&popover_esforco(
            &niveis,
            guardado.as_deref(),
            chave,
            self.refazer.clone(),
        )));
        chip.set_visible(true);
    }

    /// `fill` com os modelos que a página já conhece (`data` é a resposta do `--modelos`).
    fn fill_de(
        &self,
        data: &Value,
        fallback: &str,
        rapido: &HashMap<String, bool>,
        refresh: Rc<dyn Fn()>,
    ) {
        let lista = |chave: &str| data[chave].as_array().cloned().unwrap_or_default();
        self.fill(
            &lista("locais"),
            &lista("catalogo"),
            fallback,
            rapido,
            refresh,
        );
    }
}

/// A descrição do Chat, com o que ele faz quando o modelo é um programa que trabalha sozinho.
fn subtitulo_chat(agente: &str) -> String {
    if agente.is_empty() {
        descricao_tarefa("chat")
    } else {
        t!(
            "dash.modelos.chat_agente",
            chat = descricao_tarefa("chat"),
            agente = agente
        )
        .into()
    }
}

/// "Agente · Pede aprovação · Conversa no Clippit": o que o Chat faz quando o modelo é um programa (Codex,
/// Claude Code) que trabalha sozinho. Vazio para qualquer outro modelo.
fn subtitulo_chat_agente() -> String {
    let valor = conf::get("modelo_chat").unwrap_or_default();
    let Some((prov, _)) = parse_referencia_nuvem(&valor) else {
        return String::new();
    };
    if prov != "cli-codex" && prov != "cli-claude" {
        return String::new();
    }
    let acesso = conf::get(CHAVE_ACESSO).unwrap_or_else(|| "perguntar".into());
    let modo = conf::get(CHAVE_MODO).unwrap_or_else(|| "conversa".into());
    format!(
        "Agente · {} · {}",
        rotulo_acesso_id(&acesso),
        rotulo_modo_curto(&modo)
    )
}

/// O que o atalho de esforço abre: pílulas (Auto, Baixo, Méd…) e a frase do nível escolhido. Escolher grava o
/// `esforco_<tarefa>` na hora e manda refazer o nome do modelo, que leva o nível.
fn popover_esforco(
    niveis: &[String],
    guardado: Option<&str>,
    chave: String,
    refazer: Refazer,
) -> gtk::Popover {
    let pop = gtk::Popover::new();
    let corpo = gtk::Box::new(gtk::Orientation::Vertical, 8);
    corpo.set_margin_start(14);
    corpo.set_margin_end(14);
    corpo.set_margin_top(12);
    corpo.set_margin_bottom(12);
    corpo.set_size_request(300, -1);
    let titulo = gtk::Label::new(Some(&t!("dash.modelos.esforco_chip")));
    titulo.add_css_class("clip-nome");
    titulo.set_xalign(0.0);
    corpo.append(&titulo);
    let pilulas = gtk::FlowBox::new();
    pilulas.set_selection_mode(gtk::SelectionMode::None);
    pilulas.set_homogeneous(false);
    pilulas.set_max_children_per_line(8);
    pilulas.set_column_spacing(6);
    pilulas.set_row_spacing(6);
    corpo.append(&pilulas);
    let frase = gtk::Label::new(None);
    frase.add_css_class("clip-muted");
    frase.set_wrap(true);
    frase.set_xalign(0.0);
    frase.set_yalign(0.0);
    frase.set_height_request(36);
    corpo.append(&frase);

    let mut linhas: Vec<Option<String>> = vec![None];
    linhas.extend(niveis.iter().cloned().map(Some));
    let linhas = Rc::new(linhas);
    let posicao = guardado
        .and_then(|g| linhas.iter().position(|n| n.as_deref() == Some(g)))
        .unwrap_or(0);
    let montando = Rc::new(Cell::new(true));
    let mut primeiro: Option<gtk::ToggleButton> = None;
    for (i, nivel) in linhas.iter().enumerate() {
        let texto = nivel.as_deref().map_or_else(
            || t!("dash.modelos.esforco_auto").into(),
            esforco::rotulo_pilula,
        );
        let b = gtk::ToggleButton::with_label(&texto);
        b.add_css_class("clip-nivel");
        b.set_focus_on_click(false);
        if let Some(p) = &primeiro {
            b.set_group(Some(p));
        } else {
            primeiro = Some(b.clone());
        }
        b.set_active(i == posicao);
        b.connect_toggled({
            let (linhas, frase, montando, chave, refazer) = (
                linhas.clone(),
                frase.clone(),
                montando.clone(),
                chave.clone(),
                refazer.clone(),
            );
            move |b| {
                if !b.is_active() {
                    return;
                }
                let nivel = linhas[i].clone();
                let texto = match &nivel {
                    Some(n) => esforco::descricao(n),
                    None => t!("dash.modelos.esforco_decide_tarefa").into(),
                };
                frase.set_text(&texto);
                if montando.get() {
                    return;
                }
                let novo = nivel.unwrap_or_default();
                if conf::get(&chave).unwrap_or_default().trim() != novo {
                    ajustes::salvar_conf(&chave, &novo);
                }
                let f = refazer.borrow().clone();
                if let Some(f) = f {
                    f();
                }
            }
        });
        pilulas.insert(&b, -1);
    }
    montando.set(false);
    // A pílula que já nasce ligada não dispara o aviso: a frase dela entra aqui.
    let frase_inicial = match &linhas[posicao] {
        Some(n) => esforco::descricao(n),
        None => t!("dash.modelos.esforco_decide_tarefa").into(),
    };
    frase.set_text(&frase_inicial);
    pop.set_child(Some(&corpo));
    pop
}

/// Trocou o modelo de uma tarefa por um local (ou pelo padrão): o nível de esforço guardado era do modelo
/// de nuvem de antes, e só o seletor sabe quais níveis um modelo novo aceita. Quem nunca usou esforço não
/// ganha uma linha vazia no `corretor.conf`.
fn esquecer_esforco(key: &str) {
    let Some((tarefa, _)) = chave_e_tarefa_modelo(key) else {
        return;
    };
    let chave = esforco::chave(tarefa);
    if conf::get(&chave).is_some_and(|v| !v.trim().is_empty()) {
        ajustes::salvar_conf(&chave, "");
    }
}

/// "Qwen 3.5 4B · 2,6 GB" (nome do catálogo) ou "arquivo-sem-gguf · 732 MB".
fn model_label(m: &Value, catalog: &[Value]) -> String {
    let file = m["arquivo"].as_str().unwrap_or("");
    let name = catalog
        .iter()
        .find(|c| c["arquivo"].as_str() == Some(file))
        .and_then(|c| c["nome"].as_str())
        .map(String::from)
        .unwrap_or_else(|| file.trim_end_matches(".gguf").to_string());
    let mb = m["mb"].as_u64().unwrap_or(0);
    let size = if mb >= 1024 {
        format!("{:.1} GB", mb as f64 / 1024.0).replace('.', ",")
    } else {
        format!("{mb} MB")
    };
    format!("{name} · {size}")
}

/// Rótulo das opções. compact = a linha fechada (corta no meio, se precisar);
/// senão = a lista aberta (nome inteiro, com ✓ no escolhido).
fn label_factory(compact: bool) -> gtk::SignalListItemFactory {
    let f = gtk::SignalListItemFactory::new();
    f.connect_setup(move |_, item| {
        let item = item.downcast_ref::<gtk::ListItem>().unwrap();
        let bx = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let label = gtk::Label::new(None);
        label.set_xalign(if compact { 1.0 } else { 0.0 });
        if compact {
            label.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
            label.set_max_width_chars(MAX_CHARS_COMPACTO);
        } else {
            label.set_hexpand(true);
        }
        bx.append(&label);
        if !compact {
            let check = gtk::Image::from_icon_name("object-select-symbolic");
            bx.append(&check);
        }
        item.set_child(Some(&bx));
    });
    f.connect_bind(move |_, item| {
        let item = item.downcast_ref::<gtk::ListItem>().unwrap();
        let text = item
            .item()
            .and_downcast::<gtk::StringObject>()
            .map(|o| o.string().to_string())
            .unwrap_or_default();
        let bx = item.child().and_downcast::<gtk::Box>().unwrap();
        let label = bx.first_child().and_downcast::<gtk::Label>().unwrap();
        label.set_text(&text);
        label.set_tooltip_text(Some(&text));
        if let Some(check) = bx.last_child().and_downcast::<gtk::Image>() {
            check.set_opacity(if item.is_selected() { 1.0 } else { 0.0 });
        }
    });
    f
}

type Choices = Rc<RefCell<Vec<(Rc<ModelChoice>, String)>>>;
type AtualizarDados = Rc<dyn Fn() -> Value>;
type RefreshSlot = Rc<RefCell<Option<Rc<dyn Fn()>>>>;

/// O expansor dos modelos recomendados junto das linhas que ele tem agora.
///
/// Um `AdwExpanderRow` não se esvazia pelos filhos do widget: o `last_child()` dele devolve peças internas, o
/// `remove` as recusa ("tried to remove non-child") e um laço `while let Some(filho) = last_child()` nunca
/// termina (a página congelava ao abrir). Só sai do expansor o que entrou por `add_row`, por isso cada linha
/// fica guardada aqui para poder ser tirada na próxima vez que o catálogo for refeito.
struct Recomendados {
    expansor: adw::ExpanderRow,
    linhas: RefCell<Vec<adw::ActionRow>>,
}

impl Recomendados {
    fn novo(expansor: adw::ExpanderRow) -> Self {
        Self {
            expansor,
            linhas: RefCell::new(Vec::new()),
        }
    }

    fn limpar(&self) {
        for linha in self.linhas.borrow_mut().drain(..) {
            self.expansor.remove(&linha);
        }
    }

    fn adicionar(&self, linha: adw::ActionRow) {
        self.expansor.add_row(&linha);
        self.linhas.borrow_mut().push(linha);
    }
}

fn preencher_catalogo_recomendado(
    recomendados: &Recomendados,
    catalogo: &[Value],
    refresh: Rc<dyn Fn()>,
    tentar: Option<Rc<dyn Fn()>>,
) {
    recomendados.limpar();
    if catalogo.is_empty() {
        let recarregar = tentar.unwrap_or(refresh.clone());
        recomendados.adicionar(linha_acao(
            &t!("dash.modelos.catalogo_vazio_titulo"),
            &t!("dash.modelos.catalogo_vazio_desc"),
            &t!("dash.modelos.catalogo_tentar"),
            Estilo::Normal,
            move |_| {
                recarregar();
            },
        ));
        return;
    }
    for m in catalogo {
        recomendados.adicionar(download_row(
            m["nome"].as_str().unwrap_or(""),
            &format!("{} · {} MB", m["nota"].as_str().unwrap_or(""), m["mb"]),
            m["baixado"].as_bool() == Some(true),
            vec!["--baixar".into(), m["id"].as_str().unwrap_or("").into()],
            refresh.clone(),
        ));
    }
}

pub fn create_page() -> gtk::Widget {
    montar_pagina(Rc::new(info), true)
}

#[cfg(test)]
pub(crate) fn montar_pagina_fixture(data: Value) -> gtk::Widget {
    let fixo = Rc::new(RefCell::new(data));
    let copia = fixo.clone();
    montar_pagina(Rc::new(move || copia.borrow().clone()), false)
}

fn montar_pagina(fonte: AtualizarDados, recarregar_ao_map: bool) -> gtk::Widget {
    let data = Rc::new(RefCell::new(fonte()));
    let rapido: Rc<RefCell<HashMap<String, bool>>> = Rc::new(RefCell::new(HashMap::new()));
    let choices: Choices = Rc::new(RefCell::new(Vec::new()));
    // Refaz o aviso do Corretor (ligado mais abaixo, quando a linha dele existe): roda sempre que as escolhas
    // são refeitas, para o aviso não ficar de pé depois que o modelo foi trocado.
    let ao_refazer: Refazer = Rc::new(RefCell::new(None));

    let more_cat: Rc<RefCell<Option<Rc<Recomendados>>>> = Rc::new(RefCell::new(None));
    let refresh_slot: RefreshSlot = Rc::new(RefCell::new(None));
    let preencher: Rc<dyn Fn()> = {
        let (data, choices, rapido, ao_refazer, refresh_slot) = (
            data.clone(),
            choices.clone(),
            rapido.clone(),
            ao_refazer.clone(),
            refresh_slot.clone(),
        );
        Rc::new(move || {
            let refresh = refresh_slot
                .borrow()
                .clone()
                .expect("refresh da página de modelos");
            for (c, fallback) in choices.borrow().iter() {
                c.fill_de(&data.borrow(), fallback, &rapido.borrow(), refresh.clone());
            }
            if let Some(f) = ao_refazer.borrow().clone() {
                f();
            }
        })
    };
    let refresh: Rc<dyn Fn()> = {
        let (data, preencher, fonte, more_cat, refresh_slot) = (
            data.clone(),
            preencher.clone(),
            fonte.clone(),
            more_cat.clone(),
            refresh_slot.clone(),
        );
        let refresh_slot_guard = refresh_slot.clone();
        let recarregar = Rc::new(move || {
            *data.borrow_mut() = fonte();
            preencher();
            if let Some(more) = more_cat.borrow().as_ref() {
                let catalogo_v = data.borrow()["catalogo"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default();
                let tentar = refresh_slot_guard.borrow().clone().expect("refresh");
                preencher_catalogo_recomendado(more, &catalogo_v, tentar.clone(), Some(tentar));
            }
        });
        *refresh_slot.borrow_mut() = Some(recarregar.clone());
        recarregar
    };

    let add_choice = |group: &adw::PreferencesGroup,
                      title: &str,
                      subtitle: &str,
                      key: &'static str,
                      kind: &'static str,
                      default_label: Option<String>,
                      fallback: String,
                      permite_nuvem: bool| {
        let row = adw::ComboRow::new();
        row.set_title(title);
        row.set_subtitle(subtitle);
        // Fechado: corta no meio (começo e fim do nome à vista). Aberto: nome inteiro.
        row.set_factory(Some(&label_factory(true)));
        row.set_list_factory(Some(&label_factory(false)));
        let chip = permite_nuvem.then(|| {
            let b = gtk::MenuButton::new();
            b.add_css_class("clip-nivel");
            b.set_valign(gtk::Align::Center);
            b.set_visible(false);
            b.set_tooltip_text(Some(&t!("dash.modelos.esforco_chip_tooltip")));
            b.update_property(&[gtk::accessible::Property::Label(&t!(
                "dash.modelos.esforco_chip_acessivel"
            ))]);
            row.add_suffix(&b);
            b
        });
        let c = Rc::new(ModelChoice {
            row: row.clone(),
            key,
            kind,
            default_label,
            permite_nuvem,
            options: RefCell::new(Vec::new()),
            filling: Cell::new(false),
            chip,
            btn_arquivo: RefCell::new(None),
            refazer: Rc::new(RefCell::new(None)),
        });
        // O atalho de esforço muda o nome do modelo ("… · esforço Alto"): refaz depois do clique, não durante.
        *c.refazer.borrow_mut() = Some(Rc::new({
            let (c, data, fallback, rapido, refresh) = (
                c.clone(),
                data.clone(),
                fallback.clone(),
                rapido.clone(),
                refresh.clone(),
            );
            move || {
                let (c, data, fallback, rapido, refresh) = (
                    c.clone(),
                    data.clone(),
                    fallback.clone(),
                    rapido.clone(),
                    refresh.clone(),
                );
                gtk::glib::idle_add_local_once(move || {
                    c.fill_de(&data.borrow(), &fallback, &rapido.borrow(), refresh)
                });
            }
        }));
        c.fill_de(&data.borrow(), &fallback, &rapido.borrow(), refresh.clone());
        let (c2, refresh2) = (c.clone(), refresh.clone());
        let (data2, fallback2, rapido2) = (data.clone(), fallback.clone(), rapido.clone());
        let ao_refazer2 = ao_refazer.clone();
        row.connect_selected_notify(move |r| {
            if c2.filling.get() {
                return;
            }
            let escolha = c2.options.borrow().get(r.selected() as usize).cloned();
            let value = escolha.as_ref().map(|o| o.1.clone()).unwrap_or_default();
            let copiar_esforco_de = escolha.as_ref().and_then(|o| o.2);
            if value == PICK {
                pick_file(r, key, refresh2.clone());
                return;
            }
            if value == OPCAO_NUVEM {
                let prev = conf::get(key).unwrap_or_default();
                let tarefa = chave_e_tarefa_modelo(key).map(|(id, _)| id);
                let parent = r.root().and_downcast::<gtk::Window>();
                let (c3, refresh3) = (c2.clone(), refresh2.clone());
                c2.filling.set(true);
                let idx = c2
                    .options
                    .borrow()
                    .iter()
                    .position(|o| o.1 == prev)
                    .unwrap_or(0);
                let _ = copiar_esforco_de;
                c2.row.set_selected(idx as u32);
                c2.filling.set(false);
                provedores::escolher_modelo_nuvem(
                    parent,
                    tarefa,
                    Rc::new(move |ok| {
                        if ok {
                            refresh3();
                        }
                        c3.filling.set(false);
                    }),
                );
                return;
            }
            // Só quando a pessoa troca para um programa lento: o que já está gravado não abre aviso (ele
            // reaparecia sozinho a cada atualização da página, por baixo de outra janela).
            if key == "modelo_corretor"
                && conf::get(key).unwrap_or_default() != value
                && corretor_rejeita_referencia(&value, &rapido2.borrow())
            {
                let parent = crate::ui::janela_de_cima(r);
                if let Some(p) = parent.as_ref() {
                    informar(
                        p,
                        &t!("dash.modelos.dialog_corretor_titulo"),
                        &t!("dash.modelos.dialog_corretor_corpo"),
                    );
                }
                let (c3, data3, fallback3, rapido3, refresh_c) = (
                    c2.clone(),
                    data2.clone(),
                    fallback2.clone(),
                    rapido2.clone(),
                    refresh2.clone(),
                );
                gtk::glib::idle_add_local_once(move || {
                    c3.fill_de(&data3.borrow(), &fallback3, &rapido3.borrow(), refresh_c);
                });
                return;
            }
            if conf::get(key).unwrap_or_default() != value {
                ajustes::salvar_conf(key, &value);
                if let Some(origem) = copiar_esforco_de {
                    let de = conf::get(&esforco::chave(origem));
                    let para = chave_e_tarefa_modelo(key).map(|(t, _)| esforco::chave(t));
                    if let (Some(para), Some(nivel)) = (para, de) {
                        if nivel.trim().is_empty() {
                            if conf::get(&para).is_some_and(|v| !v.trim().is_empty()) {
                                ajustes::salvar_conf(&para, "");
                            }
                        } else {
                            ajustes::salvar_conf(&para, &nivel);
                        }
                    }
                } else if !is_referencia_nuvem(&value) {
                    esquecer_esforco(key);
                }
                restart_ai();
                // A linha de nuvem de antes (com o esforço que ela mostrava) já não vale: o menu é refeito
                // com o que ficou gravado, fora deste aviso, que ainda está tratando a escolha.
                let (c3, data3, fallback3, rapido4, refresh_c) = (
                    c2.clone(),
                    data2.clone(),
                    fallback2.clone(),
                    rapido2.clone(),
                    refresh2.clone(),
                );
                let ao_refazer3 = ao_refazer2.clone();
                gtk::glib::idle_add_local_once(move || {
                    c3.fill_de(&data3.borrow(), &fallback3, &rapido4.borrow(), refresh_c);
                    let f = ao_refazer3.borrow().clone();
                    if let Some(f) = f {
                        f();
                    }
                });
            }
        });
        group.add(&row);
        choices.borrow_mut().push((c, fallback));
    };

    let d = data.borrow().clone();

    // ---- Onde roda
    let run = grupo(
        &t!("dash.modelos.onde_titulo"),
        Some(&t!("dash.modelos.onde_desc")),
    );
    run.add(&linha_link(
        &t!("dash.modelos.nuvem_link_titulo"),
        &t!("dash.modelos.nuvem_link_desc"),
        Destino::IaNuvem,
    ));
    if d["llama"].is_null() {
        run.add(&download_row(
            &t!("dash.modelos.motor_titulo"),
            &t!("dash.modelos.motor_nao_instalado"),
            false,
            vec!["--instalar-llama".into()],
            refresh.clone(),
        ));
    } else {
        run.add(&linha_com_selos(
            &t!("dash.modelos.motor_titulo"),
            &t!("dash.modelos.motor_instalado"),
            &[selo(&t!("dash.modelos.selo_instalado"), Tom::Ligado)],
        ));
    }
    let device = adw::ComboRow::new();
    device.set_title(&t!("dash.modelos.placa_titulo"));
    device.set_subtitle(&t!("dash.modelos.placa_desc"));
    let mut options: Vec<(String, String)> =
        vec![("auto".into(), t!("dash.modelos.device_auto").into())];
    for g in gpus(&d) {
        match g.as_str() {
            "nvidia" => options.push(("nvidia".into(), t!("dash.modelos.device_nvidia").into())),
            "amd" => options.push(("amd".into(), t!("dash.modelos.device_amd").into())),
            "intel" => options.push(("intel".into(), t!("dash.modelos.device_intel").into())),
            _ => {}
        }
    }
    options.push(("cpu".into(), t!("dash.modelos.device_cpu").into()));
    let rotulos: Vec<&str> = options.iter().map(|(_, r)| r.as_str()).collect();
    device.set_model(Some(&gtk::StringList::new(&rotulos)));
    let ids = Rc::new(options.iter().map(|(id, _)| id.clone()).collect::<Vec<_>>());
    let current = conf::get("device").unwrap_or_else(|| "auto".into());
    device.set_selected(ids.iter().position(|id| id == &current).unwrap_or(0) as u32);
    let ids_sel = ids.clone();
    device.connect_selected_notify(move |row| {
        if let Some(id) = ids_sel.get(row.selected() as usize) {
            ajustes::salvar_conf("device", id);
            restart_ai();
        }
    });
    run.add(&device);

    // ---- Modelo padrão
    let def = grupo(
        &t!("dash.modelos.padrao_titulo"),
        Some(&t!("dash.modelos.padrao_desc")),
    );
    let esc = &d["escolhidos"];
    add_choice(
        &def,
        &t!("dash.modelos.gpu_titulo"),
        &t!("dash.modelos.gpu_desc"),
        "model_gpu",
        "texto",
        None,
        esc["gpu"].as_str().unwrap_or("").into(),
        false,
    );
    add_choice(
        &def,
        &t!("dash.modelos.cpu_titulo"),
        &t!("dash.modelos.cpu_desc"),
        "model_cpu",
        "texto",
        None,
        esc["cpu"].as_str().unwrap_or("").into(),
        false,
    );

    // ---- Um modelo por tarefa
    let tasks = grupo(
        &t!("dash.modelos.tarefas_titulo"),
        Some(&t!("dash.modelos.tarefas_desc")),
    );
    let banner_corretor = adw::ActionRow::new();
    banner_corretor.set_visible(false);
    banner_corretor.add_css_class("clip-aviso");
    banner_corretor.set_title(&t!("dash.modelos.aviso_corretor_titulo"));
    let aviso_icone = gtk::Image::from_icon_name("dialog-warning-symbolic");
    aviso_icone.add_css_class("clip-aviso-icone");
    banner_corretor.add_prefix(&aviso_icone);
    let banner_btn = botao(&t!("dash.modelos.trocar_modelo"), Estilo::Normal);
    banner_btn.add_css_class("clip-nivel");
    banner_btn.update_property(&[gtk::accessible::Property::Label(&t!(
        "dash.modelos.trocar_modelo"
    ))]);
    banner_corretor.add_suffix(&banner_btn);
    tasks.add(&banner_corretor);
    let atualizar_banner = {
        let banner = banner_corretor.clone();
        let rapido = rapido.clone();
        Rc::new(move || {
            let modelo = conf::get("modelo_corretor").unwrap_or_default();
            if corretor_rejeita_referencia(&modelo, &rapido.borrow()) {
                let prog = nome_programa_corretor(&modelo);
                banner.set_subtitle(&texto_aviso_corretor(
                    &prog,
                    conf::get_bool("nuvem_fallback_local", true),
                ));
                banner.set_visible(true);
            } else {
                banner.set_visible(false);
            }
        })
    };
    *ao_refazer.borrow_mut() = Some(atualizar_banner.clone());
    for (id, key) in super::ia_ref::TAREFAS {
        add_choice(
            &tasks,
            &nome_tarefa(id),
            &descricao_tarefa(id),
            key,
            "texto",
            Some(t!("dash.modelos.opcao_padrao").into()),
            String::new(),
            true,
        );
    }

    // ---- Visão e busca
    let extra = grupo(&t!("dash.modelos.visao_titulo"), None);
    add_choice(
        &extra,
        &t!("dash.modelos.visao_linha_titulo"),
        &t!("dash.modelos.visao_linha_desc"),
        "model_visao",
        "visao",
        Some(t!("dash.modelos.opcao_automatico").into()),
        String::new(),
        false,
    );
    add_choice(
        &extra,
        &t!("dash.modelos.embed_titulo"),
        &t!("dash.modelos.embed_desc"),
        "model_embed",
        "embed",
        Some(t!("dash.modelos.opcao_padrao_embed").into()),
        String::new(),
        false,
    );

    // ---- Baixar
    let dl = grupo(
        &t!("dash.modelos.baixar_titulo"),
        Some(&t!("dash.modelos.baixar_desc")),
    );
    let more = adw::ExpanderRow::new();
    more.set_title(&t!("dash.modelos.recomendados_titulo"));
    more.set_subtitle(&t!("dash.modelos.recomendados_desc"));
    more.add_suffix(&style::seta_expansor(&more));
    more.set_expanded(true);
    let recomendados = Rc::new(Recomendados::novo(more.clone()));
    *more_cat.borrow_mut() = Some(recomendados.clone());
    let catalogo_v = d["catalogo"].as_array().cloned().unwrap_or_default();
    preencher_catalogo_recomendado(
        &recomendados,
        &catalogo_v,
        refresh.clone(),
        Some(refresh.clone()),
    );
    dl.add(&more);

    // Qualquer modelo do Hugging Face: link ou "org/repositório".
    let search = adw::EntryRow::new();
    search.set_title(&t!("dash.modelos.busca_hf_titulo"));
    let go = botao(&t!("dash.modelos.busca_procurar"), Estilo::Normal);
    go.set_valign(gtk::Align::Center);
    search.add_suffix(&go);
    dl.add(&search);
    let results: Rc<RefCell<Vec<adw::ActionRow>>> = Rc::new(RefCell::new(Vec::new()));
    let find: Rc<dyn Fn()> = {
        let (search, dl, results, refresh, go) = (
            search.clone(),
            dl.clone(),
            results.clone(),
            refresh.clone(),
            go.clone(),
        );
        Rc::new(move || {
            let text = search.text().to_string();
            if text.trim().is_empty() {
                return;
            }
            for r in results.borrow_mut().drain(..) {
                dl.remove(&r);
            }
            go.set_sensitive(false);
            go.set_label(&t!("dash.modelos.busca_procurando"));
            let (dl, results, refresh, go) =
                (dl.clone(), results.clone(), refresh.clone(), go.clone());
            run_async(&["--hf-arquivos", text.trim()], move |out| {
                go.set_sensitive(true);
                go.set_label(&t!("dash.modelos.busca_procurar"));
                let v: Value = serde_json::from_str(&out).unwrap_or(Value::Null);
                if v.is_null() || v.get("erro").is_some() {
                    if let Some(det) = v.get("erro").and_then(|e| e.as_str()) {
                        eprintln!("HF: {det}");
                    }
                    let row = adw::ActionRow::new();
                    row.set_title(&t!("dash.modelos.busca_vazio_titulo"));
                    row.set_subtitle(&t!("dash.modelos.busca_erro_hf"));
                    dl.add(&row);
                    results.borrow_mut().push(row);
                    return;
                }
                for f in v["arquivos"].as_array().into_iter().flatten() {
                    let size = f["mb"]
                        .as_u64()
                        .map(|mb| format!("{mb} MB"))
                        .unwrap_or_else(|| t!("dash.modelos.tamanho_desconhecido").into());
                    let name = f["arquivo"].as_str().unwrap_or("");
                    let low = name.to_lowercase();
                    let hint = if low.contains("mmproj") {
                        t!("dash.modelos.hint_visao").into()
                    } else if low.contains("embed") {
                        t!("dash.modelos.hint_busca").into()
                    } else {
                        String::new()
                    };
                    let row = download_row(
                        name,
                        &format!("{size}{hint}"),
                        false,
                        vec![
                            "--baixar-url".into(),
                            f["url"].as_str().unwrap_or("").into(),
                        ],
                        refresh.clone(),
                    );
                    dl.add(&row);
                    results.borrow_mut().push(row);
                }
            });
        })
    };
    {
        let find = find.clone();
        go.connect_clicked(move |_| find());
    }
    search.connect_entry_activated(move |_| find());
    let widget = Pagina::nova()
        .com(&run)
        .com(&def)
        .com(&tasks)
        .com(&extra)
        .com(&dl)
        .construir();

    banner_btn.connect_clicked({
        let widget = widget.clone();
        move |_| {
            let win = widget.root().and_downcast::<gtk::Window>();
            provedores::escolher_modelo_nuvem(win, Some("corretor"), Rc::new(|_| {}));
        }
    });

    if recarregar_ao_map {
        run_async(&["--provedores"], {
            let rapido = rapido.clone();
            let atualizar_banner = atualizar_banner.clone();
            move |out| {
                let dados = super::ia_ref::parse_json_resposta(&out);
                *rapido.borrow_mut() = mapa_rapido_de_provedores(&dados);
                atualizar_banner();
            }
        });
        widget.connect_map({
            let refresh = refresh.clone();
            let atualizar_banner = atualizar_banner.clone();
            move |_| {
                refresh();
                atualizar_banner();
            }
        });
    } else {
        refresh();
    }

    widget
}

/// Linha com Baixar (mostra a porcentagem e, no fim, atualiza as listas de modelos).
fn download_row(
    title: &str,
    subtitle: &str,
    done: bool,
    args: Vec<String>,
    refresh: Rc<dyn Fn()>,
) -> adw::ActionRow {
    let row = adw::ActionRow::new();
    row.set_title(title);
    row.set_subtitle(subtitle);
    let rotulo_inicial: String = if done {
        t!("dash.modelos.btn_baixado").into()
    } else if args.first().map(|a| a.as_str()) == Some("--instalar-llama") {
        t!("dash.modelos.btn_instalar").into()
    } else {
        t!("dash.modelos.btn_baixar").into()
    };
    let btn = botao(&rotulo_inicial, Estilo::Normal);
    btn.set_valign(gtk::Align::Center);
    btn.set_sensitive(!done);
    btn.connect_clicked(move |b| {
        b.set_sensitive(false);
        let (b1, b2, refresh) = (b.clone(), b.clone(), refresh.clone());
        let argv: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
        stream(
            &argv,
            move |l| {
                if let Some(p) = l.strip_prefix("PROGRESSO ") {
                    b1.set_label(&format!("{p}%"));
                } else if let Some(e) = l.strip_prefix("ERRO ") {
                    b1.set_tooltip_text(Some(e));
                }
            },
            move |ok| {
                let rotulo: String = if ok {
                    t!("dash.modelos.btn_pronto").into()
                } else {
                    t!("dash.modelos.btn_falhou").into()
                };
                b2.set_label(&rotulo);
                b2.set_sensitive(!ok);
                if ok {
                    refresh();
                }
            },
        );
    });
    row.add_suffix(&btn);
    row
}

/// "Escolher arquivo…": qualquer .gguf do computador.
fn pick_file(row: &adw::ComboRow, key: &'static str, refresh: Rc<dyn Fn()>) {
    let refresh2 = refresh.clone();
    escolher_arquivo(
        row,
        &t!("dash.modelos.escolher_gguf_titulo"),
        Some(Filtro {
            nome: &t!("dash.modelos.filtro_gguf"),
            padroes: &["*.gguf"],
        }),
        move |path| {
            ajustes::salvar_conf(key, &path.to_string_lossy());
            restart_ai();
            refresh2();
        },
    );
    refresh();
}

//! Página "Modelos locais": o motor, a placa de vídeo, os modelos que rodam no computador (o padrão, o de visão e o
//! de busca) e como baixar mais (catálogo ou qualquer .gguf do Hugging Face). Quem escolhe o modelo de cada função
//! é a página Inteligência artificial, e a nuvem tem a página dela. Quem sabe de tudo é o
//! `clippit-correct --modelos` (JSON).

use super::backend::{corrector, run_async, stream};
use super::conf;
use super::ia_ref::{modelo_local, nome_do_arquivo};
use super::kit::ajustes;
use super::kit::arquivos::{escolher_arquivo, Filtro};
use super::kit::linhas::{botao, grupo, linha_acao, linha_com_selos, linha_link, Estilo};
use super::kit::nav::Destino;
use super::kit::pagina::Pagina;
use super::kit::selos::{selo, Tom};
use super::style;
use adw::prelude::*;
use gtk::prelude::*;
use libadwaita as adw;
use rust_i18n::t;
use serde_json::Value;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

const PICK: &str = "__escolher__";
/// Largura (em caracteres) da linha fechada de uma escolha de modelo: acima disso o nome é cortado no meio.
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

/// Uma lista de modelos do computador ligada a uma chave do corretor.conf.
struct ModelChoice {
    row: adw::ComboRow,
    key: &'static str,
    kind: &'static str,            // texto, visao ou embed
    default_label: Option<String>, // opção sem arquivo (valor vazio)
    /// Cada opção: o texto que aparece e o valor gravado (vazio = o padrão).
    options: RefCell<Vec<(String, String)>>,
    filling: Cell<bool>,
    /// Atalho "Escolher arquivo…" quando não há modelos locais na lista.
    btn_arquivo: RefCell<Option<gtk::Button>>,
}

impl ModelChoice {
    fn fill(&self, locals: &[Value], catalog: &[Value], fallback: &str, refresh: Rc<dyn Fn()>) {
        let mut opts: Vec<(String, String)> = Vec::new();
        if let Some(d) = &self.default_label {
            opts.push((d.clone(), String::new()));
        }
        for m in locals
            .iter()
            .filter(|m| m["tipo"].as_str() == Some(self.kind))
        {
            opts.push((
                model_label(m, catalog),
                m["caminho"].as_str().unwrap_or("").to_string(),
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
        if !cur.is_empty() && !opts.iter().any(|o| o.1 == cur || o.1 == cur_full) {
            opts.push((
                t!(
                    "dash.modelos.arquivo_escolhido",
                    nome = nome_do_arquivo(&cur_full)
                )
                .into(),
                cur.clone(),
            ));
        }
        opts.push((
            t!("dash.modelos.opcao_escolher_arquivo").into(),
            PICK.into(),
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
    }

    fn so_escolher_arquivo(opts: &[(String, String)]) -> bool {
        opts.iter().all(|o| o.1.is_empty() || o.1 == PICK) && opts.iter().any(|o| o.1 == PICK)
    }

    /// Nos seletores de modelo da placa e do processador: a lista só oferece "Escolher arquivo…".
    fn so_oferece_arquivo(&self, opts: &[(String, String)]) -> bool {
        (self.key == "model_gpu" || self.key == "model_cpu") && Self::so_escolher_arquivo(opts)
    }

    fn ajustar_botao_arquivo(&self, opts: &[(String, String)], refresh: Rc<dyn Fn()>) {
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

    /// `fill` com os modelos que a página já conhece (`data` é a resposta do `--modelos`).
    fn fill_de(&self, data: &Value, fallback: &str, refresh: Rc<dyn Fn()>) {
        let lista = |chave: &str| data[chave].as_array().cloned().unwrap_or_default();
        self.fill(&lista("locais"), &lista("catalogo"), fallback, refresh);
    }
}

/// "Qwen 3.5 4B · 2,6 GB" (nome do catálogo) ou "arquivo-sem-gguf · 732 MB".
fn model_label(m: &Value, catalog: &[Value]) -> String {
    let (nome, tamanho) = modelo_local(m, catalog);
    format!("{nome} · {tamanho}")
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
    let choices: Choices = Rc::new(RefCell::new(Vec::new()));

    let more_cat: Rc<RefCell<Option<Rc<Recomendados>>>> = Rc::new(RefCell::new(None));
    let refresh_slot: RefreshSlot = Rc::new(RefCell::new(None));
    let preencher: Rc<dyn Fn()> = {
        let (data, choices, refresh_slot) = (data.clone(), choices.clone(), refresh_slot.clone());
        Rc::new(move || {
            let refresh = refresh_slot
                .borrow()
                .clone()
                .expect("refresh da página de modelos");
            for (c, fallback) in choices.borrow().iter() {
                c.fill_de(&data.borrow(), fallback, refresh.clone());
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
                      fallback: String| {
        let row = adw::ComboRow::new();
        row.set_title(title);
        row.set_subtitle(subtitle);
        // Fechado: corta no meio (começo e fim do nome à vista). Aberto: nome inteiro.
        row.set_factory(Some(&label_factory(true)));
        row.set_list_factory(Some(&label_factory(false)));
        let c = Rc::new(ModelChoice {
            row: row.clone(),
            key,
            kind,
            default_label,
            options: RefCell::new(Vec::new()),
            filling: Cell::new(false),
            btn_arquivo: RefCell::new(None),
        });
        c.fill_de(&data.borrow(), &fallback, refresh.clone());
        let (c2, refresh2) = (c.clone(), refresh.clone());
        row.connect_selected_notify(move |r| {
            if c2.filling.get() {
                return;
            }
            let value = c2
                .options
                .borrow()
                .get(r.selected() as usize)
                .map(|o| o.1.clone())
                .unwrap_or_default();
            if value == PICK {
                pick_file(r, key, refresh2.clone());
                return;
            }
            if conf::get(key).unwrap_or_default() != value {
                ajustes::salvar_conf(key, &value);
                restart_ai();
            }
        });
        group.add(&row);
        choices.borrow_mut().push((c, fallback));
    };

    let d = data.borrow().clone();

    // ---- Motor e placa de vídeo
    let run = grupo(
        &t!("dash.modelos.motor_grupo_titulo"),
        Some(&t!("dash.modelos.motor_grupo_desc")),
    );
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
    );
    add_choice(
        &def,
        &t!("dash.modelos.cpu_titulo"),
        &t!("dash.modelos.cpu_desc"),
        "model_cpu",
        "texto",
        None,
        esc["cpu"].as_str().unwrap_or("").into(),
    );
    // O modelo de cada função não se escolhe mais aqui: fica na lista de funções da página Inteligência artificial.
    def.add(&linha_link(
        &t!("dash.modelos.funcoes_link_titulo"),
        &t!("dash.modelos.funcoes_link_desc"),
        Destino::Ia,
    ));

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
    );
    add_choice(
        &extra,
        &t!("dash.modelos.embed_titulo"),
        &t!("dash.modelos.embed_desc"),
        "model_embed",
        "embed",
        Some(t!("dash.modelos.opcao_padrao_embed").into()),
        String::new(),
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
        .com(&extra)
        .com(&dl)
        .construir();

    if recarregar_ao_map {
        widget.connect_map({
            let refresh = refresh.clone();
            move |_| refresh()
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

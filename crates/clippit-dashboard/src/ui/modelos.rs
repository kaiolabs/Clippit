//! Página "Modelos de IA": onde roda, o modelo padrão, um modelo para cada
//! tarefa, visão e busca, e baixar modelos (catálogo ou qualquer .gguf do
//! Hugging Face). Quem sabe de tudo é o `clippit-correct --modelos` (JSON).

use super::backend::{corrector, run_async, stream};
use super::conf;
use super::esforco;
use super::ia_ref::{
    chave_e_tarefa_modelo, corretor_rejeita_referencia, iguais_outras_tarefas, is_referencia_nuvem,
    mapa_rapido_de_provedores, nome_programa_corretor, parse_referencia_nuvem, rotulo_curto_nuvem,
    texto_aviso_corretor, OPCAO_NUVEM,
};
use super::provedores;
use super::provedores::seletor::agente::{
    rotulo_acesso_id, rotulo_modo_curto, CHAVE_ACESSO, CHAVE_MODO,
};
use super::style;
use adw::prelude::*;
use gtk::prelude::*;
use libadwaita as adw;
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
    kind: &'static str,                  // texto, visao ou embed
    default_label: Option<&'static str>, // opção sem arquivo (valor vazio)
    permite_nuvem: bool,
    /// Terceiro campo: copiar `esforco_<tarefa>` desta tarefa ao escolher.
    options: RefCell<Vec<(String, String, Option<&'static str>)>>,
    filling: Cell<bool>,
    /// O atalho do esforço, ao lado do modelo (só nas tarefas que podem usar a nuvem): "Esforço · Baixo" abre as
    /// pílulas sem passar pelo seletor grande.
    chip: Option<gtk::MenuButton>,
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
    ) {
        let mut opts: Vec<(String, String, Option<&'static str>)> = Vec::new();
        if let Some(d) = self.default_label {
            opts.push((d.to_string(), String::new(), None));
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
            opts.push((format!("{name} (arquivo escolhido)"), cur.clone(), None));
        }
        if self.permite_nuvem {
            for (origem, rotulo, referencia) in iguais_outras_tarefas(self.key, Some(rapido)) {
                if referencia != cur && !opts.iter().any(|o| o.1 == referencia) {
                    opts.push((rotulo, referencia, Some(origem)));
                }
            }
            opts.push(("Escolher modelo…".into(), OPCAO_NUVEM.into(), None));
        }
        opts.push(("Escolher arquivo…".into(), PICK.into(), None));
        self.filling.set(true);
        let names: Vec<&str> = opts.iter().map(|o| o.0.as_str()).collect();
        self.row.set_model(Some(&gtk::StringList::new(&names)));
        let sel = opts
            .iter()
            .position(|o| o.1 == cur || o.1 == cur_full)
            .unwrap_or(0);
        self.row.set_selected(sel as u32);
        *self.options.borrow_mut() = opts;
        self.filling.set(false);
        if self.key == "modelo_chat" {
            self.row
                .set_subtitle(&subtitulo_chat(&subtitulo_chat_agente()));
        }
        self.atualizar_chip();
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
        chip.set_label(&format!(
            "Esforço · {}",
            guardado
                .as_deref()
                .map_or("Auto".to_string(), esforco::rotulo_pilula)
        ));
        chip.set_popover(Some(&popover_esforco(
            &niveis,
            guardado.as_deref(),
            chave,
            self.refazer.clone(),
        )));
        chip.set_visible(true);
    }

    /// `fill` com os modelos que a página já conhece (`data` é a resposta do `--modelos`).
    fn fill_de(&self, data: &Value, fallback: &str, rapido: &HashMap<String, bool>) {
        let lista = |chave: &str| data[chave].as_array().cloned().unwrap_or_default();
        self.fill(&lista("locais"), &lista("catalogo"), fallback, rapido);
    }
}

/// Onde cada tarefa de IA é usada, para quem escolhe o modelo saber o que está trocando.
const DESCRICAO_CORRETOR: &str = "Corrige o que você digita em qualquer campo (Alt+O e Alt+S)";
const DESCRICAO_CHAT: &str = "Conversa do Alt+I e o \"?\" no lançador";
const DESCRICAO_ASSISTENTE: &str = "Alt+K: lê a conversa em foco e sugere a sua resposta";
const DESCRICAO_ACOES: &str = "Alt+A: resume, traduz, explica ou reescreve o texto selecionado";
const DESCRICAO_DOUTOR: &str = "Analisa os erros novos do Clippit em segundo plano";

/// A descrição do Chat, com o que ele faz quando o modelo é um programa que trabalha sozinho.
fn subtitulo_chat(agente: &str) -> String {
    if agente.is_empty() {
        DESCRICAO_CHAT.to_string()
    } else {
        format!("{DESCRICAO_CHAT} · {agente}")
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
    let titulo = gtk::Label::new(Some("Esforço"));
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
        let texto = nivel
            .as_deref()
            .map_or("Auto".to_string(), esforco::rotulo_pilula);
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
                frase.set_text(match &nivel {
                    Some(n) => esforco::descricao(n),
                    None => "O programa decide o nível de esforço para esta tarefa.",
                });
                if montando.get() {
                    return;
                }
                let novo = nivel.unwrap_or_default();
                if conf::get(&chave).unwrap_or_default().trim() != novo {
                    conf::set(&chave, &novo);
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
    frase.set_text(match &linhas[posicao] {
        Some(n) => esforco::descricao(n),
        None => "O programa decide o nível de esforço para esta tarefa.",
    });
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
        conf::set(&chave, "");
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

pub fn create_page() -> gtk::Widget {
    let page = adw::PreferencesPage::new();
    let data = Rc::new(RefCell::new(info()));
    let rapido: Rc<RefCell<HashMap<String, bool>>> = Rc::new(RefCell::new(HashMap::new()));
    let choices: Choices = Rc::new(RefCell::new(Vec::new()));
    // Refaz o aviso do Corretor (ligado mais abaixo, quando a linha dele existe): roda sempre que as escolhas
    // são refeitas, para o aviso não ficar de pé depois que o modelo foi trocado.
    let ao_refazer: Refazer = Rc::new(RefCell::new(None));

    // Põe em todas as escolhas o que está no corretor.conf, com os modelos que já conhecemos.
    let preencher: Rc<dyn Fn()> = {
        let (data, choices, rapido, ao_refazer) = (
            data.clone(),
            choices.clone(),
            rapido.clone(),
            ao_refazer.clone(),
        );
        Rc::new(move || {
            for (c, fallback) in choices.borrow().iter() {
                c.fill_de(&data.borrow(), fallback, &rapido.borrow());
            }
            let f = ao_refazer.borrow().clone();
            if let Some(f) = f {
                f();
            }
        })
    };
    // Procura os modelos de novo e refaz as escolhas (depois de baixar ou escolher arquivo).
    let refresh: Rc<dyn Fn()> = {
        let (data, preencher) = (data.clone(), preencher.clone());
        Rc::new(move || {
            *data.borrow_mut() = info();
            preencher();
        })
    };

    let add_choice = |group: &adw::PreferencesGroup,
                      title: &str,
                      subtitle: &str,
                      key: &'static str,
                      kind: &'static str,
                      default_label: Option<&'static str>,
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
            b.set_tooltip_text(Some("Quanto o modelo raciocina nesta tarefa"));
            b.update_property(&[gtk::accessible::Property::Label("Esforço do modelo")]);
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
            refazer: Rc::new(RefCell::new(None)),
        });
        // O atalho de esforço muda o nome do modelo ("… · esforço Alto"): refaz depois do clique, não durante.
        *c.refazer.borrow_mut() = Some(Rc::new({
            let (c, data, fallback, rapido) =
                (c.clone(), data.clone(), fallback.clone(), rapido.clone());
            move || {
                let (c, data, fallback, rapido) =
                    (c.clone(), data.clone(), fallback.clone(), rapido.clone());
                gtk::glib::idle_add_local_once(move || {
                    c.fill_de(&data.borrow(), &fallback, &rapido.borrow())
                });
            }
        }));
        c.fill_de(&data.borrow(), &fallback, &rapido.borrow());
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
                let dialog = adw::MessageDialog::new(
                    parent.as_ref(),
                    Some("Corretor não pode usar este programa"),
                    Some(
                        "O Corretor precisa responder em menos de 1 segundo. Escolha outro modelo.",
                    ),
                );
                dialog.add_response("ok", "Entendi");
                dialog.set_default_response(Some("ok"));
                dialog.present();
                let (c3, data3, fallback3, rapido3) = (
                    c2.clone(),
                    data2.clone(),
                    fallback2.clone(),
                    rapido2.clone(),
                );
                gtk::glib::idle_add_local_once(move || {
                    c3.fill_de(&data3.borrow(), &fallback3, &rapido3.borrow());
                });
                return;
            }
            if conf::get(key).unwrap_or_default() != value {
                conf::set(key, &value);
                if let Some(origem) = copiar_esforco_de {
                    let de = conf::get(&esforco::chave(origem));
                    let para = chave_e_tarefa_modelo(key).map(|(t, _)| esforco::chave(t));
                    if let (Some(para), Some(nivel)) = (para, de) {
                        if nivel.trim().is_empty() {
                            if conf::get(&para).is_some_and(|v| !v.trim().is_empty()) {
                                conf::set(&para, "");
                            }
                        } else {
                            conf::set(&para, &nivel);
                        }
                    }
                } else if !is_referencia_nuvem(&value) {
                    esquecer_esforco(key);
                }
                restart_ai();
                // A linha de nuvem de antes (com o esforço que ela mostrava) já não vale: o menu é refeito
                // com o que ficou gravado, fora deste aviso, que ainda está tratando a escolha.
                let (c3, data3, fallback3, rapido4) = (
                    c2.clone(),
                    data2.clone(),
                    fallback2.clone(),
                    rapido2.clone(),
                );
                let ao_refazer3 = ao_refazer2.clone();
                gtk::glib::idle_add_local_once(move || {
                    c3.fill_de(&data3.borrow(), &fallback3, &rapido4.borrow());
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
    let run = adw::PreferencesGroup::new();
    run.set_title("Onde roda");
    run.set_description(Some(
        "Os modelos locais rodam no seu computador. A nuvem só é usada se você ligar em Provedores de IA.",
    ));
    if d["llama"].is_null() {
        run.add(&download_row(
            "Motor da IA (llama.cpp)",
            "Ainda não instalado: sem ele os modelos não rodam",
            false,
            vec!["--instalar-llama".into()],
            refresh.clone(),
        ));
    }
    let device = adw::ComboRow::new();
    device.set_title("Placa ou processador");
    device.set_subtitle("Automático usa a placa NVIDIA só quando ela está livre");
    let mut options: Vec<(&'static str, &'static str)> = vec![("auto", "Automático")];
    for g in gpus(&d) {
        match g.as_str() {
            "nvidia" => options.push(("nvidia", "Placa de vídeo NVIDIA")),
            "amd" => options.push(("amd", "Placa de vídeo AMD")),
            "intel" => options.push(("intel", "Placa integrada Intel")),
            _ => {}
        }
    }
    options.push(("cpu", "Só processador"));
    device.set_model(Some(&gtk::StringList::new(
        &options.iter().map(|o| o.1).collect::<Vec<_>>(),
    )));
    let current = conf::get("device").unwrap_or_else(|| "auto".into());
    device.set_selected(options.iter().position(|o| o.0 == current).unwrap_or(0) as u32);
    device.connect_selected_notify(move |row| {
        conf::set("device", options[row.selected() as usize].0);
        restart_ai();
    });
    run.add(&device);
    page.add(&run);

    // ---- Modelo padrão
    let def = adw::PreferencesGroup::new();
    def.set_title("Modelo padrão");
    def.set_description(Some(
        "Usado pelas tarefas que estão em \"Padrão\" logo abaixo.",
    ));
    let esc = &d["escolhidos"];
    add_choice(
        &def,
        "Na placa de vídeo",
        "Maior = mais esperto, mas usa mais memória da placa",
        "model_gpu",
        "texto",
        None,
        esc["gpu"].as_str().unwrap_or("").into(),
        false,
    );
    add_choice(
        &def,
        "No processador",
        "Usado em modo jogo ou sem placa livre; pequeno é mais rápido",
        "model_cpu",
        "texto",
        None,
        esc["cpu"].as_str().unwrap_or("").into(),
        false,
    );
    page.add(&def);

    // ---- Um modelo por tarefa
    let tasks = adw::PreferencesGroup::new();
    tasks.set_title("Modelo de cada tarefa");
    tasks.set_description(Some(
        "Trocar de modelo entre uma tarefa e outra leva alguns segundos. Um modelo que não cabe na placa roda no processador.",
    ));
    let banner_corretor = adw::ActionRow::new();
    banner_corretor.set_visible(false);
    banner_corretor.add_css_class("clip-aviso");
    banner_corretor.set_title("Este modelo não serve para o Corretor");
    let aviso_icone = gtk::Image::from_icon_name("dialog-warning-symbolic");
    aviso_icone.add_css_class("clip-aviso-icone");
    banner_corretor.add_prefix(&aviso_icone);
    let banner_btn = gtk::Button::with_label("Trocar modelo");
    banner_btn.add_css_class("clip-nivel");
    banner_btn.set_valign(gtk::Align::Center);
    banner_btn.update_property(&[gtk::accessible::Property::Label("Trocar modelo")]);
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
    banner_btn.connect_clicked({
        let page = page.clone();
        move |_| {
            let win = page.root().and_downcast::<gtk::Window>();
            provedores::escolher_modelo_nuvem(win, Some("corretor"), Rc::new(|_| {}));
        }
    });
    for (key, title, descricao) in [
        ("modelo_corretor", "Corretor", DESCRICAO_CORRETOR),
        ("modelo_chat", "Chat com a IA", DESCRICAO_CHAT),
        (
            "modelo_assistente",
            "Assistente de resposta",
            DESCRICAO_ASSISTENTE,
        ),
        ("modelo_acoes", "Ações no texto", DESCRICAO_ACOES),
        ("modelo_doutor", "Doutor", DESCRICAO_DOUTOR),
    ] {
        add_choice(
            &tasks,
            title,
            descricao,
            key,
            "texto",
            Some("Padrão"),
            String::new(),
            true,
        );
    }
    page.add(&tasks);

    // ---- Visão e busca
    let extra = adw::PreferencesGroup::new();
    extra.set_title("Visão e busca");
    add_choice(
        &extra,
        "Visão (ler prints e imagens)",
        "Automático = o mmproj que combina com o modelo da placa",
        "model_visao",
        "visao",
        Some("Automático"),
        String::new(),
        false,
    );
    add_choice(
        &extra,
        "Busca por significado",
        "Acha respostas parecidas para o assistente (Alt+K)",
        "model_embed",
        "embed",
        Some("Padrão (Qwen3 Embedding)"),
        String::new(),
        false,
    );
    page.add(&extra);

    // ---- Baixar
    let dl = adw::PreferencesGroup::new();
    dl.set_title("Baixar modelos");
    dl.set_description(Some(
        "Ficam em ~/.local/share/clippit/models. Qualquer modelo GGUF funciona.",
    ));
    let more = adw::ExpanderRow::new();
    more.set_title("Recomendados");
    more.set_subtitle("Testados com o Clippit");
    more.add_action(&style::seta_expansor(&more));
    for m in d["catalogo"].as_array().into_iter().flatten() {
        more.add_row(&download_row(
            m["nome"].as_str().unwrap_or(""),
            &format!("{} · {} MB", m["nota"].as_str().unwrap_or(""), m["mb"]),
            m["baixado"].as_bool() == Some(true),
            vec!["--baixar".into(), m["id"].as_str().unwrap_or("").into()],
            refresh.clone(),
        ));
    }
    dl.add(&more);

    // Qualquer modelo do Hugging Face: link ou "org/repositório".
    let search = adw::EntryRow::new();
    search.set_title(
        "Outro modelo: link ou repositório do Hugging Face (ex.: unsloth/Qwen3.5-9B-GGUF)",
    );
    let go = gtk::Button::with_label("Procurar");
    go.add_css_class("clip-btn");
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
            go.set_label("Procurando…");
            let (dl, results, refresh, go) =
                (dl.clone(), results.clone(), refresh.clone(), go.clone());
            run_async(&["--hf-arquivos", text.trim()], move |out| {
                go.set_sensitive(true);
                go.set_label("Procurar");
                let v: Value = serde_json::from_str(&out).unwrap_or(Value::Null);
                let err = if v.is_null() {
                    Some("não consegui falar com o Hugging Face")
                } else {
                    v["erro"].as_str()
                };
                if let Some(e) = err {
                    let row = adw::ActionRow::new();
                    row.set_title("Nada encontrado");
                    row.set_subtitle(e);
                    dl.add(&row);
                    results.borrow_mut().push(row);
                    return;
                }
                for f in v["arquivos"].as_array().into_iter().flatten() {
                    let size = f["mb"]
                        .as_u64()
                        .map(|mb| format!("{mb} MB"))
                        .unwrap_or_else(|| "tamanho desconhecido".into());
                    let name = f["arquivo"].as_str().unwrap_or("");
                    let low = name.to_lowercase();
                    let hint = if low.contains("mmproj") {
                        " · visão"
                    } else if low.contains("embed") {
                        " · busca"
                    } else {
                        ""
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
    page.add(&dl);

    run_async(&["--provedores"], {
        let rapido = rapido.clone();
        let atualizar_banner = atualizar_banner.clone();
        move |out| {
            let dados = super::ia_ref::parse_json_resposta(&out);
            *rapido.borrow_mut() = mapa_rapido_de_provedores(&dados);
            atualizar_banner();
        }
    });

    // A escolha de uma tarefa também muda na página Provedores: ao voltar para esta, mostra o gravado.
    page.connect_map({
        let preencher = preencher.clone();
        let atualizar_banner = atualizar_banner.clone();
        move |_| {
            preencher();
            atualizar_banner();
        }
    });

    page.upcast()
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
    let label = if args.first().map(|a| a.as_str()) == Some("--instalar-llama") {
        "Instalar"
    } else {
        "Baixar"
    };
    let btn = gtk::Button::with_label(if done { "Baixado" } else { label });
    btn.add_css_class("clip-btn");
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
                b2.set_label(if ok {
                    "Pronto"
                } else {
                    "Falhou — tente de novo"
                });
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
    let parent = row.root().and_downcast::<gtk::Window>();
    let dialog = gtk::FileChooserNative::new(
        Some("Escolher um modelo (.gguf)"),
        parent.as_ref(),
        gtk::FileChooserAction::Open,
        Some("Escolher"),
        Some("Cancelar"),
    );
    let filter = gtk::FileFilter::new();
    filter.set_name(Some("Modelos GGUF"));
    filter.add_pattern("*.gguf");
    dialog.add_filter(&filter);
    let keep = Rc::new(RefCell::new(Some(dialog.clone())));
    dialog.connect_response(move |d, resp| {
        if resp == gtk::ResponseType::Accept {
            if let Some(path) = d.file().and_then(|f| f.path()) {
                conf::set(key, &path.to_string_lossy());
                restart_ai();
            }
        }
        refresh(); // volta a mostrar a escolha atual (ou a nova)
        keep.borrow_mut().take();
    });
    dialog.show();
}

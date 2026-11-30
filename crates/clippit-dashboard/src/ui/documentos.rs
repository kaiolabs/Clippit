//! Página Documentos: pastas locais para RAG, índice e busca semântica no histórico.

use super::backend::{corrector, run_async_stdin};
use super::conf;
use adw::prelude::*;
use chrono::{Local, NaiveDateTime};
use clippit_core::privacy::{apagar_indice_documentos, apagar_vetores_historico};
use gtk::prelude::*;
use libadwaita as adw;
use serde_json::Value;
use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::rc::Rc;

const SUB_DOCS_OK: &str =
    "Busca por significado nas pastas que você escolher e responde com trechos e fontes. Tudo roda no seu computador.";
const SUB_SEM_HIST_OK: &str =
    "Precisa da IA ligada e do modelo de busca. O índice guarda só números, nunca o texto copiado.";
const SUB_SEM_HIST_IA_OFF: &str = "A IA está desligada em Geral";

/// Lê `docs_pastas` do corretor.conf (separador `:`).
pub fn parse_docs_pastas(raw: &str) -> Vec<String> {
    raw.split(':')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect()
}

/// Mesma regra do `clippit-correct` / `conf::valor_bool` para `docs_ativo`.
pub fn docs_ativo_ligado(texto: &str) -> bool {
    conf::valor_bool(texto).unwrap_or(false)
}

pub fn expandir_tilde(caminho: &str, home: &Path) -> String {
    let t = caminho.trim();
    if let Some(rest) = t.strip_prefix("~/") {
        home.join(rest).to_string_lossy().into_owned()
    } else if t == "~" {
        home.to_string_lossy().into_owned()
    } else {
        t.to_string()
    }
}

/// Normaliza caminho para gravar em `docs_pastas` (`~` permitido; sem `:` nem barra no fim).
pub fn normalizar_pasta_entrada(raw: &str, home: &Path) -> Result<String, &'static str> {
    let t = raw.trim();
    if t.is_empty() {
        return Err("Caminho vazio");
    }
    if t.contains(':') {
        return Err("O caminho não pode conter dois pontos");
    }
    let _ = home;
    let p = t.trim_end_matches('/').to_string();
    if p.is_empty() {
        return Err("Caminho vazio");
    }
    if Path::new(&p).is_absolute() || p.starts_with('~') {
        Ok(p)
    } else {
        Err("Use um caminho absoluto ou começando com ~")
    }
}

pub fn deduplicar_pastas(pastas: &[String], home: &Path) -> Vec<String> {
    let mut visto = HashSet::new();
    let mut out = Vec::new();
    for p in pastas {
        let n = p.trim().trim_end_matches('/').to_string();
        if n.is_empty() {
            continue;
        }
        let chave = expandir_tilde(&n, home);
        if visto.insert(chave) {
            out.push(n);
        }
    }
    out
}

pub fn gravar_docs_pastas(pastas: &[String]) {
    let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("/"));
    let limpas = deduplicar_pastas(pastas, &home);
    conf::set("docs_pastas", &limpas.join(":"));
}

fn compactar_home(caminho: &str, home: &Path) -> String {
    let p = Path::new(caminho);
    if let Ok(canon) = p.canonicalize() {
        if let Ok(rest) = canon.strip_prefix(home) {
            if rest.as_os_str().is_empty() {
                return "~".into();
            }
            return format!("~{}", rest.to_string_lossy());
        }
        return canon.to_string_lossy().into_owned();
    }
    caminho.to_string()
}

/// Monta a linha de status a partir do JSON de `--documentos-status`.
pub fn formatar_linha_status(v: &Value) -> String {
    if let Some(e) = v.get("erro").and_then(|x| x.as_str()) {
        return e.to_string();
    }
    if let Some(m) = mensagem_de_falha(v) {
        return m;
    }
    if v.get("indexando").and_then(|x| x.as_bool()) == Some(true) {
        return "Indexando…".into();
    }
    let arquivos = v.get("arquivos").and_then(|x| x.as_u64()).unwrap_or(0);
    let trechos = v.get("trechos").and_then(|x| x.as_u64()).unwrap_or(0);
    let ultima = v.get("ultima");
    if arquivos == 0 && trechos == 0 {
        let sem_data = ultima.is_none() || ultima == Some(&Value::Null);
        if sem_data {
            return "Ainda não indexado".into();
        }
    }
    let mut linha = format!("{arquivos} arquivos · {trechos} trechos");
    if let Some(u) = ultima.and_then(|x| x.as_str()) {
        if let Some(h) = formatar_ultima_atualizacao(u) {
            linha.push_str(&format!(" · Última atualização: {h}"));
        }
    }
    linha
}

/// Texto para quando o `clippit-correct` respondeu que não deu (`ok: false` ao indexar, ou
/// `motivo: "erro"` em qualquer rota); `None` se a resposta é normal.
pub fn mensagem_de_falha(v: &Value) -> Option<String> {
    let motivo = v.get("motivo").and_then(|x| x.as_str());
    let detalhe = v.get("detalhe").and_then(|x| x.as_str()).unwrap_or("");
    match motivo {
        Some("erro") if detalhe.is_empty() => Some("Não consegui falar com o Clippit.".into()),
        Some("erro") => Some(format!("Não consegui falar com o Clippit: {detalhe}")),
        Some("desligado") => Some("Ligue \"Perguntar aos meus documentos\" primeiro.".into()),
        Some("sem_pastas") => Some("Adicione uma pasta primeiro.".into()),
        _ => None,
    }
}

pub fn formatar_ultima_atualizacao(iso: &str) -> Option<String> {
    let naive = NaiveDateTime::parse_from_str(iso, "%Y-%m-%dT%H:%M:%S").ok()?;
    let dt = naive.and_local_timezone(Local).single()?;
    let hoje = Local::now().date_naive();
    if dt.date_naive() == hoje {
        Some(format!("hoje {}", dt.format("%H:%M")))
    } else {
        Some(dt.format("%d/%m %H:%M").to_string())
    }
}

fn parse_status_json(stdout: &str) -> Value {
    let t = stdout.trim();
    if t.is_empty() {
        return serde_json::json!({"erro": "Sem resposta do clippit-correct"});
    }
    serde_json::from_str(t).unwrap_or_else(|_| serde_json::json!({"erro": "Resposta inválida"}))
}

fn ia_ligada() -> bool {
    conf::get_bool("ia", true)
}

fn repintar_pastas(list: &gtk::ListBox, pastas: &[String], remover: Rc<dyn Fn(usize)>) {
    while let Some(row) = list.row_at_index(0) {
        list.remove(&row);
    }
    for (i, caminho) in pastas.iter().enumerate() {
        let nome = Path::new(caminho)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| caminho.clone());
        let row = adw::ActionRow::new();
        row.set_title(&nome);
        row.set_subtitle(caminho);
        let rm = gtk::Button::from_icon_name("list-remove-symbolic");
        rm.set_valign(gtk::Align::Center);
        rm.add_css_class("flat");
        let cb = Rc::clone(&remover);
        let idx = i;
        rm.connect_clicked(move |_| cb(idx));
        row.add_suffix(&rm);
        row.set_activatable_widget(Some(&rm));
        list.append(&row);
    }
}

type RemoverSlot = Rc<RefCell<Option<Rc<dyn Fn(usize)>>>>;
type ConsultarSlot = Rc<RefCell<Option<Rc<dyn Fn()>>>>;

pub fn create_page() -> gtk::Widget {
    let page = adw::PreferencesPage::new();
    let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("/"));
    let docs_on = conf::get("docs_ativo")
        .map(|s| docs_ativo_ligado(&s))
        .unwrap_or(false);
    let pastas: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(parse_docs_pastas(
        &conf::get("docs_pastas").unwrap_or_default(),
    )));

    let indexando = Rc::new(Cell::new(false));
    let poll_source: Rc<RefCell<Option<gtk::glib::SourceId>>> = Rc::new(RefCell::new(None));

    let parar_poll = {
        let poll_source = poll_source.clone();
        let indexando = indexando.clone();
        Rc::new(move || {
            indexando.set(false);
            if let Some(id) = poll_source.borrow_mut().take() {
                id.remove();
            }
        })
    };

    // --- Perguntar aos meus documentos ---
    let g_docs = adw::PreferencesGroup::new();
    g_docs.set_title("Perguntar aos meus documentos");
    let row_docs = adw::ActionRow::new();
    row_docs.set_title("Perguntar aos meus documentos");
    let sw_docs = gtk::Switch::new();
    sw_docs.set_active(docs_on);
    sw_docs.set_valign(gtk::Align::Center);
    row_docs.add_suffix(&sw_docs);
    row_docs.set_activatable_widget(Some(&sw_docs));
    g_docs.add(&row_docs);
    page.add(&g_docs);

    let atualizar_sub_docs = {
        let row = row_docs.clone();
        let pastas = pastas.clone();
        let sw = sw_docs.clone();
        Rc::new(move || {
            if sw.is_active() && pastas.borrow().is_empty() {
                row.set_subtitle("Escolha ao menos uma pasta");
            } else {
                row.set_subtitle(SUB_DOCS_OK);
            }
        })
    };
    atualizar_sub_docs();

    // --- Pastas ---
    let g_pastas = adw::PreferencesGroup::new();
    g_pastas.set_title("Pastas");
    let lista_pastas = gtk::ListBox::new();
    lista_pastas.set_selection_mode(gtk::SelectionMode::None);
    lista_pastas.add_css_class("boxed-list");

    let aviso_pasta = gtk::Label::new(None);
    aviso_pasta.add_css_class("error");
    aviso_pasta.set_halign(gtk::Align::Start);
    aviso_pasta.set_margin_start(12);
    aviso_pasta.set_margin_bottom(6);
    aviso_pasta.set_wrap(true);

    let btn_index = gtk::Button::with_label("Indexar agora");
    btn_index.set_valign(gtk::Align::Center);
    btn_index.set_sensitive(docs_on && !pastas.borrow().is_empty());

    let status_idx = gtk::Label::new(Some("—"));
    status_idx.add_css_class("dim-label");
    status_idx.set_halign(gtk::Align::Start);
    status_idx.set_wrap(true);
    status_idx.set_xalign(0.0);

    let atualizar_btn_index = {
        let sw = sw_docs.clone();
        let pastas = pastas.clone();
        let btn = btn_index.clone();
        let indexando = indexando.clone();
        Rc::new(move || {
            btn.set_sensitive(sw.is_active() && !pastas.borrow().is_empty() && !indexando.get());
        })
    };

    let remover_slot: RemoverSlot = Rc::new(RefCell::new(None));

    let repintar = {
        let lista = lista_pastas.clone();
        let pastas = pastas.clone();
        let remover_slot = remover_slot.clone();
        Rc::new(move || {
            let rm = remover_slot
                .borrow()
                .as_ref()
                .expect("remover_pasta")
                .clone();
            repintar_pastas(&lista, &pastas.borrow(), rm);
        })
    };

    {
        let pastas = pastas.clone();
        let aviso = aviso_pasta.clone();
        let atualizar_sub = atualizar_sub_docs.clone();
        let atualizar_btn = atualizar_btn_index.clone();
        let repintar = repintar.clone();
        let f: Rc<dyn Fn(usize)> = Rc::new(move |idx| {
            {
                let mut p = pastas.borrow_mut();
                if idx < p.len() {
                    p.remove(idx);
                    gravar_docs_pastas(&p);
                }
            }
            aviso.set_text("");
            atualizar_sub();
            atualizar_btn();
            repintar();
        });
        *remover_slot.borrow_mut() = Some(Rc::clone(&f));
    }
    repintar();

    let add_row = adw::ActionRow::new();
    add_row.set_title("Adicionar pasta…");
    let add_btn = gtk::Button::from_icon_name("list-add-symbolic");
    add_btn.set_valign(gtk::Align::Center);
    add_btn.add_css_class("flat");
    add_row.add_suffix(&add_btn);
    add_row.set_activatable_widget(Some(&add_btn));

    add_btn.connect_clicked({
        let pastas = pastas.clone();
        let home = home.clone();
        let aviso = aviso_pasta.clone();
        let atualizar_sub = atualizar_sub_docs.clone();
        let atualizar_btn = atualizar_btn_index.clone();
        let repintar = repintar.clone();
        let add_row_win = add_row.clone();
        move |_| {
            let parent = add_row_win.root().and_downcast::<gtk::Window>();
            let chooser = gtk::FileChooserNative::new(
                Some("Escolher pasta"),
                parent.as_ref(),
                gtk::FileChooserAction::SelectFolder,
                Some("Escolher"),
                Some("Cancelar"),
            );
            let pastas = pastas.clone();
            let home = home.clone();
            let aviso = aviso.clone();
            let atualizar_sub = atualizar_sub.clone();
            let atualizar_btn = atualizar_btn.clone();
            let repintar = repintar.clone();
            chooser.connect_response(move |d, resp| {
                if resp == gtk::ResponseType::Accept {
                    if let Some(path) = d.file().and_then(|f| f.path()) {
                        let raw = path.to_string_lossy();
                        match normalizar_pasta_entrada(&raw, &home) {
                            Err(msg) => aviso.set_text(msg),
                            Ok(mut norm) => {
                                if let Ok(canon) = Path::new(raw.as_ref()).canonicalize() {
                                    norm = compactar_home(&canon.to_string_lossy(), &home);
                                }
                                let mut ps = pastas.borrow_mut();
                                let key = expandir_tilde(&norm, &home);
                                if ps
                                    .iter()
                                    .any(|p| p == &norm || expandir_tilde(p, &home) == key)
                                {
                                    aviso.set_text("Essa pasta já está na lista.");
                                } else {
                                    ps.push(norm);
                                    gravar_docs_pastas(&ps);
                                    aviso.set_text("");
                                }
                                repintar();
                                atualizar_sub();
                                atualizar_btn();
                            }
                        }
                    }
                }
            });
            chooser.show();
        }
    });

    g_pastas.add(&aviso_pasta);
    g_pastas.add(&lista_pastas);
    g_pastas.add(&add_row);
    page.add(&g_pastas);

    // --- Índice ---
    let g_idx = adw::PreferencesGroup::new();
    g_idx.set_title("Índice");
    let row_status = adw::ActionRow::new();
    row_status.set_title("Status do índice");
    row_status.add_suffix(&btn_index);
    row_status.set_activatable_widget(Some(&btn_index));
    let status_box = gtk::Box::new(gtk::Orientation::Vertical, 4);
    status_box.set_margin_start(12);
    status_box.set_margin_end(12);
    status_box.set_margin_bottom(8);
    status_box.append(&status_idx);
    g_idx.add(&row_status);
    g_idx.add(&status_box);
    page.add(&g_idx);

    let consultar_slot: ConsultarSlot = Rc::new(RefCell::new(None));

    let aplicar_status = {
        let label = status_idx.clone();
        let indexando_c = indexando.clone();
        let atualizar_btn = atualizar_btn_index.clone();
        let parar_poll = parar_poll.clone();
        let poll_source = poll_source.clone();
        let consultar = consultar_slot.clone();
        Rc::new(move |json: Value| {
            let ind = json.get("indexando").and_then(|x| x.as_bool()) == Some(true);
            indexando_c.set(ind);
            label.set_text(&formatar_linha_status(&json));
            atualizar_btn();
            if ind {
                if poll_source.borrow().is_none() {
                    let consultar = consultar.clone();
                    let indexando_c = indexando_c.clone();
                    let parar_poll = parar_poll.clone();
                    let id = gtk::glib::timeout_add_seconds_local(2, move || {
                        if indexando_c.get() {
                            if let Some(f) = consultar.borrow().as_ref() {
                                f();
                            }
                            gtk::glib::ControlFlow::Continue
                        } else {
                            parar_poll();
                            gtk::glib::ControlFlow::Break
                        }
                    });
                    *poll_source.borrow_mut() = Some(id);
                }
            } else {
                parar_poll();
            }
        })
    };

    let consultar_real: Rc<dyn Fn()> = {
        let aplicar = aplicar_status.clone();
        let parar_poll = parar_poll.clone();
        Rc::new(move || {
            let exe = corrector();
            if exe.is_file() {
                run_async_stdin(&["--documentos-status"], "{}", {
                    let aplicar = aplicar.clone();
                    move |out| aplicar(parse_status_json(&out))
                });
            } else {
                parar_poll();
                aplicar(serde_json::json!({"erro": "clippit-correct não encontrado"}));
            }
        })
    };
    *consultar_slot.borrow_mut() = Some(Rc::clone(&consultar_real));

    sw_docs.connect_active_notify({
        let consultar = consultar_real.clone();
        let atualizar_sub = atualizar_sub_docs.clone();
        let atualizar_btn = atualizar_btn_index.clone();
        move |s| {
            conf::set("docs_ativo", if s.is_active() { "true" } else { "false" });
            if !s.is_active() {
                // Desligar apaga o índice: ele guarda trechos de texto dos arquivos do usuário.
                apagar_indice_documentos();
            }
            atualizar_sub();
            atualizar_btn();
            consultar();
        }
    });

    btn_index.connect_clicked({
        let consultar = consultar_real.clone();
        let aplicar = aplicar_status.clone();
        let indexando = indexando.clone();
        move |_| {
            indexando.set(true);
            aplicar(serde_json::json!({"indexando": true}));
            let aplicar = aplicar.clone();
            let consultar = consultar.clone();
            run_async_stdin(&["--documentos-indexar"], "{}", move |out| {
                if out.trim().is_empty() {
                    aplicar(serde_json::json!({"erro": "Sem resposta ao indexar"}));
                    return;
                }
                let resposta = parse_status_json(&out);
                if resposta.get("ok").and_then(|x| x.as_bool()) == Some(false) {
                    let texto = mensagem_de_falha(&resposta)
                        .unwrap_or_else(|| "Não consegui indexar.".to_string());
                    aplicar(serde_json::json!({"erro": texto}));
                    return;
                }
                consultar();
            });
        }
    });

    // --- Histórico semântico ---
    let g_hist = adw::PreferencesGroup::new();
    g_hist.set_title("Histórico");
    let row_hist = adw::ActionRow::new();
    row_hist.set_title("Achar itens do histórico pelo significado");
    row_hist.set_subtitle(if ia_ligada() {
        SUB_SEM_HIST_OK
    } else {
        SUB_SEM_HIST_IA_OFF
    });
    let sw_hist = gtk::Switch::new();
    sw_hist.set_active(conf::get_bool("historico_semantico", true));
    sw_hist.set_valign(gtk::Align::Center);
    row_hist.add_suffix(&sw_hist);
    row_hist.set_activatable_widget(Some(&sw_hist));
    g_hist.add(&row_hist);
    page.add(&g_hist);

    sw_hist.connect_active_notify(move |s| {
        conf::set(
            "historico_semantico",
            if s.is_active() { "true" } else { "false" },
        );
        if !s.is_active() {
            // Os vetores vêm do texto que o usuário copiou: desligado, não sobra nada deles.
            apagar_vetores_historico();
        }
    });

    let g_info = adw::PreferencesGroup::new();
    g_info.set_title("O que nunca é lido");
    g_info.set_description(Some(
        "Pastas ocultas, .git, node_modules, arquivos de chaves e senhas (.env, .pem, .key…), e tudo fora das pastas que você escolheu.",
    ));
    page.add(&g_info);

    page.connect_map({
        let consultar = consultar_real.clone();
        move |_| consultar()
    });

    page.connect_unmap({
        let parar = parar_poll.clone();
        move |_| parar()
    });

    page.upcast()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parse_pastas_vazio_e_colon() {
        assert!(parse_docs_pastas("").is_empty());
        assert_eq!(
            parse_docs_pastas(" /a :  /b/  "),
            vec!["/a".to_string(), "/b/".to_string()]
        );
    }

    #[test]
    fn dedupe_pastas() {
        let home = PathBuf::from("/home/u");
        assert_eq!(
            deduplicar_pastas(
                &["/x".into(), "/x".into(), "/y/".into(), "  ".into()],
                &home
            ),
            vec!["/x", "/y"]
        );
        assert_eq!(
            deduplicar_pastas(&["~/x".into(), "/home/u/x".into()], &home),
            vec!["~/x"]
        );
    }

    #[test]
    fn normalizar_recusa_dois_pontos() {
        let home = PathBuf::from("/home/u");
        assert!(normalizar_pasta_entrada("/tmp/a:b", &home).is_err());
    }

    #[test]
    fn expandir_tilde_sob_home() {
        let home = PathBuf::from("/home/u");
        assert_eq!(expandir_tilde("~/Documentos", &home), "/home/u/Documentos");
    }

    #[test]
    fn normalizar_tilde_e_sem_barra_final() {
        let home = PathBuf::from("/home/u");
        assert_eq!(
            normalizar_pasta_entrada("~/Documentos/", &home).unwrap(),
            "~/Documentos"
        );
    }

    #[test]
    fn docs_ativo_vocabulario() {
        assert!(docs_ativo_ligado("true"));
        assert!(docs_ativo_ligado("ligado"));
        assert!(!docs_ativo_ligado("false"));
        assert!(!docs_ativo_ligado("lixo"));
    }

    #[test]
    fn status_indexando() {
        assert_eq!(
            formatar_linha_status(&json!({"indexando": true})),
            "Indexando…"
        );
    }

    #[test]
    fn falha_do_servidor_vira_texto_legivel() {
        assert_eq!(
            mensagem_de_falha(&json!({"ok": false, "motivo": "erro", "detalhe": "HTTP 502"}))
                .unwrap(),
            "Não consegui falar com o Clippit: HTTP 502"
        );
        assert_eq!(
            mensagem_de_falha(&json!({"ok": false, "motivo": "erro"})).unwrap(),
            "Não consegui falar com o Clippit."
        );
        assert!(
            mensagem_de_falha(&json!({"ok": false, "motivo": "desligado"}))
                .unwrap()
                .contains("Perguntar aos meus documentos")
        );
        assert_eq!(
            mensagem_de_falha(&json!({"ok": false, "motivo": "sem_pastas"})).unwrap(),
            "Adicione uma pasta primeiro."
        );
        assert!(mensagem_de_falha(&json!({"ok": true})).is_none());
        assert!(mensagem_de_falha(&json!({"arquivos": 3, "trechos": 9})).is_none());
    }

    #[test]
    fn status_com_falha_mostra_o_motivo() {
        let s = formatar_linha_status(
            &json!({"ativo": false, "arquivos": 0, "trechos": 0, "motivo": "erro", "detalhe": "timeout"}),
        );
        assert!(s.contains("timeout"), "{s}");
    }

    #[test]
    fn status_vazio() {
        assert_eq!(
            formatar_linha_status(&json!({"arquivos": 0, "trechos": 0, "ultima": null})),
            "Ainda não indexado"
        );
    }

    #[test]
    fn status_pronto() {
        let s = formatar_linha_status(&json!({
            "arquivos": 12,
            "trechos": 140,
            "ultima": "2026-11-30T14:32:00"
        }));
        assert!(s.contains("12 arquivos"));
        assert!(s.contains("140 trechos"));
        assert!(s.contains("Última atualização:"));
    }

    #[test]
    fn ultima_hoje() {
        let hoje = Local::now().format("%Y-%m-%d").to_string();
        let iso = format!("{hoje}T09:15:00");
        let f = formatar_ultima_atualizacao(&iso).unwrap();
        assert!(f.starts_with("hoje "));
    }
}

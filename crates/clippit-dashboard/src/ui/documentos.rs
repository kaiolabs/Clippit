//! Página Documentos: pastas locais para busca semântica e índice.

use crate::ui::backend::{corrector, run_async_stdin};
use crate::ui::conf;
use crate::ui::kit::ajustes;
use crate::ui::kit::arquivos;
use crate::ui::kit::dialogos;
use crate::ui::kit::estados::aviso;
use crate::ui::kit::linhas::{
    botao, grupo, grupo_com_acao, linha_acao, linha_info, linha_liga, Estilo,
};
use crate::ui::kit::Pagina;
use adw::prelude::*;
use chrono::{Local, NaiveDateTime};
use clippit_core::privacy::{apagar_indice_documentos, apagar_vetores_historico};
use gtk::prelude::*;
use libadwaita as adw;
use rust_i18n::t;
use serde_json::Value;
use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::rc::Rc;

/// Lê `docs_pastas` do corretor.conf (separador `:`).
pub fn parse_docs_pastas(raw: &str) -> Vec<String> {
    raw.split(':')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect()
}

/// Mesma regra do corretor para `docs_ativo`.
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
    ajustes::salvar_conf("docs_pastas", &limpas.join(":"));
}

type RemoverSlot = Rc<RefCell<Option<Rc<dyn Fn(usize)>>>>;
type ConsultarSlot = Rc<RefCell<Option<Rc<dyn Fn()>>>>;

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
        eprintln!("documentos: status erro: {e}");
        return t!("dash.documentos.indice_erro_generico").to_string();
    }
    if let Some(m) = mensagem_de_falha(v) {
        return m;
    }
    if v.get("indexando").and_then(|x| x.as_bool()) == Some(true) {
        return t!("dash.documentos.indice_indexando").to_string();
    }
    let arquivos = v.get("arquivos").and_then(|x| x.as_u64()).unwrap_or(0);
    let trechos = v.get("trechos").and_then(|x| x.as_u64()).unwrap_or(0);
    let ultima = v.get("ultima");
    if arquivos == 0 && trechos == 0 {
        let sem_data = ultima.is_none() || ultima == Some(&Value::Null);
        if sem_data {
            return t!("dash.documentos.indice_vazio").to_string();
        }
    }
    if let Some(u) = ultima.and_then(|x| x.as_str()) {
        if let Some(h) = formatar_ultima_atualizacao(u) {
            return t!(
                "dash.documentos.indice_pronto_ultima",
                n = arquivos,
                trechos = trechos,
                quando = h
            )
            .to_string();
        }
    }
    t!(
        "dash.documentos.indice_pronto",
        n = arquivos,
        trechos = trechos
    )
    .to_string()
}

/// Texto para quando o serviço respondeu `ok: false` ou motivo de falha.
pub fn mensagem_de_falha(v: &Value) -> Option<String> {
    let motivo = v.get("motivo").and_then(|x| x.as_str());
    let detalhe = v.get("detalhe").and_then(|x| x.as_str()).unwrap_or("");
    match motivo {
        Some("erro") if detalhe.is_empty() => {
            Some(t!("dash.documentos.indice_erro_comunicacao").to_string())
        }
        Some("erro") => {
            if !detalhe.is_empty() {
                eprintln!("documentos: falha com detalhe: {detalhe}");
            }
            Some(t!("dash.documentos.indice_erro_comunicacao").to_string())
        }
        Some("desligado") => Some(t!("dash.documentos.indice_desligado").to_string()),
        Some("sem_pastas") => Some(t!("dash.documentos.indice_sem_pastas").to_string()),
        _ => None,
    }
}

pub fn formatar_ultima_atualizacao(iso: &str) -> Option<String> {
    let naive = NaiveDateTime::parse_from_str(iso, "%Y-%m-%dT%H:%M:%S").ok()?;
    let dt = naive.and_local_timezone(Local).single()?;
    let hoje = Local::now().date_naive();
    if dt.date_naive() == hoje {
        Some(
            t!(
                "dash.documentos.ultima_hoje",
                hora = dt.format("%H:%M").to_string()
            )
            .to_string(),
        )
    } else {
        Some(dt.format("%d/%m %H:%M").to_string())
    }
}

fn parse_status_json(stdout: &str) -> Value {
    let s = stdout.trim();
    if s.is_empty() {
        eprintln!("documentos: resposta vazia do serviço");
        return serde_json::json!({"erro": "vazio"});
    }
    serde_json::from_str(s).unwrap_or_else(|e| {
        eprintln!("documentos: json inválido: {e}");
        serde_json::json!({"erro": "invalido"})
    })
}

fn ia_ligada() -> bool {
    conf::get_bool("ia", true)
}

fn subtitulo_ativo(docs_on: bool, sem_pastas: bool) -> String {
    if docs_on && sem_pastas {
        t!("dash.documentos.ativo_desc_sem_pasta").to_string()
    } else {
        t!("dash.documentos.ativo_desc_ok").to_string()
    }
}

fn preencher_pastas(
    grupo: &adw::PreferencesGroup,
    linhas: &Rc<RefCell<Vec<adw::ActionRow>>>,
    pastas: &[String],
    remover: Rc<dyn Fn(usize)>,
) {
    for r in linhas.borrow_mut().drain(..) {
        grupo.remove(&r);
    }
    if pastas.is_empty() {
        let row = linha_info(
            &t!("dash.documentos.pastas_vazio_titulo"),
            &t!("dash.documentos.pastas_vazio_desc"),
        );
        grupo.add(&row);
        linhas.borrow_mut().push(row);
        return;
    }
    let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("/"));
    for (i, caminho) in pastas.iter().enumerate() {
        let nome = Path::new(caminho)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| caminho.clone());
        let row = adw::ActionRow::new();
        row.set_title(&nome);
        let exibicao = compactar_home(&expandir_tilde(caminho, &home), &home);
        row.set_subtitle(&exibicao);
        let rm = gtk::Button::from_icon_name("list-remove-symbolic");
        rm.add_css_class("flat");
        rm.set_valign(gtk::Align::Center);
        rm.set_tooltip_text(Some(&t!("dash.documentos.pastas_remover")));
        rm.update_property(&[gtk::accessible::Property::Label(&t!(
            "dash.documentos.pastas_remover"
        ))]);
        let idx = i;
        let cb = remover.clone();
        rm.connect_clicked({
            let cb = cb.clone();
            move |b| {
                let cb = cb.clone();
                dialogos::confirmar(
                    b,
                    &t!("dash.documentos.pastas_remover_titulo"),
                    &t!("dash.documentos.pastas_remover_corpo"),
                    &t!("dash.documentos.pastas_remover_confirmar"),
                    false,
                    move || cb(idx),
                );
            }
        });
        row.add_suffix(&rm);
        row.set_activatable_widget(Some(&rm));
        grupo.add(&row);
        linhas.borrow_mut().push(row);
    }
}

pub fn create_page() -> gtk::Widget {
    let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("/"));
    let docs_on = conf::get("docs_ativo")
        .map(|s| docs_ativo_ligado(&s))
        .unwrap_or(false);
    let pastas: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(parse_docs_pastas(
        &conf::get("docs_pastas").unwrap_or_default(),
    )));
    let indexando = Rc::new(Cell::new(false));
    let servico_ok = corrector().is_file();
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

    let mut pagina = Pagina::nova();
    if !servico_ok {
        pagina = pagina.com(&aviso(&t!("dash.documentos.aviso_servico")));
    }

    let g_ativo = grupo(
        &t!("dash.documentos.grupo"),
        Some(&t!("dash.documentos.pagina_desc")),
    );
    let linha_ativo = linha_liga(
        &t!("dash.documentos.ativo_titulo"),
        &subtitulo_ativo(docs_on, pastas.borrow().is_empty()),
        docs_on,
        move |ligado| {
            ajustes::salvar_conf("docs_ativo", ajustes::texto_bool(ligado));
            if !ligado {
                apagar_indice_documentos();
            }
        },
    );
    g_ativo.add(&linha_ativo);

    let atualizar_sub_ativo = {
        let linha = linha_ativo.clone();
        let pastas = pastas.clone();
        Rc::new(move || {
            linha.set_subtitle(&subtitulo_ativo(
                linha.is_active(),
                pastas.borrow().is_empty(),
            ));
        })
    };

    let btn_add = botao(&t!("dash.documentos.pastas_adicionar"), Estilo::Normal);
    let g_pastas = grupo_com_acao(
        &t!("dash.documentos.pastas_grupo"),
        Some(&t!("dash.documentos.pastas_desc")),
        &btn_add,
    );
    let linhas_pastas: Rc<RefCell<Vec<adw::ActionRow>>> = Rc::default();
    let remover_slot: RemoverSlot = Rc::default();

    let refazer_pastas = {
        let (g, l, p, slot) = (
            g_pastas.clone(),
            linhas_pastas.clone(),
            pastas.clone(),
            remover_slot.clone(),
        );
        Rc::new(move || {
            let rm = slot.borrow().as_ref().expect("remover_pastas").clone();
            preencher_pastas(&g, &l, &p.borrow(), rm);
        })
    };

    {
        let pastas = pastas.clone();
        let atualizar_sub = atualizar_sub_ativo.clone();
        let refazer = refazer_pastas.clone();
        let f: Rc<dyn Fn(usize)> = Rc::new(move |idx| {
            {
                let mut ps = pastas.borrow_mut();
                if idx < ps.len() {
                    ps.remove(idx);
                    gravar_docs_pastas(&ps);
                }
            }
            refazer();
            atualizar_sub();
        });
        *remover_slot.borrow_mut() = Some(Rc::clone(&f));
    }
    refazer_pastas();

    btn_add.connect_clicked({
        let pastas = pastas.clone();
        let home = home.clone();
        let atualizar_sub = atualizar_sub_ativo.clone();
        let refazer = refazer_pastas.clone();
        move |origem| {
            arquivos::escolher_pasta(origem, &t!("dash.documentos.pastas_seletor_titulo"), {
                let pastas = pastas.clone();
                let home = home.clone();
                let atualizar_sub = atualizar_sub.clone();
                let refazer = refazer.clone();
                move |path| {
                    let raw = path.to_string_lossy();
                    let Ok(mut norm) = normalizar_pasta_entrada(&raw, &home) else {
                        return;
                    };
                    if let Ok(canon) = Path::new(raw.as_ref()).canonicalize() {
                        norm = compactar_home(&canon.to_string_lossy(), &home);
                    }
                    let mut ps = pastas.borrow_mut();
                    let key = expandir_tilde(&norm, &home);
                    if ps
                        .iter()
                        .any(|p| p == &norm || expandir_tilde(p, &home) == key)
                    {
                        return;
                    }
                    ps.push(norm);
                    gravar_docs_pastas(&ps);
                    refazer();
                    atualizar_sub();
                }
            });
        }
    });

    let g_indice = grupo(
        &t!("dash.documentos.indice_grupo"),
        Some(&t!("dash.documentos.indice_desc")),
    );
    let status_row = linha_info(
        &t!("dash.documentos.indice_status_titulo"),
        &t!("dash.documentos.indice_carregando"),
    );
    g_indice.add(&status_row);

    let consultar_slot: ConsultarSlot = Rc::default();
    let indexar_slot: ConsultarSlot = Rc::default();
    let sensivel_indexar_slot: ConsultarSlot = Rc::default();

    let aplicar_status = {
        let status = status_row.clone();
        let indexando_c = indexando.clone();
        let sensivel = sensivel_indexar_slot.clone();
        let parar_poll = parar_poll.clone();
        let poll_source = poll_source.clone();
        let consultar = consultar_slot.clone();
        Rc::new(move |json: Value| {
            let ind = json.get("indexando").and_then(|x| x.as_bool()) == Some(true);
            indexando_c.set(ind);
            status.set_subtitle(&formatar_linha_status(&json));
            if let Some(f) = sensivel.borrow().as_ref() {
                f();
            }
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
            if !corrector().is_file() {
                parar_poll();
                aplicar(serde_json::json!({"erro": "indisponivel"}));
                return;
            }
            run_async_stdin(&["--documentos-status"], "{}", {
                let aplicar = aplicar.clone();
                move |out| aplicar(parse_status_json(&out))
            });
        })
    };
    *consultar_slot.borrow_mut() = Some(Rc::clone(&consultar_real));

    let indexar_real: Rc<dyn Fn()> = {
        let consultar = consultar_real.clone();
        let aplicar = aplicar_status.clone();
        let indexando_c = indexando.clone();
        Rc::new(move || {
            if !corrector().is_file() {
                aplicar(serde_json::json!({"erro": "indisponivel"}));
                return;
            }
            indexando_c.set(true);
            aplicar(serde_json::json!({"indexando": true}));
            let aplicar = aplicar.clone();
            let consultar = consultar.clone();
            run_async_stdin(&["--documentos-indexar"], "{}", move |out| {
                if out.trim().is_empty() {
                    aplicar(serde_json::json!({"erro": "vazio"}));
                    return;
                }
                let resposta = parse_status_json(&out);
                if resposta.get("ok").and_then(|x| x.as_bool()) == Some(false) {
                    aplicar(resposta);
                    return;
                }
                consultar();
            });
        })
    };
    *indexar_slot.borrow_mut() = Some(Rc::clone(&indexar_real));

    let linha_indexar = linha_acao(
        &t!("dash.documentos.indice_acao_titulo"),
        &t!("dash.documentos.indice_acao_desc"),
        &t!("dash.documentos.indice_indexar"),
        Estilo::Principal,
        {
            let slot = indexar_slot.clone();
            move |_| {
                if let Some(f) = slot.borrow().as_ref() {
                    f();
                }
            }
        },
    );
    g_indice.add(&linha_indexar);
    g_indice.add(&linha_info(
        &t!("dash.documentos.ignorados_titulo"),
        &t!("dash.documentos.ignorados_desc"),
    ));

    let atualizar_indexar_sensivel = {
        let linha_docs = linha_ativo.clone();
        let pastas = pastas.clone();
        let indexando_c = indexando.clone();
        let linha_idx = linha_indexar.clone();
        Rc::new(move || {
            let on = linha_docs.is_active() && !pastas.borrow().is_empty() && !indexando_c.get();
            linha_idx.set_sensitive(on);
        })
    };
    *sensivel_indexar_slot.borrow_mut() = Some(atualizar_indexar_sensivel.clone());
    atualizar_indexar_sensivel();

    linha_ativo.connect_active_notify({
        let consultar = consultar_real.clone();
        let atualizar_sub = atualizar_sub_ativo.clone();
        let atualizar_btn = atualizar_indexar_sensivel.clone();
        move |_| {
            atualizar_sub();
            atualizar_btn();
            consultar();
        }
    });

    let g_hist = grupo(&t!("dash.documentos.historico_grupo"), None);
    let hist_sub = if ia_ligada() {
        t!("dash.documentos.historico_desc_ok").to_string()
    } else {
        t!("dash.documentos.historico_desc_ia_off").to_string()
    };
    g_hist.add(&linha_liga(
        &t!("dash.documentos.historico_titulo"),
        &hist_sub,
        conf::get_bool("historico_semantico", true),
        |ligado| {
            ajustes::salvar_conf("historico_semantico", ajustes::texto_bool(ligado));
            if !ligado {
                apagar_vetores_historico();
            }
        },
    ));

    let widget = pagina
        .com(&g_ativo)
        .com(&g_pastas)
        .com(&g_indice)
        .com(&g_hist)
        .construir();

    widget.connect_map({
        let consultar = consultar_real.clone();
        move |_| consultar()
    });
    widget.connect_unmap({
        let parar = parar_poll.clone();
        move |_| parar()
    });
    widget
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::testes_i18n::com_idioma;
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
        com_idioma("pt", || {
            assert_eq!(
                formatar_linha_status(&json!({"indexando": true})),
                t!("dash.documentos.indice_indexando")
            );
        });
    }

    #[test]
    fn falha_do_servidor_vira_texto_legivel() {
        com_idioma("pt", || {
            assert_eq!(
                mensagem_de_falha(&json!({"ok": false, "motivo": "erro", "detalhe": "HTTP 502"}))
                    .unwrap(),
                t!("dash.documentos.indice_erro_comunicacao")
            );
            assert_eq!(
                mensagem_de_falha(&json!({"ok": false, "motivo": "erro"})).unwrap(),
                t!("dash.documentos.indice_erro_comunicacao")
            );
            assert_eq!(
                mensagem_de_falha(&json!({"ok": false, "motivo": "desligado"})).unwrap(),
                t!("dash.documentos.indice_desligado")
            );
            assert_eq!(
                mensagem_de_falha(&json!({"ok": false, "motivo": "sem_pastas"})).unwrap(),
                t!("dash.documentos.indice_sem_pastas")
            );
            assert!(mensagem_de_falha(&json!({"ok": true})).is_none());
            assert!(mensagem_de_falha(&json!({"arquivos": 3, "trechos": 9})).is_none());
        });
    }

    #[test]
    fn status_com_falha_nao_mostra_erro_cru() {
        com_idioma("pt", || {
            let s = formatar_linha_status(
                &json!({"ativo": false, "arquivos": 0, "trechos": 0, "motivo": "erro", "detalhe": "timeout"}),
            );
            assert_eq!(s, t!("dash.documentos.indice_erro_comunicacao"));
        });
    }

    #[test]
    fn status_vazio() {
        com_idioma("pt", || {
            assert_eq!(
                formatar_linha_status(&json!({"arquivos": 0, "trechos": 0, "ultima": null})),
                t!("dash.documentos.indice_vazio")
            );
        });
    }

    #[test]
    fn status_pronto() {
        com_idioma("pt", || {
            let s = formatar_linha_status(&json!({
                "arquivos": 12,
                "trechos": 140,
                "ultima": "2026-11-30T14:32:00"
            }));
            assert!(s.contains("12"));
            assert!(s.contains("140"));
        });
    }

    #[test]
    fn ultima_hoje() {
        com_idioma("pt", || {
            let hoje = Local::now().format("%Y-%m-%d").to_string();
            let iso = format!("{hoje}T09:15:00");
            let f = formatar_ultima_atualizacao(&iso).unwrap();
            assert!(f.contains("09:15"));
        });
    }
}

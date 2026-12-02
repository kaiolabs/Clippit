//! Card "Projetos": ajustes por pasta no `projetos.json`.

use super::grupo::GrupoDinamico;
use crate::ui::conf;
use crate::ui::esforco::{self, Opcao};
use crate::ui::ia_ref::{parse_json_resposta, parse_referencia_nuvem};
use crate::ui::kit::arquivos::escolher_pasta;
use crate::ui::kit::dialogos::confirmar;
use crate::ui::kit::linhas::{botao as botao_kit, grupo_com_acao, linha_info, Estilo};
use crate::ui::provedores::seletor::agente::{parse_agente_provedor, Acesso};
use crate::ui::style;
use adw::prelude::*;
use gtk::prelude::*;
use libadwaita as adw;
use rust_i18n::t;
use serde_json::Value;
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Projeto {
    pub caminho: String,
    pub nome: String,
    pub acesso: String,
    pub esforco: String,
    pub modelo: String,
    pub instrucoes: String,
}

pub fn caminho_arquivo() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from(".config"))
        .join("clippit")
        .join("projetos.json")
}

fn parse_projeto(v: &Value) -> Option<Projeto> {
    let caminho = v["caminho"].as_str()?.trim().to_string();
    if caminho.is_empty() {
        return None;
    }
    Some(Projeto {
        caminho,
        nome: v["nome"].as_str().unwrap_or("").to_string(),
        acesso: v["acesso"].as_str().unwrap_or("").to_string(),
        esforco: v["esforco"].as_str().unwrap_or("").to_string(),
        modelo: v["modelo"].as_str().unwrap_or("").to_string(),
        instrucoes: v["instrucoes"].as_str().unwrap_or("").to_string(),
    })
}

/// Os projetos de um `projetos.json`. O Clippit grava `{"projetos": [...]}`, mas quem escreve à mão costuma
/// usar só a lista, e o servidor (Python) aceita as duas formas: aqui também.
fn projetos_do_json(v: &Value) -> Vec<Projeto> {
    let itens = if v.is_array() {
        v.as_array()
    } else {
        v["projetos"].as_array()
    };
    itens
        .map(|a| a.iter().filter_map(parse_projeto).collect())
        .unwrap_or_default()
}

pub fn ler() -> Vec<Projeto> {
    let p = caminho_arquivo();
    let Ok(texto) = std::fs::read_to_string(&p) else {
        return Vec::new();
    };
    projetos_do_json(&parse_json_resposta(&texto))
}

pub fn gravar(projetos: &[Projeto]) -> Result<(), String> {
    let p = caminho_arquivo();
    if let Some(dir) = p.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let lista: Vec<Value> = projetos
        .iter()
        .map(|pj| {
            serde_json::json!({
                "caminho": pj.caminho,
                "nome": pj.nome,
                "acesso": pj.acesso,
                "esforco": pj.esforco,
                "modelo": pj.modelo,
                "instrucoes": pj.instrucoes,
            })
        })
        .collect();
    let tmp = p.with_extension("json.tmp");
    let body = serde_json::to_string_pretty(&serde_json::json!({ "projetos": lista }))
        .map_err(|e| e.to_string())?;
    std::fs::write(&tmp, body).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600));
    }
    std::fs::rename(&tmp, &p).map_err(|e| e.to_string())
}

fn referencia_modelo_projeto(modelo_projeto: &str, modelo_chat: &str) -> String {
    let t = modelo_projeto.trim();
    if t.is_empty() {
        modelo_chat.to_string()
    } else {
        t.to_string()
    }
}

fn niveis_esforco_referencia(ref_str: &str) -> Vec<String> {
    let Some((prov, modelo)) = parse_referencia_nuvem(ref_str) else {
        return Vec::new();
    };
    esforco::niveis_guardados(&prov.to_lowercase(), modelo)
}

/// Opções do combo de esforço de um projeto, com "(atual)" quando o valor gravado saiu da lista.
pub fn opcoes_esforco_projeto(niveis: &[String], gravado: &str) -> Vec<Opcao> {
    let gravado = gravado.trim();
    if niveis.is_empty() {
        let mut out = vec![Opcao {
            nivel: None,
            rotulo: t!("dash.nuvem.projetos_padrao").into(),
            descricao: String::new(),
        }];
        if !gravado.is_empty() {
            out.push(Opcao {
                nivel: Some(gravado.to_string()),
                rotulo: format!(
                    "{}{}",
                    esforco::rotulo(gravado),
                    t!("dash.nuvem.projetos_atual")
                ),
                descricao: String::new(),
            });
        }
        return out;
    }
    let mut op = esforco::opcoes(niveis, None);
    if !gravado.is_empty() && !niveis.iter().any(|n| n == gravado) {
        op.push(Opcao {
            nivel: Some(gravado.to_string()),
            rotulo: format!(
                "{}{}",
                esforco::rotulo(gravado),
                t!("dash.nuvem.projetos_atual")
            ),
            descricao: String::new(),
        });
    }
    op
}

/// Só dispara o callback se o pedido ainda é o mais recente (testável).
pub fn debounce_ainda_vale(geracao_atual: u32, geracao_pedido: u32) -> bool {
    geracao_atual == geracao_pedido
}

pub fn caminho_absoluto_valido(raw: &str) -> Option<PathBuf> {
    let t = raw.trim();
    if t.is_empty() || t.starts_with('~') || !Path::new(t).is_absolute() {
        return None;
    }
    let canon = Path::new(t).canonicalize().ok()?;
    canon.is_dir().then_some(canon)
}

fn titulo_projeto(p: &Projeto) -> String {
    if !p.nome.trim().is_empty() {
        return p.nome.trim().to_string();
    }
    Path::new(&p.caminho)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| p.caminho.clone())
}

/// Os níveis de acesso que o provedor do chat (`modelo_chat`) oferece, na ordem do catálogo. Vazio enquanto a lista
/// de provedores não chegou ou quando o chat não está num programa com agente.
fn acessos_do_chat(dados: &Value, modelo_chat: &str) -> Vec<Acesso> {
    let provedor = modelo_chat.split(':').next().unwrap_or("");
    dados["provedores"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|p| p["id"].as_str() == Some(provedor))
        .and_then(parse_agente_provedor)
        .map(|a| a.acessos)
        .unwrap_or_default()
}

/// O que as linhas dos projetos oferecem no "Acesso": muda quando a lista de provedores chega ou o chat troca de
/// programa (e só então vale a pena refazer as linhas, sem tirar o foco de quem está digitando).
fn chave_dos_acessos(dados: &Value, modelo_chat: &str) -> String {
    let provedor = modelo_chat.split(':').next().unwrap_or("");
    let ids: Vec<String> = acessos_do_chat(dados, modelo_chat)
        .into_iter()
        .map(|a| a.id)
        .collect();
    format!("{provedor}|{}", ids.join(","))
}

pub struct CartaoProjetos {
    pub grupo: adw::PreferencesGroup,
    /// Avisar quando `dados` (a lista de provedores) foi preenchida ou trocada: o card só se refaz se o que ele
    /// oferece no "Acesso" mudou.
    pub dados_mudaram: Rc<dyn Fn()>,
}

pub fn construir(dados: Rc<RefCell<Value>>) -> CartaoProjetos {
    let btn_add = botao_kit(&t!("dash.nuvem.projetos_adicionar"), Estilo::Normal);
    let grupo = grupo_com_acao(
        &t!("dash.nuvem.projetos_titulo"),
        Some(&t!("dash.nuvem.projetos_desc")),
        &btn_add,
    );

    let projetos = Rc::new(RefCell::new(ler()));
    let aviso = Rc::new(RefCell::new(String::new()));
    type RepintarSlot = Rc<RefCell<Option<Rc<dyn Fn()>>>>;
    let repintar_slot: RepintarSlot = Rc::new(RefCell::new(None));
    // O grupo guarda as linhas que recebeu: `last_child()` devolve o box interno dele, que não sai, e um
    // laço "tira o último filho" nunca termina (trava a janela inteira).
    let linhas = GrupoDinamico::novo(&grupo);

    let ultima_chave: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));
    let repintar: Rc<dyn Fn()> = {
        let (linhas, projetos, dados, aviso, repintar_slot, ultima_chave, btn_add) = (
            linhas.clone(),
            projetos.clone(),
            dados.clone(),
            aviso.clone(),
            repintar_slot.clone(),
            ultima_chave.clone(),
            btn_add.clone(),
        );
        Rc::new(move || {
            linhas.limpar();
            if !aviso.borrow().is_empty() {
                let row = adw::ActionRow::new();
                row.set_title(aviso.borrow().as_str());
                row.add_css_class("error");
                linhas.adicionar(&row);
            }
            let modelo_chat = conf::get("modelo_chat").unwrap_or_default();
            *ultima_chave.borrow_mut() = Some(chave_dos_acessos(&dados.borrow(), &modelo_chat));
            let acessos = acessos_do_chat(&dados.borrow(), &modelo_chat);

            let acessos_base = acessos.clone();
            let modelo_chat_base = modelo_chat.clone();
            for pj in projetos.borrow().iter().cloned() {
                let acessos = acessos_base.clone();
                let ref_modelo = referencia_modelo_projeto(&pj.modelo, &modelo_chat_base);
                let niveis = niveis_esforco_referencia(&ref_modelo);
                let op_esforco = opcoes_esforco_projeto(&niveis, &pj.esforco);
                let exp = adw::ExpanderRow::new();
                exp.set_title(&titulo_projeto(&pj));
                exp.set_subtitle(&pj.caminho);
                exp.add_suffix(&style::seta_expansor(&exp));

                let acesso = adw::ComboRow::new();
                acesso.set_title(&t!("dash.nuvem.projetos_acesso"));
                let mut acc_ops = vec![t!("dash.nuvem.projetos_padrao").into()];
                acc_ops.extend(acessos.iter().map(|a| a.nome.clone()));
                acesso.set_model(Some(&gtk::StringList::new(
                    &acc_ops.iter().map(String::as_str).collect::<Vec<_>>(),
                )));
                acesso.set_selected(if pj.acesso.is_empty() {
                    0
                } else {
                    acessos
                        .iter()
                        .position(|a| a.id == pj.acesso)
                        .map(|i| i + 1)
                        .unwrap_or(0)
                } as u32);
                exp.add_row(&acesso);

                let esf = adw::ComboRow::new();
                esf.set_title(&t!("dash.nuvem.projetos_esforco"));
                let labs: Vec<&str> = op_esforco.iter().map(|o| o.rotulo.as_str()).collect();
                esf.set_model(Some(&gtk::StringList::new(&labs)));
                esf.set_selected(
                    op_esforco
                        .iter()
                        .position(|o| match (o.nivel.as_deref(), pj.esforco.trim()) {
                            (Some(n), g) if n == g => true,
                            (None, "") => true,
                            _ => false,
                        })
                        .unwrap_or(0) as u32,
                );
                exp.add_row(&esf);

                // Texto livre no formato do chat ("provedor:modelo"); um valor que o Clippit não reconhece é
                // ignorado e o projeto usa o modelo do chat.
                let modelo = adw::EntryRow::new();
                modelo.set_title(&t!("dash.nuvem.projetos_modelo"));
                modelo.set_text(&pj.modelo);
                exp.add_row(&modelo);

                let inst = adw::EntryRow::new();
                inst.set_title(&t!("dash.nuvem.projetos_instrucoes"));
                inst.set_text(&pj.instrucoes);
                exp.add_row(&inst);

                let rm = botao_kit(&t!("dash.nuvem.projetos_remover"), Estilo::Perigo);
                let row_rm = adw::ActionRow::new();
                row_rm.add_suffix(&rm);
                exp.add_row(&row_rm);

                let caminho = pj.caminho.clone();
                let projetos_s = projetos.clone();
                let rep = repintar_slot.borrow().clone();
                let salvar: Rc<dyn Fn()> = Rc::new({
                    let projetos_s = projetos_s.clone();
                    let caminho = caminho.clone();
                    let acesso = acesso.clone();
                    let esf = esf.clone();
                    let modelo = modelo.clone();
                    let inst = inst.clone();
                    let acessos = acessos.clone();
                    let op_esforco = op_esforco.clone();
                    move || {
                        let mut lista = projetos_s.borrow_mut();
                        let Some(p) = lista.iter_mut().find(|x| x.caminho == caminho) else {
                            return;
                        };
                        p.acesso = if acesso.selected() == 0 {
                            String::new()
                        } else {
                            acessos
                                .get(acesso.selected() as usize - 1)
                                .map(|a| a.id.clone())
                                .unwrap_or_default()
                        };
                        p.esforco = op_esforco
                            .get(esf.selected() as usize)
                            .and_then(|o| o.nivel.clone())
                            .unwrap_or_default();
                        p.modelo = modelo.text().trim().chars().take(120).collect();
                        p.instrucoes = inst.text().to_string().chars().take(2000).collect();
                        let copia = lista.clone();
                        drop(lista);
                        let _ = gravar(&copia);
                    }
                });
                acesso.connect_selected_notify({
                    let salvar = salvar.clone();
                    move |_| salvar()
                });
                esf.connect_selected_notify({
                    let salvar = salvar.clone();
                    move |_| salvar()
                });
                let geracao_texto = Rc::new(Cell::new(0u32));
                let agendar_salvar: Rc<dyn Fn()> = {
                    let salvar = salvar.clone();
                    let geracao_texto = geracao_texto.clone();
                    Rc::new(move || {
                        let g = geracao_texto.get().wrapping_add(1);
                        geracao_texto.set(g);
                        let salvar = salvar.clone();
                        let geracao_texto = geracao_texto.clone();
                        gtk::glib::timeout_add_local_once(
                            std::time::Duration::from_millis(500),
                            move || {
                                if !debounce_ainda_vale(geracao_texto.get(), g) {
                                    return;
                                }
                                salvar();
                            },
                        );
                    })
                };
                modelo.connect_changed({
                    let agendar = agendar_salvar.clone();
                    move |_| agendar()
                });
                inst.connect_changed({
                    let agendar = agendar_salvar.clone();
                    move |_| agendar()
                });
                exp.connect_unrealize({
                    let salvar = salvar.clone();
                    move |_| salvar()
                });
                rm.connect_clicked({
                    let caminho = caminho.clone();
                    move |btn| {
                        confirmar(
                            btn,
                            &t!("dash.nuvem.projetos_remover_titulo"),
                            &t!("dash.nuvem.projetos_remover_corpo"),
                            &t!("dash.nuvem.projetos_remover_confirmar"),
                            true,
                            {
                                let (projetos_s, caminho, rep) =
                                    (projetos_s.clone(), caminho.clone(), rep.clone());
                                move || {
                                    projetos_s.borrow_mut().retain(|x| x.caminho != caminho);
                                    let copia = projetos_s.borrow().clone();
                                    let _ = gravar(&copia);
                                    if let Some(r) = rep.clone() {
                                        r();
                                    }
                                }
                            },
                        );
                    }
                });
                linhas.adicionar(&exp);
            }

            if projetos.borrow().is_empty() {
                linhas.adicionar(&linha_info(
                    &t!("dash.nuvem.projetos_vazio_titulo"),
                    &t!("dash.nuvem.projetos_vazio_desc"),
                ));
            }
            btn_add.connect_clicked({
                let projetos = projetos.clone();
                let aviso = aviso.clone();
                let repintar_slot = repintar_slot.clone();
                move |btn| {
                    let projetos = projetos.clone();
                    let aviso = aviso.clone();
                    let repintar_slot = repintar_slot.clone();
                    escolher_pasta(
                        btn,
                        &t!("dash.nuvem.projetos_escolher_pasta"),
                        move |path| {
                            match caminho_absoluto_valido(&path.to_string_lossy()) {
                                None => {
                                    *aviso.borrow_mut() =
                                        t!("dash.nuvem.projetos_erro_caminho").into();
                                }
                                Some(canon) => {
                                    let caminho = canon.to_string_lossy().into_owned();
                                    let mut lista = projetos.borrow_mut();
                                    if lista.iter().any(|p| p.caminho == caminho) {
                                        *aviso.borrow_mut() =
                                            t!("dash.nuvem.projetos_erro_duplicado").into();
                                    } else {
                                        *aviso.borrow_mut() = String::new();
                                        lista.push(Projeto {
                                            caminho,
                                            ..Default::default()
                                        });
                                        let copia = lista.clone();
                                        let _ = gravar(&copia);
                                    }
                                }
                            }
                            if let Some(r) = repintar_slot.borrow().clone() {
                                r();
                            }
                        },
                    );
                }
            });
        })
    };

    *repintar_slot.borrow_mut() = Some(repintar.clone());
    repintar();

    let dados_mudaram: Rc<dyn Fn()> = {
        let (repintar, dados, ultima_chave) =
            (repintar.clone(), dados.clone(), ultima_chave.clone());
        Rc::new(move || {
            let modelo_chat = conf::get("modelo_chat").unwrap_or_default();
            let agora = chave_dos_acessos(&dados.borrow(), &modelo_chat);
            if ultima_chave.borrow().as_deref() != Some(agora.as_str()) {
                repintar();
            }
        })
    };
    CartaoProjetos {
        grupo,
        dados_mudaram,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caminho_relativo_recusado() {
        assert!(caminho_absoluto_valido("rel/pasta").is_none());
    }

    #[test]
    fn parse_json_tolerante() {
        let v: Value = parse_json_resposta("{\"projetos\":[{\"caminho\":\"/tmp/x\"}]}");
        assert_eq!(v["projetos"][0]["caminho"], "/tmp/x");
        let lixo = parse_json_resposta("log\nlixo\n{\"projetos\":[]}");
        assert!(lixo["projetos"].is_array());
    }

    #[test]
    fn debounce_só_o_ultimo_pedido() {
        assert!(debounce_ainda_vale(3, 3));
        assert!(!debounce_ainda_vale(4, 3));
    }

    #[test]
    fn opcoes_esforco_projeto_padrao_e_atual() {
        crate::ui::testes_i18n::com_idioma("pt", || {
            let op = opcoes_esforco_projeto(&[], "high");
            assert_eq!(op.len(), 2);
            assert_eq!(op[0].rotulo, t!("dash.nuvem.projetos_padrao").as_ref());
            assert!(op[1]
                .rotulo
                .contains(t!("dash.nuvem.projetos_atual").as_ref()));
            let com_nivel = opcoes_esforco_projeto(&["low".into(), "high".into()], "");
            assert_eq!(com_nivel.len(), 3);
            let fora = opcoes_esforco_projeto(&["low".into()], "max");
            assert!(fora
                .iter()
                .any(|o| { o.rotulo.contains(t!("dash.nuvem.projetos_atual").as_ref()) }));
        });
    }

    #[test]
    fn le_o_objeto_e_a_lista_solta() {
        let objeto =
            parse_json_resposta("{\"projetos\":[{\"caminho\":\"/tmp/a\",\"nome\":\"A\"}]}");
        let lista = parse_json_resposta("[{\"caminho\":\"/tmp/a\",\"nome\":\"A\"}]");
        assert_eq!(projetos_do_json(&objeto), projetos_do_json(&lista));
        assert_eq!(projetos_do_json(&lista)[0].nome, "A");
    }

    fn provedores_de_teste() -> Value {
        parse_json_resposta(
            r#"{"provedores":[
                {"id":"cli-codex","agente":{"formato":"codex-app-server","padrao":"perguntar",
                  "acessos":[{"id":"perguntar","nome":"Pede aprovação"},{"id":"leitura","nome":"Só ler"},
                             {"id":"automatico","nome":"Automático"}]}},
                {"id":"openai","nome":"OpenAI"}]}"#,
        )
    }

    #[test]
    fn os_acessos_vem_do_provedor_do_chat() {
        let dados = provedores_de_teste();
        let ids: Vec<String> = acessos_do_chat(&dados, "cli-codex:gpt-5.6-terra")
            .into_iter()
            .map(|a| a.id)
            .collect();
        assert_eq!(ids, ["perguntar", "leitura", "automatico"]);
        // Provedor sem agente, provedor que não existe e lista que ainda não chegou: nenhum nível.
        assert!(acessos_do_chat(&dados, "openai:gpt-5").is_empty());
        assert!(acessos_do_chat(&dados, "fantasma:x").is_empty());
        assert!(acessos_do_chat(&Value::Null, "cli-codex:padrao").is_empty());
    }

    #[test]
    fn a_chave_muda_quando_a_lista_chega_e_quando_o_chat_troca_de_programa() {
        let dados = provedores_de_teste();
        let antes = chave_dos_acessos(&Value::Null, "cli-codex:padrao");
        let depois = chave_dos_acessos(&dados, "cli-codex:padrao");
        assert_ne!(
            antes, depois,
            "a lista chegou: as linhas precisam se refazer"
        );
        assert_eq!(depois, chave_dos_acessos(&dados, "cli-codex:outro-modelo"));
        assert_ne!(depois, chave_dos_acessos(&dados, "openai:gpt-5"));
    }

    #[test]
    fn ignora_o_que_nao_e_projeto() {
        assert!(projetos_do_json(&parse_json_resposta("{}")).is_empty());
        assert!(projetos_do_json(&parse_json_resposta(
            "[{\"nome\":\"sem caminho\"}, 3, null]"
        ))
        .is_empty());
    }
}

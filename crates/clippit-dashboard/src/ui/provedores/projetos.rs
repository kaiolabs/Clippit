//! Card "Projetos": ajustes por pasta no `projetos.json`.

use super::grupo::GrupoDinamico;
use crate::ui::conf;
use crate::ui::esforco::opcoes;
use crate::ui::ia_ref::parse_json_resposta;
use crate::ui::provedores::seletor::agente::parse_agente_provedor;
use crate::ui::provedores::widgets::botao;
use crate::ui::style;
use adw::prelude::*;
use gtk::prelude::*;
use libadwaita as adw;
use serde_json::Value;
use std::cell::RefCell;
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

pub fn ler() -> Vec<Projeto> {
    let p = caminho_arquivo();
    let Ok(texto) = std::fs::read_to_string(&p) else {
        return Vec::new();
    };
    let v: Value = parse_json_resposta(&texto);
    v["projetos"]
        .as_array()
        .map(|a| a.iter().filter_map(parse_projeto).collect())
        .unwrap_or_default()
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

pub fn construir(dados: Rc<RefCell<Value>>) -> adw::PreferencesGroup {
    let grupo = adw::PreferencesGroup::new();
    grupo.set_title("Projetos");
    grupo.set_description(Some(
        "Quando você anexa uma pasta do projeto no chat, o agente trabalha dentro dela com o acesso, o esforço e o modelo daqui.",
    ));

    let projetos = Rc::new(RefCell::new(ler()));
    let aviso = Rc::new(RefCell::new(String::new()));
    type RepintarSlot = Rc<RefCell<Option<Rc<dyn Fn()>>>>;
    let repintar_slot: RepintarSlot = Rc::new(RefCell::new(None));
    // O grupo guarda as linhas que recebeu: `last_child()` devolve o box interno dele, que não sai, e um
    // laço "tira o último filho" nunca termina (trava a janela inteira).
    let linhas = GrupoDinamico::novo(&grupo);

    let repintar: Rc<dyn Fn()> = {
        let (linhas, projetos, dados, aviso, repintar_slot) = (
            linhas.clone(),
            projetos.clone(),
            dados.clone(),
            aviso.clone(),
            repintar_slot.clone(),
        );
        Rc::new(move || {
            linhas.limpar();
            if !aviso.borrow().is_empty() {
                let row = adw::ActionRow::new();
                row.set_title(aviso.borrow().as_str());
                row.add_css_class("error");
                linhas.adicionar(&row);
            }
            let prov = conf::get("modelo_chat")
                .unwrap_or_default()
                .split(':')
                .next()
                .unwrap_or("")
                .to_string();
            let acessos = dados.borrow()["provedores"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|p| p["id"].as_str() == Some(prov.as_str()))
                .and_then(parse_agente_provedor)
                .map(|a| a.acessos)
                .unwrap_or_default();
            let niveis: Vec<String> = ["minimal", "low", "medium", "high", "xhigh", "max"]
                .iter()
                .map(|s| s.to_string())
                .collect();
            let op_esforco = opcoes(&niveis, None);

            let acessos_base = acessos.clone();
            let op_esforco_base = op_esforco.clone();
            for pj in projetos.borrow().iter().cloned() {
                let acessos = acessos_base.clone();
                let op_esforco = op_esforco_base.clone();
                let exp = adw::ExpanderRow::new();
                exp.set_title(&titulo_projeto(&pj));
                exp.set_subtitle(&pj.caminho);
                exp.add_action(&style::seta_expansor(&exp));

                let acesso = adw::ComboRow::new();
                acesso.set_title("Acesso");
                let mut acc_ops = vec!["Padrão".to_string()];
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
                esf.set_title("Esforço");
                let labs: Vec<&str> = op_esforco.iter().map(|o| o.rotulo.as_str()).collect();
                esf.set_model(Some(&gtk::StringList::new(&labs)));
                esf.set_selected(
                    op_esforco
                        .iter()
                        .position(|o| o.nivel.as_deref() == Some(pj.esforco.as_str()))
                        .unwrap_or(0) as u32,
                );
                exp.add_row(&esf);

                // Texto livre no formato do chat ("provedor:modelo"); um valor que o Clippit não reconhece é
                // ignorado e o projeto usa o modelo do chat.
                let modelo = adw::EntryRow::new();
                modelo.set_title("Modelo (opcional, ex.: cli-codex:gpt-5.6-terra)");
                modelo.set_text(&pj.modelo);
                exp.add_row(&modelo);

                let inst = adw::EntryRow::new();
                inst.set_title("Instruções");
                inst.set_text(&pj.instrucoes);
                exp.add_row(&inst);

                let rm = botao("Remover projeto");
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
                modelo.connect_changed({
                    let salvar = salvar.clone();
                    move |_| salvar()
                });
                inst.connect_changed({
                    let salvar = salvar.clone();
                    move |_| salvar()
                });
                rm.connect_clicked(move |_| {
                    projetos_s.borrow_mut().retain(|x| x.caminho != caminho);
                    let copia = projetos_s.borrow().clone();
                    let _ = gravar(&copia);
                    if let Some(r) = rep.clone() {
                        r();
                    }
                });
                linhas.adicionar(&exp);
            }

            let add = botao("Adicionar projeto…");
            let row_add = adw::ActionRow::new();
            row_add.add_suffix(&add);
            linhas.adicionar(&row_add);
            add.connect_clicked({
                let projetos = projetos.clone();
                let aviso = aviso.clone();
                let repintar_slot = repintar_slot.clone();
                move |_| {
                    let chooser = gtk::FileChooserNative::new(
                        Some("Escolher pasta do projeto"),
                        None::<&gtk::Window>,
                        gtk::FileChooserAction::SelectFolder,
                        Some("Escolher"),
                        Some("Cancelar"),
                    );
                    chooser.connect_response({
                        let projetos = projetos.clone();
                        let aviso = aviso.clone();
                        let repintar_slot = repintar_slot.clone();
                        move |d, resp| {
                            if resp == gtk::ResponseType::Accept {
                                if let Some(path) = d.file().and_then(|f| f.path()) {
                                    match caminho_absoluto_valido(&path.to_string_lossy()) {
                                        None => {
                                            *aviso.borrow_mut() = "Só pastas com caminho absoluto podem ser projetos.".into();
                                        }
                                        Some(canon) => {
                                            let caminho = canon.to_string_lossy().into_owned();
                                            let mut lista = projetos.borrow_mut();
                                            if lista.iter().any(|p| p.caminho == caminho) {
                                                *aviso.borrow_mut() =
                                                    "Essa pasta já está na lista.".into();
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
                                }
                            }
                            if let Some(r) = repintar_slot.borrow().clone() {
                                r();
                            }
                        }
                    });
                    chooser.show();
                }
            });
        })
    };

    *repintar_slot.borrow_mut() = Some(repintar.clone());
    repintar();
    grupo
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
    }
}

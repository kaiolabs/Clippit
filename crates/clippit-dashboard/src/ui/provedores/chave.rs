//! Guardar a chave de API de um provedor: chaveiro do sistema ou, se não houver, arquivo restrito.

use super::dialogos::avisar;
use super::{AtualizarLista, SEM_RESPOSTA};
use crate::ui::backend::run_async_stdin;
use crate::ui::ia_ref::parse_json_resposta;
use adw::prelude::*;
use gtk::prelude::*;
use libadwaita as adw;

pub(super) fn salvar_chave(
    widget: &impl IsA<gtk::Widget>,
    id: &str,
    chave: &str,
    arquivo: bool,
    refresh: AtualizarLista,
) {
    let mut args = vec!["--chave-salvar", id];
    let arquivo_flag;
    if arquivo {
        arquivo_flag = "--arquivo".to_string();
        args.push(&arquivo_flag);
    }
    let chave_owned = chave.to_string();
    run_async_stdin(&args, chave, {
        let widget = widget.clone();
        let id = id.to_string();
        let chave_owned = chave_owned.clone();
        move |out| {
            let v = parse_json_resposta(&out);
            if v["ok"].as_bool() == Some(true) {
                refresh();
                return;
            }
            if v["codigo"].as_str() == Some("sem_keyring") && !arquivo {
                let parent = widget.root().and_downcast::<gtk::Window>();
                let dialog = adw::MessageDialog::new(
                    parent.as_ref(),
                    Some("Guardar chave em arquivo?"),
                    Some(
                        "O chaveiro do sistema não está disponível. Posso guardar em um arquivo só seu, com permissão restrita.",
                    ),
                );
                dialog.add_response("nao", "Cancelar");
                dialog.add_response("sim", "Guardar em arquivo");
                let id2 = id.clone();
                let chave2 = chave_owned.clone();
                let refresh2 = refresh.clone();
                let w2 = widget.clone();
                dialog.connect_response(None, move |d, resp| {
                    if resp == "sim" {
                        salvar_chave(&w2, &id2, &chave2, true, refresh2.clone());
                    }
                    d.close();
                });
                dialog.present();
                return;
            }
            avisar(
                &widget,
                "Não consegui guardar a chave",
                v["erro"].as_str().unwrap_or(SEM_RESPOSTA),
            );
        }
    });
}

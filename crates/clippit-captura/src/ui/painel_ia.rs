//! O painel de pergunta à IA, que abre ao lado da seleção: para onde a pergunta vai (local ou nuvem) com os
//! avisos de privacidade, os atalhos (Descrever, Explicar erro…), o campo livre e a resposta. Aqui só se
//! montam os widgets e se espelha o estado neles; quem decide o que cada um faz é a sessão (`ia.rs`).

use super::icone;
use crate::ia::{formatar, Destino, ErroIa, Resposta};
use crate::icones::Icone;
use gtk::prelude::*;
use rust_i18n::t;
use std::cell::Cell;

/// A largura do painel, em pixels lógicos (menor em telas estreitas).
pub const LARGURA: f64 = 420.0;

/// Perguntas prontas, um clique.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Atalho {
    Descrever,
    ExplicarErro,
    ExtrairDados,
    Resumir,
    Traduzir,
}

impl Atalho {
    pub const TODOS: [Atalho; 5] = [
        Atalho::Descrever,
        Atalho::ExplicarErro,
        Atalho::ExtrairDados,
        Atalho::Resumir,
        Atalho::Traduzir,
    ];

    /// O texto do botão.
    pub fn rotulo(self) -> String {
        match self {
            Atalho::Descrever => t!("captura.ia_atalho_descrever"),
            Atalho::ExplicarErro => t!("captura.ia_atalho_erro"),
            Atalho::ExtrairDados => t!("captura.ia_atalho_dados"),
            Atalho::Resumir => t!("captura.ia_atalho_resumir"),
            Atalho::Traduzir => t!("captura.ia_atalho_traduzir"),
        }
        .into_owned()
    }

    /// A pergunta que vai para a IA.
    pub fn pergunta(self) -> String {
        match self {
            Atalho::Descrever => t!("captura.ia_pergunta_descrever"),
            Atalho::ExplicarErro => t!("captura.ia_pergunta_erro"),
            Atalho::ExtrairDados => t!("captura.ia_pergunta_dados"),
            Atalho::Resumir => t!("captura.ia_pergunta_resumir"),
            Atalho::Traduzir => t!("captura.ia_pergunta_traduzir"),
        }
        .into_owned()
    }
}

pub struct PainelIa {
    pub raiz: gtk::Box,
    pub fechar: gtk::Button,
    pub atalhos: Vec<(Atalho, gtk::Button)>,
    pub campo: gtk::Entry,
    pub enviar: gtk::Button,
    pub copiar: gtk::Button,
    destino: gtk::Label,
    como: gtk::Label,
    privacidade: gtk::Label,
    erro: gtk::Label,
    esperando: gtk::Box,
    spinner: gtk::Spinner,
    resultado: gtk::Box,
    pergunta: gtk::Label,
    rolagem: gtk::ScrolledWindow,
    resposta: gtk::Label,
    origem: gtk::Label,
    /// O destino deixa enviar.
    pode_enviar: Cell<bool>,
    /// Uma pergunta está sendo respondida.
    pensando: Cell<bool>,
}

fn rotulo(classe: &str) -> gtk::Label {
    gtk::Label::builder()
        .css_classes([classe])
        .xalign(0.0)
        .wrap(true)
        .wrap_mode(gtk::pango::WrapMode::WordChar)
        .visible(false)
        .build()
}

/// Mostra `texto` no rótulo, ou esconde o rótulo se não houver texto.
fn mostrar(rotulo: &gtk::Label, texto: Option<&str>) {
    match texto {
        Some(texto) if !texto.is_empty() => {
            rotulo.set_label(texto);
            rotulo.set_visible(true);
        }
        _ => {
            rotulo.set_label("");
            rotulo.set_visible(false);
        }
    }
}

impl PainelIa {
    /// `tela`: o tamanho da janela, em pixels lógicos. O painel não passa de uma fração dela.
    pub fn novo(tela: (f64, f64)) -> Self {
        let largura = LARGURA.min((tela.0 - 16.0).max(240.0));
        let altura_da_resposta = (tela.1 * 0.30).clamp(110.0, 260.0);

        let raiz = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(8)
            .css_classes(["captura-painel"])
            .width_request(largura.round() as i32)
            .halign(gtk::Align::Start)
            .valign(gtk::Align::Start)
            .visible(false)
            .build();

        // Cabeçalho: ícone, título e fechar.
        let titulo = gtk::Label::builder()
            .label(t!("captura.ia_painel_titulo").into_owned())
            .css_classes(["titulo"])
            .xalign(0.0)
            .hexpand(true)
            .build();
        let fechar = icone::botao(Icone::Fechar, &t!("captura.ia_painel_fechar"));
        fechar.add_css_class("plano");
        let cabecalho = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(8)
            .build();
        let marca = icone::widget(Icone::Ia, 18);
        marca.add_css_class("marca");
        cabecalho.append(&marca);
        cabecalho.append(&titulo);
        cabecalho.append(&fechar);
        raiz.append(&cabecalho);

        // Para onde a pergunta vai, e os avisos.
        let destino = rotulo("destino");
        let como = rotulo("como");
        let privacidade = rotulo("privacidade");
        let erro = rotulo("erro");
        raiz.append(&destino);
        raiz.append(&como);
        raiz.append(&privacidade);

        // Os atalhos. Quebram de linha quando não cabem.
        let grade = gtk::FlowBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .min_children_per_line(1)
            .max_children_per_line(5)
            .column_spacing(6)
            .row_spacing(6)
            .homogeneous(false)
            .focusable(false)
            .build();
        let mut atalhos = Vec::with_capacity(Atalho::TODOS.len());
        for (i, atalho) in Atalho::TODOS.into_iter().enumerate() {
            let botao = gtk::Button::builder()
                .label(atalho.rotulo())
                .css_classes(["captura-chip"])
                .focusable(false)
                .focus_on_click(false)
                .sensitive(false)
                .build();
            grade.append(&botao);
            if let Some(filho) = grade.child_at_index(i as i32) {
                filho.set_focusable(false);
            }
            atalhos.push((atalho, botao));
        }
        raiz.append(&grade);

        // O campo livre.
        let campo = gtk::Entry::builder()
            .placeholder_text(t!("captura.ia_campo_dica").into_owned())
            .hexpand(true)
            .sensitive(false)
            .build();
        let enviar = icone::botao(Icone::Enviar, &t!("captura.ia_enviar"));
        enviar.add_css_class("captura-texto-ok");
        enviar.set_sensitive(false);
        let linha = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(8)
            .build();
        linha.append(&campo);
        linha.append(&enviar);
        raiz.append(&linha);

        raiz.append(&erro);

        // Esperando a resposta.
        let spinner = gtk::Spinner::new();
        let esperando = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(8)
            .css_classes(["esperando"])
            .visible(false)
            .build();
        esperando.append(&spinner);
        esperando.append(
            &gtk::Label::builder()
                .label(t!("captura.ia_pensando").into_owned())
                .build(),
        );
        raiz.append(&esperando);

        // A pergunta feita e a resposta.
        let resultado = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(6)
            .visible(false)
            .build();
        let pergunta = rotulo("pergunta");
        let resposta = gtk::Label::builder()
            .css_classes(["resposta"])
            .xalign(0.0)
            .yalign(0.0)
            .wrap(true)
            .wrap_mode(gtk::pango::WrapMode::WordChar)
            .selectable(true)
            .build();
        let rolagem = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vscrollbar_policy(gtk::PolicyType::Automatic)
            .propagate_natural_height(true)
            .max_content_height(altura_da_resposta.round() as i32)
            .child(&resposta)
            .visible(false)
            .build();
        let origem = rotulo("origem");
        origem.set_hexpand(true);
        origem.set_valign(gtk::Align::Center);
        let copiar = icone::botao(Icone::Copiar, &t!("captura.ia_copiar_resposta"));
        copiar.add_css_class("plano");
        copiar.set_visible(false);
        let rodape = gtk::Box::builder()
            .orientation(gtk::Orientation::Horizontal)
            .spacing(8)
            .build();
        rodape.append(&origem);
        rodape.append(&copiar);
        resultado.append(&pergunta);
        resultado.append(&rolagem);
        resultado.append(&rodape);
        raiz.append(&resultado);

        Self {
            raiz,
            fechar,
            atalhos,
            campo,
            enviar,
            copiar,
            destino,
            como,
            privacidade,
            erro,
            esperando,
            spinner,
            resultado,
            pergunta,
            rolagem,
            resposta,
            origem,
            pode_enviar: Cell::new(false),
            pensando: Cell::new(false),
        }
    }

    /// Põe um atalho em evidência (o que a pessoa pediu pelo botão da barra e precisa confirmar com um clique).
    pub fn destacar_atalho(&self, atalho: Atalho) {
        for (outro, botao) in &self.atalhos {
            if *outro == atalho {
                botao.add_css_class("sugerido");
            } else {
                botao.remove_css_class("sugerido");
            }
        }
    }

    /// O cursor está no campo de perguntas?
    fn campo_tem_o_foco(&self) -> bool {
        let campo: &gtk::Widget = self.campo.upcast_ref();
        self.campo
            .root()
            .and_then(|raiz| raiz.focus())
            .is_some_and(|foco| &foco == campo || foco.is_ancestor(campo))
    }

    /// Liga e desliga o que depende do estado: atalhos, campo e botão de enviar.
    fn sincronizar(&self) {
        let ativo = self.pode_enviar.get() && !self.pensando.get();
        // O foco sai do campo antes de ele ser desligado: um campo desligado com o cursor dentro nunca recebe o
        // "saiu do foco" e o GTK reclama no terminal quando a janela fecha.
        if !ativo && self.campo_tem_o_foco() {
            if let Some(raiz) = self.campo.root() {
                RootExt::set_focus(&raiz, gtk::Widget::NONE);
            }
        }
        for (_, botao) in &self.atalhos {
            botao.set_sensitive(ativo);
        }
        self.campo.set_sensitive(ativo);
        self.enviar.set_sensitive(ativo);
    }

    /// Volta ao começo, sem pergunta, resposta nem aviso (ao abrir e ao fechar).
    pub fn reiniciar(&self) {
        self.pode_enviar.set(false);
        self.pensando.set(false);
        self.spinner.stop();
        self.esperando.set_visible(false);
        self.resultado.set_visible(false);
        self.rolagem.set_visible(false);
        self.copiar.set_visible(false);
        self.campo.set_text("");
        self.resposta.set_label("");
        for (_, botao) in &self.atalhos {
            botao.remove_css_class("sugerido");
        }
        mostrar(&self.destino, None);
        mostrar(&self.como, None);
        mostrar(&self.privacidade, None);
        mostrar(&self.erro, None);
        mostrar(&self.pergunta, None);
        mostrar(&self.origem, None);
        self.sincronizar();
    }

    /// O painel acabou de abrir e ainda não se sabe para onde a pergunta iria.
    pub fn mostrar_consultando(&self) {
        self.destino.remove_css_class("nuvem");
        mostrar(&self.destino, Some(&t!("captura.ia_consultando")));
    }

    /// Mostra para onde a pergunta vai e libera o envio se o destino deixar.
    pub fn mostrar_destino(&self, destino: &Destino) {
        mostrar(&self.erro, None);
        if destino.nuvem {
            self.destino.add_css_class("nuvem");
        } else {
            self.destino.remove_css_class("nuvem");
        }
        mostrar(&self.destino, Some(&destino.rotulo()));
        if destino.pode_enviar {
            mostrar(&self.como, Some(&destino.como_responde()));
            // O aviso de nuvem fica antes de qualquer clique; sem visão nem OCR, o que sobra é o aviso do modelo.
            let aviso = destino.aviso_de_privacidade();
            mostrar(&self.privacidade, aviso.as_deref());
            if destino.sem_como_ler() {
                self.como.add_css_class("fraco");
            } else {
                self.como.remove_css_class("fraco");
            }
        } else {
            mostrar(&self.como, None);
            let motivo = if destino.aviso.trim().is_empty() {
                t!("captura.ia_erro_generico").into_owned()
            } else {
                destino.aviso.trim().to_string()
            };
            mostrar(&self.privacidade, Some(&motivo));
        }
        self.pode_enviar.set(destino.pode_enviar);
        self.sincronizar();
    }

    /// Não deu para saber o destino (o `clippit-correct` não respondeu): nada é enviado.
    pub fn mostrar_falha_do_destino(&self, falha: &ErroIa) {
        mostrar(&self.destino, None);
        mostrar(&self.como, None);
        mostrar(&self.privacidade, None);
        mostrar(&self.erro, Some(&falha.mensagem()));
        self.pode_enviar.set(false);
        self.sincronizar();
    }

    /// A pergunta saiu; espera a resposta. `rotulo` é o que a pessoa vê (o nome do atalho ou o que digitou).
    pub fn mostrar_pensando(&self, rotulo: &str) {
        self.pensando.set(true);
        mostrar(&self.erro, None);
        mostrar(&self.pergunta, Some(rotulo));
        self.resultado.set_visible(true);
        self.rolagem.set_visible(false);
        self.copiar.set_visible(false);
        mostrar(&self.origem, None);
        self.esperando.set_visible(true);
        self.spinner.start();
        self.sincronizar();
    }

    pub fn mostrar_resposta(&self, resposta: &Resposta) {
        self.pensando.set(false);
        self.spinner.stop();
        self.esperando.set_visible(false);
        let marcacao = formatar::markdown_para_pango(&resposta.resposta);
        if gtk::pango::parse_markup(&marcacao, '\0').is_ok() {
            self.resposta.set_markup(&marcacao);
        } else {
            self.resposta.set_text(&resposta.resposta);
        }
        self.rolagem.set_visible(true);
        self.copiar.set_visible(true);
        mostrar(&self.origem, Some(&resposta.origem()));
        self.resultado.set_visible(true);
        self.sincronizar();
        self.campo.grab_focus();
    }

    /// A pergunta não deu certo. O painel volta a aceitar outra.
    pub fn mostrar_erro(&self, falha: &ErroIa) {
        self.pensando.set(false);
        self.spinner.stop();
        self.esperando.set_visible(false);
        self.rolagem.set_visible(false);
        self.copiar.set_visible(false);
        mostrar(&self.origem, None);
        mostrar(&self.erro, Some(&falha.mensagem()));
        self.sincronizar();
        self.campo.grab_focus();
    }

    pub fn pergunta_digitada(&self) -> String {
        self.campo.text().trim().to_string()
    }

    pub fn limpar_campo(&self) {
        self.campo.set_text("");
    }
}

/// O que o painel mostra agora, para o QA visual conferir sem caçar widgets.
#[cfg(test)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Vista {
    pub destino: String,
    pub como: String,
    pub privacidade: String,
    pub erro: String,
    pub pergunta: String,
    pub resposta: String,
    pub origem: String,
    pub esperando: bool,
    pub copiar: bool,
    pub atalhos_ativos: bool,
    pub campo_ativo: bool,
    pub campo_texto: String,
    pub sugerido: Option<Atalho>,
}

#[cfg(test)]
impl PainelIa {
    pub fn vista(&self) -> Vista {
        let texto = |rotulo: &gtk::Label| {
            if rotulo.is_visible() {
                rotulo.text().to_string()
            } else {
                String::new()
            }
        };
        Vista {
            destino: texto(&self.destino),
            como: texto(&self.como),
            privacidade: texto(&self.privacidade),
            erro: texto(&self.erro),
            pergunta: texto(&self.pergunta),
            resposta: if self.rolagem.is_visible() {
                self.resposta.text().to_string()
            } else {
                String::new()
            },
            origem: texto(&self.origem),
            esperando: self.esperando.is_visible(),
            copiar: self.copiar.is_visible(),
            atalhos_ativos: self.atalhos.iter().all(|(_, b)| b.is_sensitive()),
            campo_ativo: self.campo.is_sensitive(),
            campo_texto: self.campo.text().to_string(),
            sugerido: self
                .atalhos
                .iter()
                .find(|(_, b)| b.has_css_class("sugerido"))
                .map(|(a, _)| *a),
        }
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn cada_atalho_tem_rotulo_e_pergunta_proprios_em_cada_idioma() {
        for idioma in ["pt", "en"] {
            let chaves = [
                (
                    "captura.ia_atalho_descrever",
                    "captura.ia_pergunta_descrever",
                ),
                ("captura.ia_atalho_erro", "captura.ia_pergunta_erro"),
                ("captura.ia_atalho_dados", "captura.ia_pergunta_dados"),
                ("captura.ia_atalho_resumir", "captura.ia_pergunta_resumir"),
                ("captura.ia_atalho_traduzir", "captura.ia_pergunta_traduzir"),
            ];
            let mut rotulos = HashSet::new();
            let mut perguntas = HashSet::new();
            for (rotulo, pergunta) in chaves {
                let r = t!(rotulo, locale = idioma).into_owned();
                let p = t!(pergunta, locale = idioma).into_owned();
                assert_ne!(r, rotulo, "{idioma}: falta {rotulo}");
                assert_ne!(p, pergunta, "{idioma}: falta {pergunta}");
                assert!(
                    p.len() > r.len(),
                    "{idioma}: a pergunta de '{r}' é mais que o rótulo"
                );
                assert!(rotulos.insert(r) && perguntas.insert(p));
            }
        }
    }

    #[test]
    fn todos_os_atalhos_estao_na_lista_sem_repetir() {
        let unicos: HashSet<_> = Atalho::TODOS.iter().map(|a| a.rotulo()).collect();
        assert_eq!(unicos.len(), Atalho::TODOS.len());
        for atalho in Atalho::TODOS {
            assert!(!atalho.pergunta().trim().is_empty());
        }
    }
}

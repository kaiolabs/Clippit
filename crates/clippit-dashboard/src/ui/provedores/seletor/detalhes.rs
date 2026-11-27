//! O painel ao lado da lista: tudo o que o provedor informa do modelo selecionado, e o que a pessoa
//! precisa saber antes de usá-lo na tarefa escolhida.

use super::super::widgets::botao;
use super::modelo::{contexto_extenso, preco_extenso, Colunas, Modelo};
use gtk::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;

/// O que o painel mostra além do próprio modelo.
pub struct Cenario {
    pub colunas: Colunas,
    /// A tarefa escolhida já usa este modelo.
    pub em_uso: bool,
    /// Avisos do modelo para a tarefa escolhida (âmbar).
    pub avisos: Vec<String>,
}

pub struct Detalhes {
    /// O cartão do painel, para a janela posicionar e esconder.
    pub raiz: gtk::ScrolledWindow,
    vazio: gtk::Label,
    corpo: gtk::Box,
    nome: gtk::Label,
    id: gtk::Label,
    em_uso: gtk::Label,
    fatos: gtk::Grid,
    sem_dados: gtk::Label,
    avisos: gtk::Box,
    /// O id que o botão "Copiar id" copia.
    para_copiar: Rc<RefCell<String>>,
}

impl Detalhes {
    pub fn novo() -> Detalhes {
        // Largura fixa: o que o painel mostra muda de um modelo para outro e a lista do lado não pode
        // ficar dançando. O que passar da altura rola.
        let raiz = gtk::ScrolledWindow::new();
        raiz.add_css_class("clip-card");
        raiz.set_overflow(gtk::Overflow::Hidden);
        raiz.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        raiz.set_size_request(300, -1);
        raiz.set_hexpand(false);
        let conteudo = gtk::Box::new(gtk::Orientation::Vertical, 0);
        raiz.set_child(Some(&conteudo));

        let vazio = gtk::Label::new(Some("Selecione um modelo para ver os detalhes."));
        vazio.add_css_class("clip-muted");
        vazio.set_wrap(true);
        vazio.set_justify(gtk::Justification::Center);
        vazio.set_vexpand(true);
        vazio.set_margin_start(24);
        vazio.set_margin_end(24);
        conteudo.append(&vazio);

        let corpo = gtk::Box::new(gtk::Orientation::Vertical, 12);
        corpo.set_margin_start(16);
        corpo.set_margin_end(16);
        corpo.set_margin_top(16);
        corpo.set_margin_bottom(16);
        conteudo.append(&corpo);

        let nome = gtk::Label::new(None);
        nome.add_css_class("clip-titulo");
        nome.set_wrap(true);
        nome.set_wrap_mode(gtk::pango::WrapMode::WordChar);
        nome.set_xalign(0.0);
        nome.set_selectable(true);
        corpo.append(&nome);

        let id = gtk::Label::new(None);
        id.add_css_class("clip-mono");
        id.set_wrap(true);
        id.set_wrap_mode(gtk::pango::WrapMode::Char);
        id.set_xalign(0.0);
        id.set_selectable(true);
        corpo.append(&id);

        let acoes = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let copiar = botao("Copiar id");
        let em_uso = gtk::Label::new(Some("Em uso nesta tarefa"));
        em_uso.add_css_class("clip-pill");
        em_uso.add_css_class("accent");
        em_uso.set_valign(gtk::Align::Center);
        acoes.append(&copiar);
        acoes.append(&em_uso);
        corpo.append(&acoes);

        let fatos = gtk::Grid::new();
        fatos.set_row_spacing(8);
        fatos.set_column_spacing(14);
        fatos.set_margin_top(4);
        corpo.append(&fatos);

        let sem_dados = gtk::Label::new(Some(
            "Este provedor só informa o nome do modelo: não há contexto nem preço para mostrar.",
        ));
        sem_dados.add_css_class("clip-muted");
        sem_dados.set_wrap(true);
        sem_dados.set_xalign(0.0);
        corpo.append(&sem_dados);

        let avisos = gtk::Box::new(gtk::Orientation::Vertical, 8);
        corpo.append(&avisos);

        let para_copiar = Rc::new(RefCell::new(String::new()));
        copiar.connect_clicked({
            let para_copiar = para_copiar.clone();
            move |b| {
                if let Some(tela) = gtk::gdk::Display::default() {
                    tela.clipboard().set_text(&para_copiar.borrow());
                }
                b.set_label("Copiado");
                let b = b.clone();
                gtk::glib::timeout_add_local_once(
                    std::time::Duration::from_millis(1500),
                    move || {
                        b.set_label("Copiar id");
                    },
                );
            }
        });

        let detalhes = Detalhes {
            raiz,
            vazio,
            corpo,
            nome,
            id,
            em_uso,
            fatos,
            sem_dados,
            avisos,
            para_copiar,
        };
        detalhes.mostrar(None, None);
        detalhes
    }

    pub fn mostrar(&self, modelo: Option<&Modelo>, cenario: Option<&Cenario>) {
        let (Some(m), Some(c)) = (modelo, cenario) else {
            self.vazio.set_visible(true);
            self.corpo.set_visible(false);
            return;
        };
        self.vazio.set_visible(false);
        self.corpo.set_visible(true);

        self.nome.set_text(&m.nome);
        self.id.set_text(&m.id);
        // Provedor que só conhece o id: o nome já é o id, uma vez só.
        self.id.set_visible(m.nome != m.id);
        *self.para_copiar.borrow_mut() = m.id.clone();
        self.em_uso.set_visible(c.em_uso);

        while let Some(filho) = self.fatos.first_child() {
            self.fatos.remove(&filho);
        }
        let mut linhas: Vec<(&str, String)> = Vec::new();
        if c.colunas.contexto {
            linhas.push((
                "Contexto",
                m.contexto
                    .map_or("Não informado".to_string(), contexto_extenso),
            ));
        }
        if c.colunas.preco {
            linhas.push(("Entrada", preco_extenso(m.entrada, m.gratis)));
            linhas.push(("Saída", preco_extenso(m.saida, m.gratis)));
        }
        if c.colunas.tools {
            linhas.push(("Ferramentas", sim_ou_nao(m.tools)));
        }
        if c.colunas.visao {
            linhas.push(("Visão", sim_ou_nao(m.visao)));
        }
        for (i, (rotulo, valor)) in linhas.iter().enumerate() {
            let r = gtk::Label::new(Some(rotulo));
            r.add_css_class("clip-muted");
            r.set_xalign(0.0);
            r.set_yalign(0.0);
            let v = gtk::Label::new(Some(valor));
            v.set_wrap(true);
            v.set_xalign(0.0);
            v.set_hexpand(true);
            if m.gratis && valor == "Grátis" {
                v.add_css_class("clip-gratis");
            }
            self.fatos.attach(&r, 0, i as i32, 1, 1);
            self.fatos.attach(&v, 1, i as i32, 1, 1);
        }
        self.fatos.set_visible(c.colunas.alguma());
        self.sem_dados.set_visible(!c.colunas.alguma());

        while let Some(filho) = self.avisos.first_child() {
            self.avisos.remove(&filho);
        }
        for aviso in &c.avisos {
            let t = gtk::Label::new(Some(aviso));
            t.add_css_class("clip-warn");
            t.set_wrap(true);
            t.set_xalign(0.0);
            self.avisos.append(&t);
        }
        self.avisos.set_visible(!c.avisos.is_empty());
    }
}

fn sim_ou_nao(v: Option<bool>) -> String {
    match v {
        Some(true) => "Sim",
        Some(false) => "Não",
        None => "Não informado",
    }
    .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sim_nao_ou_nao_informado() {
        assert_eq!(sim_ou_nao(Some(true)), "Sim");
        assert_eq!(sim_ou_nao(Some(false)), "Não");
        assert_eq!(sim_ou_nao(None), "Não informado");
    }
}

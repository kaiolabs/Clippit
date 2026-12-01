//! O painel ao lado da lista: tudo o que o provedor informa do modelo selecionado, e o que a pessoa
//! precisa saber antes de usá-lo na tarefa escolhida.

use super::super::widgets::botao;
use super::modelo::{contexto_extenso, preco_extenso, Colunas, Modelo};
use gtk::prelude::*;
use rust_i18n::t;
use std::cell::RefCell;
use std::rc::Rc;

/// O que o painel mostra além do próprio modelo.
pub struct Cenario {
    pub colunas: Colunas,
    /// A tarefa escolhida já usa este modelo.
    pub em_uso: bool,
    /// Linha "Usado em: …" com as tarefas do provedor que usam este modelo.
    pub usado_em: Option<String>,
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
    descricao: gtk::Label,
    em_uso: gtk::Label,
    usado_em: gtk::Label,
    fatos: gtk::Grid,
    sem_dados: gtk::Label,
    avisos: gtk::Box,
    /// O id que o botão "Copiar id" copia.
    para_copiar: Rc<RefCell<String>>,
}

impl Detalhes {
    pub fn novo() -> Detalhes {
        // Largura fixa: o que o painel mostra muda de um modelo para outro e a lista do lado não pode
        // ficar dançando. A altura é a do que há para dizer: quem rola é a coluna inteira, na janela. Com
        // rolagem automática aqui, a altura mínima seria quase nada e este cartão seria o primeiro a ser
        // espremido quando os outros dois (esforço e acesso) tomam a coluna.
        let raiz = gtk::ScrolledWindow::new();
        raiz.add_css_class("clip-card");
        raiz.set_overflow(gtk::Overflow::Hidden);
        raiz.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Never);
        raiz.set_size_request(300, -1);
        raiz.set_hexpand(false);
        let conteudo = gtk::Box::new(gtk::Orientation::Vertical, 0);
        raiz.set_child(Some(&conteudo));

        let vazio = gtk::Label::new(Some(&t!("dash.seletor.selecione_modelo")));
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

        // A frase que o próprio programa dá ao modelo ("Best for everyday, complex tasks").
        let descricao = gtk::Label::new(None);
        descricao.set_wrap(true);
        descricao.set_xalign(0.0);
        corpo.append(&descricao);

        let acoes = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let copiar = botao(&t!("dash.seletor.copiar_id"));
        let em_uso = gtk::Label::new(Some(&t!("dash.seletor.em_uso_tarefa")));
        em_uso.add_css_class("clip-pill");
        em_uso.add_css_class("accent");
        em_uso.set_valign(gtk::Align::Center);
        acoes.append(&copiar);
        acoes.append(&em_uso);
        corpo.append(&acoes);

        let usado_em = gtk::Label::new(None);
        usado_em.add_css_class("clip-muted");
        usado_em.set_wrap(true);
        usado_em.set_xalign(0.0);
        corpo.append(&usado_em);

        let fatos = gtk::Grid::new();
        fatos.set_row_spacing(8);
        fatos.set_column_spacing(14);
        fatos.set_margin_top(4);
        corpo.append(&fatos);

        let sem_dados = gtk::Label::new(Some(&t!("dash.seletor.sem_dados_provedor")));
        sem_dados.add_css_class("clip-muted");
        sem_dados.set_wrap(true);
        sem_dados.set_xalign(0.0);
        corpo.append(&sem_dados);

        let avisos = gtk::Box::new(gtk::Orientation::Vertical, 8);
        corpo.append(&avisos);

        let rotulo_copiar = t!("dash.seletor.copiar_id").into_owned();
        let rotulo_copiado = t!("dash.seletor.copiado").into_owned();
        let para_copiar = Rc::new(RefCell::new(String::new()));
        copiar.connect_clicked({
            let para_copiar = para_copiar.clone();
            let rotulo_copiar = rotulo_copiar.clone();
            move |b| {
                if let Some(tela) = gtk::gdk::Display::default() {
                    tela.clipboard().set_text(&para_copiar.borrow());
                }
                b.set_label(&rotulo_copiado);
                let b = b.clone();
                let rotulo_copiar = rotulo_copiar.clone();
                gtk::glib::timeout_add_local_once(
                    std::time::Duration::from_millis(1500),
                    move || {
                        b.set_label(&rotulo_copiar);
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
            descricao,
            em_uso,
            usado_em,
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
        self.descricao.set_text(&m.descricao);
        self.descricao.set_visible(!m.descricao.is_empty());
        *self.para_copiar.borrow_mut() = m.id.clone();
        self.em_uso.set_visible(c.em_uso);
        if let Some(linha) = &c.usado_em {
            self.usado_em.set_text(linha);
            self.usado_em.set_visible(true);
        } else {
            self.usado_em.set_visible(false);
        }

        while let Some(filho) = self.fatos.first_child() {
            self.fatos.remove(&filho);
        }
        let gratis_rotulo = t!("dash.seletor.gratis");
        let mut linhas: Vec<(String, String)> = Vec::new();
        if c.colunas.contexto {
            linhas.push((
                t!("dash.seletor.rotulo_contexto").into_owned(),
                m.contexto.map_or(
                    t!("dash.seletor.nao_informado").into_owned(),
                    contexto_extenso,
                ),
            ));
        }
        if c.colunas.preco {
            linhas.push((
                t!("dash.seletor.rotulo_entrada").into_owned(),
                preco_extenso(m.entrada, m.gratis),
            ));
            linhas.push((
                t!("dash.seletor.rotulo_saida").into_owned(),
                preco_extenso(m.saida, m.gratis),
            ));
        }
        if c.colunas.tools {
            linhas.push((
                t!("dash.seletor.rotulo_ferramentas").into_owned(),
                sim_ou_nao(m.tools),
            ));
        }
        if c.colunas.visao {
            linhas.push((
                t!("dash.seletor.rotulo_visao").into_owned(),
                sim_ou_nao(m.visao),
            ));
        }
        for (i, (rotulo, valor)) in linhas.iter().enumerate() {
            let r = gtk::Label::new(Some(rotulo.as_str()));
            r.add_css_class("clip-muted");
            r.set_xalign(0.0);
            r.set_yalign(0.0);
            let v = gtk::Label::new(Some(valor));
            v.set_wrap(true);
            v.set_xalign(0.0);
            v.set_hexpand(true);
            if m.gratis && valor == &*gratis_rotulo {
                v.add_css_class("clip-gratis");
            }
            self.fatos.attach(&r, 0, i as i32, 1, 1);
            self.fatos.attach(&v, 1, i as i32, 1, 1);
        }
        self.fatos.set_visible(c.colunas.alguma());
        // "Só informa o nome" só vale quando nem a descrição nem os níveis de esforço dizem algo mais.
        self.sem_dados.set_visible(sem_nada_a_mostrar(c.colunas, m));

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

/// O provedor só deu o nome: nenhuma coluna da lista, nenhuma descrição, nenhum nível de esforço.
fn sem_nada_a_mostrar(colunas: Colunas, m: &Modelo) -> bool {
    !colunas.alguma() && m.descricao.is_empty() && m.esforcos.is_empty()
}

fn sim_ou_nao(v: Option<bool>) -> String {
    match v {
        Some(true) => t!("dash.seletor.sim").into_owned(),
        Some(false) => t!("dash.seletor.nao").into_owned(),
        None => t!("dash.seletor.nao_informado").into_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sim_nao_ou_nao_informado() {
        crate::ui::testes_i18n::com_idioma("pt", || {
            assert_eq!(sim_ou_nao(Some(true)), "Sim");
            assert_eq!(sim_ou_nao(Some(false)), "Não");
            assert_eq!(sim_ou_nao(None), "Não informado");
        });
    }

    #[test]
    fn so_diz_que_o_provedor_so_informa_o_nome_quando_e_verdade() {
        let modelo = |v| Modelo::do_json(&v, 0).unwrap();
        let so_nome = modelo(serde_json::json!({"id": "a"}));
        assert!(sem_nada_a_mostrar(Colunas::default(), &so_nome));
        // Uma descrição ou um nível de esforço já é o que mostrar: o aviso sai.
        let com_frase = modelo(serde_json::json!({"id": "a", "descricao": "Rápido"}));
        assert!(!sem_nada_a_mostrar(Colunas::default(), &com_frase));
        let com_esforco = modelo(serde_json::json!({"id": "a", "esforcos": ["low"]}));
        assert!(!sem_nada_a_mostrar(Colunas::default(), &com_esforco));
        // Qualquer coluna da lista também.
        let com_contexto = Colunas {
            contexto: true,
            ..Colunas::default()
        };
        assert!(!sem_nada_a_mostrar(com_contexto, &so_nome));
    }
}

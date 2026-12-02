//! Na página Inteligência artificial, cada função (Chat, Ações no texto, Assistente, Corretor, Doutor) mostra o
//! modelo que usa e deixa trocá-lo ali mesmo, sem ir a outra tela.
//!
//! - `dados`: o que a linha escreve e o que o menu oferece, em funções puras (com testes);
//! - `popover` e `esforco`: o menu do modelo e as pílulas de esforço;
//! - este arquivo: a linha de cada função, o que ela sabe dos modelos do computador e o que fazer ao escolher.

mod dados;
mod esforco;
mod popover;
#[cfg(test)]
pub(crate) mod qa;

pub use dados::{Funcao, UsoDeProvedor, FUNCOES};

use crate::ui::backend::{restart_ai, run_async};
use crate::ui::conf;
use crate::ui::esforco as niveis_de_esforco;
use crate::ui::ia_ref::{is_referencia_nuvem, mapa_rapido_de_provedores, parse_json_resposta};
use crate::ui::kit::ajustes;
use crate::ui::kit::linhas::{botao, linha_liga_com_extra, Estilo};
use crate::ui::kit::nav::{self, Destino};
use crate::ui::provedores::seletor::agente::{CHAVE_ACESSO, CHAVE_MODO};
use adw::prelude::*;
use dados::AcaoDoAviso;
use libadwaita as adw;
use rust_i18n::t;
use serde_json::Value;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

/// As funções que estão com o modelo de um provedor agora, lidas do `corretor.conf`. Com a IA toda desligada, nenhuma.
pub fn usos_de_provedor_agora() -> Vec<UsoDeProvedor> {
    if !conf::get_bool("ia", true) {
        return Vec::new();
    }
    let escolhas: Vec<dados::Escolha> = FUNCOES
        .iter()
        .map(|f| dados::Escolha {
            funcao: *f,
            ligada: conf::get_bool(f.chave_liga, true),
            valor: conf::get(f.chave_modelo).unwrap_or_default(),
            nivel: conf::get(&f.chave_esforco()),
        })
        .collect();
    dados::usos_de_provedor(&escolhas)
}

/// Largura do botão do modelo, em caracteres: todos iguais, para a coluna ficar alinhada (o nome comprido é cortado
/// com "…" e a dica mostra inteiro).
const LARGURA_BOTAO_EM_CARACTERES: i32 = 22;

/// O que as cinco linhas têm em comum: os modelos do computador (pedidos só quando alguém abre um menu) e quais
/// provedores de nuvem respondem rápido o bastante para o Corretor.
pub struct Contexto {
    /// A resposta do `clippit-correct --modelos`, guardada enquanto a página fica aberta.
    dados: RefCell<Option<Value>>,
    carregando: Cell<bool>,
    esperando: RefCell<Vec<Box<dyn FnOnce()>>>,
    /// Por provedor, se ele responde em menos de 1 segundo.
    rapido: RefCell<HashMap<String, bool>>,
    rapido_pedido: Cell<bool>,
    /// Dados de teste ou de QA: nunca fala com o `clippit-correct`.
    fixo: bool,
    linhas: RefCell<Vec<Rc<LinhaFuncao>>>,
}

impl Contexto {
    pub fn novo() -> Rc<Self> {
        Rc::new(Self::vazio(false))
    }

    fn vazio(fixo: bool) -> Self {
        Self {
            dados: RefCell::new(None),
            carregando: Cell::new(false),
            esperando: RefCell::new(Vec::new()),
            rapido: RefCell::new(HashMap::new()),
            rapido_pedido: Cell::new(false),
            fixo,
            linhas: RefCell::new(Vec::new()),
        }
    }

    /// Um contexto com os modelos e os provedores já conhecidos (QA e testes).
    #[cfg(test)]
    pub fn com_dados(dados: Value, rapido: HashMap<String, bool>) -> Rc<Self> {
        let ctx = Self::vazio(true);
        *ctx.dados.borrow_mut() = Some(dados);
        *ctx.rapido.borrow_mut() = rapido;
        Rc::new(ctx)
    }

    /// Um contexto que ainda não sabe quais modelos o computador tem (o menu mostra "procurando").
    #[cfg(test)]
    pub fn sem_dados() -> Rc<Self> {
        Rc::new(Self::vazio(true))
    }

    fn dados(&self) -> Option<Value> {
        self.dados.borrow().clone()
    }

    fn rapido_por_provedor(&self) -> HashMap<String, bool> {
        self.rapido.borrow().clone()
    }

    /// Chama `depois` quando os modelos do computador estiverem à mão: já, se já foram pedidos, ou assim que o
    /// `clippit-correct --modelos` responder. Vários pedidos ao mesmo tempo viram uma consulta só.
    fn com_dados_dos_modelos(self: &Rc<Self>, depois: impl FnOnce() + 'static) {
        if self.fixo || self.dados.borrow().is_some() {
            depois();
            return;
        }
        self.esperando.borrow_mut().push(Box::new(depois));
        if self.carregando.replace(true) {
            return;
        }
        let ctx = self.clone();
        run_async(&["--modelos"], move |saida| {
            let dados: Value = serde_json::from_str(&saida).unwrap_or(Value::Null);
            *ctx.dados.borrow_mut() = Some(dados);
            ctx.carregando.set(false);
            let esperando = std::mem::take(&mut *ctx.esperando.borrow_mut());
            for depois in esperando {
                depois();
            }
        });
    }

    /// Quais provedores respondem rápido: pedido uma vez (não muda enquanto o painel está aberto).
    fn pedir_provedores_rapidos(self: &Rc<Self>) {
        if self.fixo || self.rapido_pedido.replace(true) {
            return;
        }
        let ctx = self.clone();
        run_async(&["--provedores"], move |saida| {
            let dados = parse_json_resposta(&saida);
            *ctx.rapido.borrow_mut() = mapa_rapido_de_provedores(&dados);
            ctx.atualizar_todas();
        });
    }

    /// A linha de uma função. Ela só passa a ser atualizada com as demais depois de criada aqui.
    pub fn linha(self: &Rc<Self>, funcao: Funcao) -> Rc<LinhaFuncao> {
        let linha = LinhaFuncao::nova(self, funcao);
        self.linhas.borrow_mut().push(linha.clone());
        linha
    }

    /// Lê de novo o que está gravado e refaz o botão, a descrição e o aviso de cada função.
    pub fn atualizar_todas(&self) {
        // Cópia: uma linha pode abrir outra tela ou refazer coisas enquanto é atualizada.
        let linhas = self.linhas.borrow().clone();
        for linha in linhas {
            linha.atualizar(self);
        }
    }

    /// A página apareceu: a lista de modelos do computador pode ter mudado (alguém baixou um na tela Modelos
    /// locais) e o resto pode ter sido trocado por outra tela (o seletor da nuvem, por exemplo).
    pub fn ao_mostrar(self: &Rc<Self>) {
        if !self.fixo {
            *self.dados.borrow_mut() = None;
        }
        self.pedir_provedores_rapidos();
        self.atualizar_todas();
    }
}

/// A linha de uma função: título, descrição, botão do modelo e interruptor; embaixo dela, a faixa de aviso.
pub struct LinhaFuncao {
    funcao: Funcao,
    pub linha: adw::ActionRow,
    /// A faixa que aparece embaixo da linha quando há algo a avisar (escondida enquanto não há).
    pub aviso: adw::ActionRow,
    botao: gtk::MenuButton,
    nome: gtk::Label,
    origem: gtk::Label,
    botao_do_aviso: gtk::Button,
    acao_do_aviso: Cell<AcaoDoAviso>,
}

impl LinhaFuncao {
    fn nova(ctx: &Rc<Contexto>, funcao: Funcao) -> Rc<Self> {
        let (botao, nome, origem) = botao_do_modelo();
        // O menu é montado a cada vez que o botão é clicado: assim ele já nasce com o que está gravado agora.
        botao.set_create_popup_func({
            let ctx = Rc::downgrade(ctx);
            move |b| {
                if let Some(ctx) = ctx.upgrade() {
                    b.set_popover(Some(&popover::montar(&ctx, funcao, b)));
                }
            }
        });
        let linha = linha_liga_com_extra(
            &funcao.titulo(),
            &funcao.descricao(),
            conf::get_bool(funcao.chave_liga, true),
            &botao,
            {
                let ctx = Rc::downgrade(ctx);
                move |ligada| {
                    ajustes::salvar_conf(funcao.chave_liga, ajustes::texto_bool(ligada));
                    if let Some(ctx) = ctx.upgrade() {
                        ctx.atualizar_todas();
                    }
                }
            },
        );
        let (aviso, botao_do_aviso) = faixa_de_aviso();
        let linha = Rc::new(Self {
            funcao,
            linha,
            aviso,
            botao,
            nome,
            origem,
            botao_do_aviso,
            acao_do_aviso: Cell::new(AcaoDoAviso::LigarNuvem),
        });
        linha.botao_do_aviso.connect_clicked({
            let linha = Rc::downgrade(&linha);
            move |_| {
                if let Some(linha) = linha.upgrade() {
                    linha.acionar_aviso();
                }
            }
        });
        linha
    }

    fn acionar_aviso(&self) {
        match self.acao_do_aviso.get() {
            AcaoDoAviso::LigarNuvem => nav::ir_para(Destino::IaNuvem),
            AcaoDoAviso::TrocarModelo => self.botao.popup(),
        }
    }

    fn atualizar(&self, ctx: &Contexto) {
        let funcao = &self.funcao;
        let valor = conf::get(funcao.chave_modelo).unwrap_or_default();
        let nivel = conf::get(&funcao.chave_esforco());
        let rotulo = dados::rotulo(&valor, nivel.as_deref());
        self.nome.set_text(&rotulo.modelo);
        self.origem.set_text(&rotulo.origem);
        self.botao.set_tooltip_text(Some(&rotulo.completo));
        self.botao.update_property(&[
            gtk::accessible::Property::Label(&t!(
                "dash.ia.modelo_titulo",
                funcao = funcao.titulo()
            )),
            gtk::accessible::Property::Description(&rotulo.completo),
        ]);

        let acesso = conf::get(CHAVE_ACESSO).unwrap_or_else(|| "perguntar".into());
        let modo = conf::get(CHAVE_MODO).unwrap_or_else(|| "conversa".into());
        self.linha
            .set_subtitle(&dados::descricao_da_funcao(funcao, &valor, &acesso, &modo));

        // IA desligada: a função inteira fica cinza e não há o que avisar. Função desligada também não avisa.
        let ia_ligada = conf::get_bool("ia", true);
        self.linha.set_sensitive(ia_ligada);
        let aviso = if ia_ligada && conf::get_bool(funcao.chave_liga, true) {
            dados::aviso(
                funcao,
                &valor,
                conf::get_bool("nuvem", false),
                &ctx.rapido.borrow(),
                conf::get_bool("nuvem_fallback_local", true),
            )
        } else {
            None
        };
        match aviso {
            Some(aviso) => {
                self.aviso.set_title(&aviso.titulo());
                self.aviso.set_subtitle(&aviso.descricao());
                let acao = aviso.rotulo_da_acao();
                self.botao_do_aviso.set_label(&acao);
                self.botao_do_aviso
                    .update_property(&[gtk::accessible::Property::Label(&acao)]);
                self.acao_do_aviso.set(aviso.acao());
                self.aviso.set_visible(true);
            }
            None => self.aviso.set_visible(false),
        }
    }
}

/// O botão do modelo: o nome em cima, de onde ele vem embaixo e a seta de quem abre um menu.
fn botao_do_modelo() -> (gtk::MenuButton, gtk::Label, gtk::Label) {
    let linha_de_texto = |classe: &str| {
        let rotulo = gtk::Label::new(None);
        rotulo.add_css_class(classe);
        rotulo.set_xalign(0.0);
        rotulo.set_ellipsize(gtk::pango::EllipsizeMode::End);
        rotulo.set_width_chars(LARGURA_BOTAO_EM_CARACTERES);
        rotulo.set_max_width_chars(LARGURA_BOTAO_EM_CARACTERES);
        rotulo
    };
    let nome = linha_de_texto("clip-modelo-nome");
    let origem = linha_de_texto("clip-modelo-origem");
    let coluna = gtk::Box::new(gtk::Orientation::Vertical, 1);
    coluna.append(&nome);
    coluna.append(&origem);
    let botao = gtk::MenuButton::new();
    botao.add_css_class("clip-modelo");
    botao.set_valign(gtk::Align::Center);
    botao.set_always_show_arrow(true);
    botao.set_child(Some(&coluna));
    (botao, nome, origem)
}

/// A faixa âmbar de aviso, com o botão da ação (o texto e a ação dependem do aviso, e vêm em `atualizar`).
fn faixa_de_aviso() -> (adw::ActionRow, gtk::Button) {
    let faixa = adw::ActionRow::new();
    faixa.set_visible(false);
    faixa.add_css_class("clip-aviso");
    let icone = gtk::Image::from_icon_name("dialog-warning-symbolic");
    icone.add_css_class("clip-aviso-icone");
    faixa.add_prefix(&icone);
    let acao = botao("", Estilo::Normal);
    acao.add_css_class("clip-nivel");
    faixa.add_suffix(&acao);
    (faixa, acao)
}

/// Gravou a escolha do menu: troca o modelo da função, acerta o esforço (que era do modelo de antes) e manda a IA
/// recarregar. `esforco_de` é a função cujo esforço vem junto ("Mesmo modelo de: …").
fn aplicar(ctx: &Rc<Contexto>, funcao: Funcao, valor: &str, esforco_de: Option<&'static str>) {
    if conf::get(funcao.chave_modelo).unwrap_or_default() != valor {
        ajustes::salvar_conf(funcao.chave_modelo, valor);
        match esforco_de {
            Some(origem) => copiar_esforco(origem, funcao),
            None if !is_referencia_nuvem(valor) => esquecer_esforco(funcao),
            None => {}
        }
        restart_ai();
    }
    ctx.atualizar_todas();
}

/// O nível de esforço de `de` passa a valer para `para`; se `de` não tem nível (Auto), `para` também volta ao Auto.
fn copiar_esforco(de: &str, para: Funcao) {
    let nivel = conf::get(&niveis_de_esforco::chave(de))
        .map(|n| n.trim().to_string())
        .filter(|n| !n.is_empty());
    match nivel {
        Some(nivel) => ajustes::salvar_conf(&para.chave_esforco(), &nivel),
        None => esquecer_esforco(para),
    }
}

/// Trocou o modelo por um do computador (ou pelo padrão): o nível de esforço guardado era do modelo de nuvem de
/// antes, e só o seletor sabe quais níveis um modelo novo aceita. Quem nunca usou esforço não ganha uma linha
/// vazia no `corretor.conf`.
fn esquecer_esforco(funcao: Funcao) {
    let chave = funcao.chave_esforco();
    if conf::get(&chave).is_some_and(|v| !v.trim().is_empty()) {
        ajustes::salvar_conf(&chave, "");
    }
}

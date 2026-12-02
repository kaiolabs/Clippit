//! As ações de IA da sessão: ler o texto da imagem, esconder dados sensíveis, perguntar sobre ela e traduzir.
//!
//! Todas partem da área escolhida já achatada (as anotações e os mosaicos aplicados), gravada num PNG
//! temporário que some quando a ação termina, e rodam em outra linha de execução: a tela nunca trava
//! esperando o OCR ou o modelo. A resposta volta ao laço principal, e só vale se ainda for a que se espera
//! (o painel pode ter sido fechado, a captura também).

use super::painel_ia::{Atalho, PainelIa};
use super::sessao::Sessao;
use crate::anotacao::Anotacao;
use crate::captura::imagem::png_bytes;
use crate::captura::PastaTemp;
use crate::geometria::RetanguloPx;
use crate::ia::{sensiveis, Caixas, Destino, ErroIa, Resposta};
use crate::saida::{self, Copia};
use anyhow::{anyhow, Context, Result};
use gtk::glib::Propagation;
use gtk::prelude::*;
use gtk::{gdk, gio, glib};
use rust_i18n::t;
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};

/// O que a IA está fazendo agora. Uma coisa de cada vez.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Trabalho {
    LerTexto,
    Esconder,
    Perguntar,
}

/// Uma pergunta para a IA e o texto que a pessoa vê dela (o nome do atalho, ou o que ela digitou).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Pedido {
    pub pergunta: String,
    pub rotulo: String,
}

impl Pedido {
    pub fn do_atalho(atalho: Atalho) -> Self {
        Self {
            pergunta: atalho.pergunta(),
            rotulo: atalho.rotulo(),
        }
    }
}

#[derive(Debug, Default)]
pub(super) struct EstadoIa {
    /// O monitor onde o painel está aberto (só um por vez).
    pub painel: Option<usize>,
    /// Para onde a pergunta iria, depois que o `clippit-correct` respondeu.
    pub destino: Option<Destino>,
    /// A última resposta, em texto puro (o que "Copiar a resposta" copia).
    pub resposta: Option<String>,
    /// A pergunta que sai sozinha assim que o destino chegar, se for local (o botão Traduzir).
    pub enviar_ao_abrir: Option<Pedido>,
    /// Muda a cada abertura e fechamento do painel: um destino que chega depois não aparece. (A resposta de uma
    /// pergunta tem o número do pedido para isso.)
    pub painel_geracao: u64,
    /// O que está rodando e o número do pedido.
    pub trabalho: Option<(Trabalho, u64)>,
    pub pedidos: u64,
}

/// A área escolhida num PNG numa pasta privada, que some junto com esta guarda.
struct ImagemParaIa {
    _pasta: PastaTemp,
    caminho: PathBuf,
}

impl ImagemParaIa {
    fn criar(superficie: &cairo::ImageSurface) -> Result<Self> {
        let pasta = PastaTemp::nova()?;
        let caminho = pasta.arquivo("recorte.png");
        let png = png_bytes(superficie)?;
        let mut arquivo = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&caminho)
            .with_context(|| format!("criar {}", caminho.display()))?;
        arquivo
            .write_all(&png)
            .with_context(|| format!("gravar {}", caminho.display()))?;
        Ok(Self {
            _pasta: pasta,
            caminho,
        })
    }

    fn caminho(&self) -> &Path {
        &self.caminho
    }
}

/// O que uma ação de IA precisa saber do recorte para voltar ao lugar certo da tela.
struct Preparada {
    imagem: ImagemParaIa,
    monitor: usize,
    area: RetanguloPx,
    escala: (f64, f64),
}

/// Os tarjas e as respostas só voltam para a sessão se ela ainda existir e estiver aberta.
fn sessao_viva(fraca: &Weak<Sessao>) -> Option<Rc<Sessao>> {
    fraca.upgrade().filter(|s| s.ativa())
}

impl Sessao {
    /// Há uma ação de IA rodando?
    pub(super) fn ia_ocupada(&self) -> bool {
        self.estado.borrow().ia.trabalho.is_some()
    }

    /// Reserva a vez da IA. `None` se ela já está ocupada.
    fn comecar_trabalho(&self, trabalho: Trabalho) -> Option<u64> {
        let mut e = self.estado.borrow_mut();
        if e.ia.trabalho.is_some() {
            return None;
        }
        e.ia.pedidos += 1;
        let pedido = e.ia.pedidos;
        e.ia.trabalho = Some((trabalho, pedido));
        Some(pedido)
    }

    /// Libera a vez. `false` quando o pedido foi cancelado no meio (o painel foi fechado): o resultado
    /// que chegou não vale.
    fn terminar_trabalho(&self, pedido: u64) -> bool {
        let mut e = self.estado.borrow_mut();
        if e.ia.trabalho.is_some_and(|(_, atual)| atual == pedido) {
            e.ia.trabalho = None;
            true
        } else {
            false
        }
    }

    /// Roda `trabalho` fora do laço principal e entrega o resultado a `depois`, de volta nele. Nada acontece
    /// se a captura já fechou.
    fn rodar_ia<T, F, D>(self: &Rc<Self>, trabalho: F, depois: D)
    where
        T: Send + 'static,
        F: FnOnce() -> Result<T, ErroIa> + Send + 'static,
        D: FnOnce(&Rc<Sessao>, Result<T, ErroIa>) + 'static,
    {
        let fraca = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            let resultado = match gio::spawn_blocking(trabalho).await {
                Ok(resultado) => resultado,
                // A linha de execução caiu (um pânico): é um erro como outro qualquer para a tela.
                Err(_) => Err(ErroIa::Falhou(t!("captura.ia_erro_generico").into_owned())),
            };
            if let Some(sessao) = sessao_viva(&fraca) {
                depois(&sessao, resultado);
            }
        });
    }

    /// A área escolhida, achatada, num PNG temporário. `None` quando não há seleção ou não deu para preparar
    /// (e então a pessoa já foi avisada).
    fn preparar_para_ia(self: &Rc<Self>) -> Option<Preparada> {
        let recorte = match self.recorte_com_origem() {
            Ok(Some(recorte)) => recorte,
            Ok(None) => return None,
            Err(erro) => {
                self.aviso(
                    &t!("captura.ia_erro_imagem", motivo = format!("{erro:#}")),
                    true,
                );
                return None;
            }
        };
        match ImagemParaIa::criar(&recorte.imagem) {
            Ok(imagem) => Some(Preparada {
                imagem,
                monitor: recorte.monitor,
                area: recorte.area,
                escala: recorte.escala,
            }),
            Err(erro) => {
                self.aviso(
                    &t!("captura.ia_erro_imagem", motivo = format!("{erro:#}")),
                    true,
                );
                None
            }
        }
    }

    /// Mexe no painel do monitor `idx`, se a janela ainda existir.
    fn com_painel(&self, idx: usize, acao: impl FnOnce(&PainelIa)) {
        if let Some(janela) = self.janelas.borrow().get(idx) {
            acao(&janela.painel);
        }
    }

    // ---- ler texto ------------------------------------------------------------------------------

    /// Lê o texto da área escolhida e o copia.
    pub(super) fn ler_texto(self: &Rc<Self>) {
        self.confirmar_texto();
        let Some(preparada) = self.preparar_para_ia() else {
            return;
        };
        let Some(pedido) = self.comecar_trabalho(Trabalho::LerTexto) else {
            return;
        };
        self.atualizar();
        self.aviso_fixo(&t!("captura.ia_lendo"));
        let correct = self.correct.borrow().clone();
        self.rodar_ia(
            move || correct.ler_texto(preparada.imagem.caminho()),
            move |sessao, resultado| {
                if !sessao.terminar_trabalho(pedido) {
                    return;
                }
                sessao.atualizar();
                match resultado {
                    Ok(texto) if texto.trim().is_empty() => {
                        sessao.aviso(&t!("captura.ia_sem_texto"), false);
                    }
                    Ok(texto) => sessao.texto_lido(&texto),
                    Err(erro) => sessao.aviso(&erro.mensagem(), true),
                }
            },
        );
    }

    fn texto_lido(self: &Rc<Self>, texto: &str) {
        match self.copiar_texto(texto) {
            Ok(()) => {
                self.aviso(
                    &t!(
                        "captura.ia_texto_copiado",
                        caracteres = texto.chars().count()
                    ),
                    false,
                );
                if self.config.fechar_ao_copiar {
                    self.fechar_depois(1100);
                }
            }
            Err(erro) => self.aviso(
                &t!("captura.ia_erro_copiar_texto", motivo = format!("{erro:#}")),
                true,
            ),
        }
    }

    /// Copia um texto para a área de transferência, pelo mesmo caminho da imagem.
    pub(super) fn copiar_texto(&self, texto: &str) -> Result<()> {
        if saida::copia_do_ambiente() == Copia::WlCopy {
            match saida::copiar_com_wl_copy(texto.as_bytes(), saida::TIPO_TEXTO) {
                Ok(()) => return Ok(()),
                Err(erro) => {
                    eprintln!("clippit-captura: wl-copy falhou ({erro:#}); usando o GTK");
                }
            }
        }
        let display = gdk::Display::default().ok_or_else(|| anyhow!("sem acesso à tela"))?;
        let clipboard = display.clipboard();
        clipboard.set_text(texto);
        *self.clipboard.borrow_mut() = Some(clipboard);
        Ok(())
    }

    // ---- esconder dados sensíveis ---------------------------------------------------------------

    /// Procura e-mails, telefones, CPF, cartões e chaves na área escolhida e tapa cada um com uma tarja.
    pub(super) fn esconder_dados(self: &Rc<Self>) {
        self.confirmar_texto();
        let Some(preparada) = self.preparar_para_ia() else {
            return;
        };
        let Some(pedido) = self.comecar_trabalho(Trabalho::Esconder) else {
            return;
        };
        self.atualizar();
        self.aviso_fixo(&t!("captura.ia_escondendo"));
        let correct = self.correct.borrow().clone();
        let Preparada {
            imagem,
            monitor,
            area,
            escala,
        } = preparada;
        self.rodar_ia(
            move || correct.achar_palavras(imagem.caminho()),
            move |sessao, resultado| {
                if !sessao.terminar_trabalho(pedido) {
                    return;
                }
                sessao.atualizar();
                match resultado {
                    Ok(caixas) => sessao.tarjar(monitor, area, escala, &caixas),
                    Err(erro) => sessao.aviso(&erro.mensagem(), true),
                }
            },
        );
    }

    /// Põe as tarjas na imagem do monitor onde a leitura foi feita (e não onde a seleção está agora: ela pode
    /// ter mudado enquanto o OCR rodava) e avisa quantas.
    fn tarjar(
        self: &Rc<Self>,
        monitor: usize,
        area: RetanguloPx,
        escala: (f64, f64),
        caixas: &Caixas,
    ) {
        if caixas.sem_texto() {
            self.aviso(&t!("captura.ia_sem_texto"), false);
            return;
        }
        let trechos = sensiveis::achar_trechos(caixas);
        let areas = sensiveis::juntar_areas(trechos.iter().map(|t| t.area).collect());
        if areas.is_empty() {
            self.aviso(&t!("captura.ia_nada_sensivel"), false);
            return;
        }
        let quantas = areas.len();
        let na_tela = sensiveis::para_tela(&areas, (f64::from(area.x), f64::from(area.y)), escala);
        self.adicionar(monitor, Anotacao::Tarjas { areas: na_tela });
        let aviso = if quantas == 1 {
            t!("captura.ia_escondeu_um")
        } else {
            t!("captura.ia_escondeu_varios", n = quantas)
        };
        self.aviso(&aviso, false);
    }

    // ---- painel de perguntas --------------------------------------------------------------------

    /// Abre o painel ao lado da seleção. Com `inicial`, a pergunta sai sozinha quando o destino for local;
    /// na nuvem a pessoa confirma clicando (o atalho vem destacado).
    pub(super) fn abrir_painel_ia(self: &Rc<Self>, inicial: Option<Pedido>) {
        self.confirmar_texto();
        let (idx, geracao) = {
            let mut e = self.estado.borrow_mut();
            let Some(idx) = e.monitor.filter(|_| e.selecao.retangulo().is_some()) else {
                return;
            };
            e.ia.painel = Some(idx);
            e.ia.destino = None;
            e.ia.resposta = None;
            e.ia.enviar_ao_abrir = inicial;
            e.ia.painel_geracao += 1;
            // Uma pergunta de antes, ainda sem resposta, deixa de valer.
            if matches!(e.ia.trabalho, Some((Trabalho::Perguntar, _))) {
                e.ia.trabalho = None;
            }
            (idx, e.ia.painel_geracao)
        };
        for (i, janela) in self.janelas.borrow().iter().enumerate() {
            janela.painel.reiniciar();
            if i == idx {
                janela.painel.mostrar_consultando();
            }
        }
        self.atualizar();
        let correct = self.correct.borrow().clone();
        self.rodar_ia(
            move || correct.destino(),
            move |sessao, resultado| sessao.destino_chegou(geracao, resultado),
        );
    }

    /// Fecha o painel e esquece a pergunta em andamento. `false` se não estava aberto.
    pub(super) fn fechar_painel_ia(self: &Rc<Self>) -> bool {
        let idx = {
            let mut e = self.estado.borrow_mut();
            let Some(idx) = e.ia.painel.take() else {
                return false;
            };
            e.ia.destino = None;
            e.ia.resposta = None;
            e.ia.enviar_ao_abrir = None;
            e.ia.painel_geracao += 1;
            if matches!(e.ia.trabalho, Some((Trabalho::Perguntar, _))) {
                e.ia.trabalho = None;
            }
            idx
        };
        if let Some(janela) = self.janelas.borrow().get(idx) {
            janela.painel.reiniciar();
            // O foco volta para a imagem: as letras voltam a escolher ferramentas.
            GtkWindowExt::set_focus(&janela.janela, gtk::Widget::NONE);
        }
        self.atualizar();
        true
    }

    fn destino_chegou(self: &Rc<Self>, geracao: u64, resultado: Result<Destino, ErroIa>) {
        let (idx, inicial) = {
            let e = self.estado.borrow();
            match e.ia.painel {
                Some(idx) if e.ia.painel_geracao == geracao => (idx, e.ia.enviar_ao_abrir.clone()),
                _ => return,
            }
        };
        let destino = match resultado {
            Ok(destino) => destino,
            Err(erro) => {
                self.com_painel(idx, |p| p.mostrar_falha_do_destino(&erro));
                return;
            }
        };
        {
            let mut e = self.estado.borrow_mut();
            e.ia.destino = Some(destino.clone());
            e.ia.enviar_ao_abrir = None;
        }
        self.com_painel(idx, |p| p.mostrar_destino(&destino));
        if let Some(pedido) = inicial.filter(|_| destino.pode_enviar) {
            if destino.nuvem {
                // Nada sai para a nuvem sem um clique que a pessoa deu depois de ler o aviso.
                self.com_painel(idx, |p| p.destacar_atalho(Atalho::Traduzir));
            } else {
                self.perguntar(pedido);
                return;
            }
        }
        if destino.pode_enviar {
            self.com_painel(idx, |p| {
                p.campo.grab_focus();
            });
        }
    }

    /// Manda a pergunta, sobre a área escolhida agora. `false` se não saiu (painel fechado, destino que não
    /// deixa enviar, IA ocupada).
    pub(super) fn perguntar(self: &Rc<Self>, pedido: Pedido) -> bool {
        let pergunta = pedido.pergunta.trim().to_string();
        if pergunta.is_empty() {
            return false;
        }
        let idx = {
            let e = self.estado.borrow();
            match (e.ia.painel, &e.ia.destino) {
                (Some(idx), Some(destino)) if destino.pode_enviar => idx,
                _ => return false,
            }
        };
        if self.ia_ocupada() {
            return false;
        }
        let Some(preparada) = self.preparar_para_ia() else {
            return false;
        };
        let Some(numero) = self.comecar_trabalho(Trabalho::Perguntar) else {
            return false;
        };
        self.estado.borrow_mut().ia.resposta = None;
        self.com_painel(idx, |p| p.mostrar_pensando(&pedido.rotulo));
        self.atualizar();
        let correct = self.correct.borrow().clone();
        self.rodar_ia(
            move || correct.perguntar(preparada.imagem.caminho(), &pergunta),
            move |sessao, resultado| sessao.resposta_chegou(numero, idx, resultado),
        );
        true
    }

    /// A pergunta que a pessoa digitou no campo (Enter ou o botão de enviar).
    pub(super) fn perguntar_digitado(self: &Rc<Self>) {
        let Some(idx) = self.estado.borrow().ia.painel else {
            return;
        };
        let texto = self
            .janelas
            .borrow()
            .get(idx)
            .map(|j| j.painel.pergunta_digitada())
            .unwrap_or_default();
        let enviada = self.perguntar(Pedido {
            pergunta: texto.clone(),
            rotulo: texto,
        });
        if enviada {
            self.com_painel(idx, PainelIa::limpar_campo);
        }
    }

    fn resposta_chegou(
        self: &Rc<Self>,
        numero: u64,
        idx: usize,
        resultado: Result<Resposta, ErroIa>,
    ) {
        // Cancelada (o painel foi fechado ou aberto de novo): a vez já foi devolvida e a resposta não é de
        // ninguém. Fechar e abrir o painel cancelam a pergunta em andamento, então um pedido que ainda vale
        // é sempre de um painel que continua aberto.
        if !self.terminar_trabalho(numero) {
            return;
        }
        match &resultado {
            Ok(resposta) => {
                self.estado.borrow_mut().ia.resposta = Some(resposta.resposta.clone());
                self.com_painel(idx, |p| p.mostrar_resposta(resposta));
            }
            Err(erro) => self.com_painel(idx, |p| p.mostrar_erro(erro)),
        }
        self.atualizar();
    }

    /// Copia a última resposta (o texto original, sem a formatação do painel).
    pub(super) fn copiar_resposta(self: &Rc<Self>) {
        let Some(texto) = self.estado.borrow().ia.resposta.clone() else {
            return;
        };
        match self.copiar_texto(&texto) {
            Ok(()) => self.aviso(&t!("captura.ia_resposta_copiada"), false),
            Err(erro) => self.aviso(
                &t!("captura.ia_erro_copiar_texto", motivo = format!("{erro:#}")),
                true,
            ),
        }
    }
}

/// Liga os botões, o campo e os atalhos do painel à sessão.
pub fn ligar_painel(fraca: &Weak<Sessao>, idx: usize, painel: &PainelIa) {
    // Esc com o cursor no campo: o campo não usa a tecla, mas não dependemos de ela subir até a janela
    // (como na caixa de texto, vale na fase de captura). Vai pelo mesmo caminho do Esc da janela: fecha o
    // painel, e só sem nada aberto fecha a captura.
    let teclas = gtk::EventControllerKey::new();
    teclas.set_propagation_phase(gtk::PropagationPhase::Capture);
    teclas.connect_key_pressed({
        let fraca = fraca.clone();
        move |_, tecla, _, mods| match fraca.upgrade() {
            Some(s) if tecla == gdk::Key::Escape && s.tecla(idx, tecla, mods) => Propagation::Stop,
            _ => Propagation::Proceed,
        }
    });
    painel.campo.add_controller(teclas);
    painel.fechar.connect_clicked({
        let fraca = fraca.clone();
        move |_| {
            if let Some(s) = fraca.upgrade() {
                s.fechar_painel_ia();
            }
        }
    });
    painel.enviar.connect_clicked({
        let fraca = fraca.clone();
        move |_| {
            if let Some(s) = fraca.upgrade() {
                s.perguntar_digitado();
            }
        }
    });
    painel.campo.connect_activate({
        let fraca = fraca.clone();
        move |_| {
            if let Some(s) = fraca.upgrade() {
                s.perguntar_digitado();
            }
        }
    });
    painel.copiar.connect_clicked({
        let fraca = fraca.clone();
        move |_| {
            if let Some(s) = fraca.upgrade() {
                s.copiar_resposta();
            }
        }
    });
    for (atalho, botao) in &painel.atalhos {
        let atalho = *atalho;
        botao.connect_clicked({
            let fraca = fraca.clone();
            move |_| {
                if let Some(s) = fraca.upgrade() {
                    s.perguntar(Pedido::do_atalho(atalho));
                }
            }
        });
    }
}

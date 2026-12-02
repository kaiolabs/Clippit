//! Uma captura em andamento: uma janela por monitor, a seleção e o que fazer com ela.
//!
//! Tudo o que muda de estado passa por aqui. Os widgets só desenham e repassam o mouse e o teclado.

use super::barras::{self, BarraAcoes, CaixaDeTexto};
use super::cena::{Cena, Visao};
use super::edicao::{cursor_do_ponteiro, ligar_ferramentas, ligar_texto, EdicaoDeTexto};
use super::ferramentas::{self, BarraFerramentas};
use super::ia::{ligar_painel, EstadoIa, Pedido};
use super::painel_ia::{Atalho, PainelIa};
use crate::anotacao::{Editor, Ferramenta, Prancheta};
use crate::captura::imagem::png_bytes;
use crate::captura::Quadro;
use crate::geometria::{self, Inicio, Ponto, Retangulo, RetanguloPx, Selecao};
use crate::ia::ClippitCorrect;
use crate::saida::{self, Copia};
use crate::tempo;
use anyhow::{anyhow, Context, Result};
use chrono::Local;
use clippit_core::config::CapturaConfig;
use gtk::glib::Propagation;
use gtk::prelude::*;
use gtk::{gdk, gio, glib};
use rust_i18n::t;
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};
use std::time::Duration;

/// Como as janelas são abertas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Modo {
    /// Tela cheia, uma por monitor: o uso de verdade.
    TelaCheia,
    /// Janela comum do tamanho da imagem (`--imagem`, testes e QA visual).
    Janela,
}

/// A área escolhida como imagem, e de onde ela veio.
pub(super) struct Recorte {
    /// O monitor da seleção.
    pub monitor: usize,
    /// Onde a imagem começa, em pixels da imagem do monitor.
    pub area: RetanguloPx,
    /// Pixels da imagem por pixel lógico.
    pub escala: (f64, f64),
    pub imagem: cairo::ImageSurface,
}

/// O que cada monitor traz para a sessão.
pub struct Entrada {
    pub quadro: Quadro,
    /// O monitor do GDK onde a janela vai (só em tela cheia).
    pub monitor: Option<gdk::Monitor>,
}

pub(super) struct JanelaMonitor {
    pub(super) janela: gtk::ApplicationWindow,
    pub(super) overlay: gtk::Overlay,
    pub(super) cena: Cena,
    pub(super) etiqueta: gtk::Label,
    dica: gtk::Label,
    pub(super) toast: gtk::Label,
    pub(super) barra: BarraAcoes,
    pub(super) ferramentas: BarraFerramentas,
    pub(super) texto: CaixaDeTexto,
    /// O painel de perguntas à IA.
    pub(super) painel: PainelIa,
    /// A imagem do monitor com as anotações por cima, e o desfazer.
    pub(super) editor: Editor,
    /// A textura da imagem sem anotação nenhuma, para voltar a ela sem refazer os pixels.
    pub(super) textura_original: gdk::Texture,
    quadro: Quadro,
}

pub(super) struct Estado {
    pub(super) selecao: Selecao,
    /// O monitor onde está a seleção (só um por vez).
    pub(super) monitor: Option<usize>,
    /// O que o botão do mouse está fazendo agora na seleção, se estiver apertado.
    gesto: Option<Inicio>,
    /// A ferramenta, a cor, a espessura e o desenho em andamento.
    pub(super) prancheta: Prancheta,
    /// A caixa de texto aberta, se houver.
    pub(super) texto: Option<EdicaoDeTexto>,
    /// Contador dos avisos, para um aviso velho não apagar o novo.
    aviso: u64,
    encerrada: bool,
    /// O painel de perguntas e o que a IA está fazendo.
    pub(super) ia: EstadoIa,
}

pub struct Sessao {
    app: gtk::Application,
    pub(super) config: CapturaConfig,
    pub(super) janelas: RefCell<Vec<JanelaMonitor>>,
    pub(super) estado: RefCell<Estado>,
    /// A cor e o tamanho da letra do campo de texto aberto (muda a cada texto).
    pub(super) estilo_texto: gtk::CssProvider,
    /// A área de transferência do GTK, quando foi por ela que copiamos.
    pub(super) clipboard: RefCell<Option<gdk::Clipboard>>,
    /// O programa que faz o OCR e responde às perguntas (um falso nos testes).
    pub(super) correct: RefCell<ClippitCorrect>,
    /// Mantém o programa vivo, depois de fechar, enquanto a imagem copiada ainda é nossa.
    retencao: RefCell<Option<gio::ApplicationHoldGuard>>,
    /// O diálogo de "Salvar como" aberto: o nativo some se ninguém o segura.
    dialogo_salvar: RefCell<Option<gtk::FileChooserNative>>,
    codigo_saida: Cell<u8>,
}

/// A imagem congelada como textura da GPU. Copia os pixels; a superfície continua sendo usada para recortar.
pub(super) fn textura_de(superficie: &mut cairo::ImageSurface) -> Result<gdk::Texture> {
    superficie.flush();
    let (largura, altura, passo) = (superficie.width(), superficie.height(), superficie.stride());
    let bytes = {
        let dados = superficie
            .data()
            .map_err(|e| anyhow!("ler os pixels da captura: {e}"))?;
        glib::Bytes::from(&dados[..])
    };
    Ok(gdk::MemoryTexture::new(
        largura,
        altura,
        gdk::MemoryFormat::B8g8r8a8Premultiplied,
        &bytes,
        passo.max(0) as usize,
    )
    .upcast())
}

/// O CSS do campo de texto, instalado na tela: a cor e o tamanho da letra vêm a cada texto aberto.
fn estilo_do_texto() -> gtk::CssProvider {
    let provider = gtk::CssProvider::new();
    if let Some(display) = gdk::Display::default() {
        gtk::style_context_add_provider_for_display(
            &display,
            &provider,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION + 1,
        );
    }
    provider
}

/// Quanto tempo uma mensagem fica na tela: 2,6 s para as curtas e mais para as compridas, até 12 s.
fn duracao_do_aviso(texto: &str) -> Duration {
    let letras = texto.chars().count() as u64;
    Duration::from_millis((1800 + 45 * letras).clamp(2600, 12_000))
}

fn tamanho_preferido(widget: &impl IsA<gtk::Widget>) -> (f64, f64) {
    let (_, natural) = widget.preferred_size();
    (f64::from(natural.width()), f64::from(natural.height()))
}

/// `/home/ana/Pictures/a.png` → `~/Pictures/a.png`.
fn encurtar(caminho: &Path) -> String {
    match dirs::home_dir() {
        Some(casa) if caminho.starts_with(&casa) => format!(
            "~/{}",
            caminho.strip_prefix(&casa).unwrap_or(caminho).display()
        ),
        _ => caminho.display().to_string(),
    }
}

impl Sessao {
    pub fn nova(
        app: &gtk::Application,
        config: CapturaConfig,
        entradas: Vec<Entrada>,
        modo: Modo,
    ) -> Result<Rc<Self>> {
        if entradas.is_empty() {
            return Err(anyhow!("nenhuma imagem para mostrar"));
        }
        let mut preparadas = Vec::with_capacity(entradas.len());
        for mut entrada in entradas {
            let textura = textura_de(&mut entrada.quadro.imagem)?;
            preparadas.push((entrada, textura));
        }
        let primeiro_limite = {
            let g = preparadas[0].0.quadro.geometria;
            Retangulo::novo(0.0, 0.0, g.largura, g.altura)
        };
        let ia_acoes = config.ia_acoes;
        let sessao = Rc::new_cyclic(|fraca: &Weak<Sessao>| {
            let janelas = preparadas
                .into_iter()
                .enumerate()
                .map(|(i, (entrada, textura))| {
                    construir_janela(fraca, i, app, entrada, textura, modo, ia_acoes)
                })
                .collect();
            Sessao {
                app: app.clone(),
                config,
                janelas: RefCell::new(janelas),
                estilo_texto: estilo_do_texto(),
                estado: RefCell::new(Estado {
                    selecao: Selecao::nova(primeiro_limite),
                    monitor: None,
                    gesto: None,
                    prancheta: Prancheta::default(),
                    texto: None,
                    aviso: 0,
                    encerrada: false,
                    ia: EstadoIa::default(),
                }),
                clipboard: RefCell::new(None),
                correct: RefCell::new(ClippitCorrect::padrao()),
                retencao: RefCell::new(None),
                dialogo_salvar: RefCell::new(None),
                codigo_saida: Cell::new(0),
            }
        });
        Ok(sessao)
    }

    pub fn mostrar(self: &Rc<Self>) {
        for (idx, janela) in self.janelas.borrow().iter().enumerate() {
            janela.janela.present();
            tempo::marcar(&format!("janela {idx}: apresentada ao compositor"));
            marcar_primeiro_quadro(&janela.janela, idx);
        }
        self.atualizar();
    }

    /// A captura ainda está aberta?
    pub fn ativa(&self) -> bool {
        !self.estado.borrow().encerrada
    }

    pub fn codigo_saida(&self) -> u8 {
        self.codigo_saida.get()
    }

    /// Encerra a captura marcando que algo deu errado (o código de saída do processo vira 1).
    pub fn falhar(self: &Rc<Self>) {
        self.codigo_saida.set(1);
        self.fechar();
    }

    /// Começa já com uma área escolhida (`--selecao`). Com `saida`, salva a área nesse arquivo e fecha.
    pub fn pre_selecionar(self: &Rc<Self>, area: Retangulo, saida: Option<PathBuf>) {
        {
            let mut estado = self.estado.borrow_mut();
            estado.monitor = Some(0);
            let mut selecao = Selecao::nova(self.limite(0));
            selecao.definir(area);
            estado.selecao = selecao;
        }
        self.atualizar();
        let Some(caminho) = saida else { return };
        let resultado = self
            .recorte()
            .and_then(|r| r.ok_or_else(|| anyhow!("a área escolhida ficou fora da imagem")))
            .and_then(|superficie| saida::salvar_em(&superficie, &caminho));
        if let Err(erro) = resultado {
            eprintln!("clippit-captura: {erro:#}");
            self.codigo_saida.set(1);
        }
        self.fechar();
    }

    /// O limite da seleção num monitor: a janela inteira, em pixels lógicos.
    pub(super) fn limite(&self, idx: usize) -> Retangulo {
        self.janelas
            .borrow()
            .get(idx)
            .map(|j| {
                Retangulo::novo(
                    0.0,
                    0.0,
                    j.quadro.geometria.largura,
                    j.quadro.geometria.altura,
                )
            })
            .unwrap_or_default()
    }

    // ---- mouse ----------------------------------------------------------------------------------

    pub(super) fn pressionar(self: &Rc<Self>, idx: usize, p: Ponto) {
        // Clicar em qualquer lugar da tela termina a caixa de texto que estiver aberta.
        self.confirmar_texto();
        // E tira o foco do campo do painel: as letras voltam a escolher ferramentas.
        if let Some(j) = self.janelas.borrow().get(idx) {
            GtkWindowExt::set_focus(&j.janela, gtk::Widget::NONE);
        }
        if self.comecar_desenho(idx, p) {
            return;
        }
        let trocou_de_monitor = self.estado.borrow().monitor != Some(idx);
        if trocou_de_monitor {
            self.fechar_painel_ia();
        }
        let inicio = {
            let mut e = self.estado.borrow_mut();
            if e.monitor != Some(idx) {
                e.monitor = Some(idx);
                e.selecao = Selecao::nova(self.limite(idx));
            }
            let inicio = e.selecao.pressionar(p);
            e.gesto = Some(inicio);
            inicio
        };
        // Uma seleção nova é outra imagem: a conversa com a IA sobre a anterior não vale mais.
        if inicio == Inicio::Criando {
            self.fechar_painel_ia();
        }
        self.atualizar();
    }

    /// `restringir` é o Shift: linhas em múltiplos de 45° e formas quadradas.
    pub(super) fn arrastar(&self, p: Ponto, restringir: bool) {
        {
            let mut e = self.estado.borrow_mut();
            if e.prancheta.desenhando() {
                e.prancheta.mover(p, restringir);
            } else {
                e.selecao.arrastar(p);
            }
        }
        self.atualizar();
    }

    pub(super) fn soltar(self: &Rc<Self>, idx: usize, p: Ponto, restringir: bool) {
        let desenhando = self.estado.borrow().prancheta.desenhando();
        if desenhando {
            self.terminar_desenho(idx, p, restringir);
        } else {
            let mut e = self.estado.borrow_mut();
            e.selecao.soltar(p);
            e.gesto = None;
        }
        self.atualizar();
        self.mover_ponteiro(idx, p);
    }

    fn mover_ponteiro(&self, idx: usize, p: Ponto) {
        let nome = {
            let e = self.estado.borrow();
            if e.monitor == Some(idx) {
                cursor_do_ponteiro(
                    &e.selecao,
                    e.prancheta.ferramenta(),
                    e.prancheta.desenhando(),
                    p,
                )
            } else {
                "crosshair"
            }
        };
        if let Some(j) = self.janelas.borrow().get(idx) {
            j.cena.set_cursor_from_name(Some(nome));
        }
    }

    /// Botão direito: desfaz a seleção e deixa escolher outra.
    fn cancelar_selecao(self: &Rc<Self>) {
        self.cancelar_texto();
        self.fechar_painel_ia();
        {
            let mut e = self.estado.borrow_mut();
            e.prancheta.cancelar();
            e.selecao.limpar();
            e.monitor = None;
            e.gesto = None;
        }
        self.atualizar();
    }

    fn selecionar_tudo(&self, idx: usize) {
        {
            let mut e = self.estado.borrow_mut();
            e.monitor = Some(idx);
            let mut selecao = Selecao::nova(self.limite(idx));
            selecao.selecionar_tudo();
            e.selecao = selecao;
        }
        self.atualizar();
    }

    // ---- teclado --------------------------------------------------------------------------------

    pub(super) fn tecla(
        self: &Rc<Self>,
        idx: usize,
        tecla: gdk::Key,
        mods: gdk::ModifierType,
    ) -> bool {
        let ctrl = mods.contains(gdk::ModifierType::CONTROL_MASK);
        let shift = mods.contains(gdk::ModifierType::SHIFT_MASK);
        match tecla {
            gdk::Key::Escape => {
                // Esc desfaz uma coisa de cada vez: primeiro o texto aberto, depois o desenho em
                // andamento, depois o painel da IA e só então fecha a captura.
                if !self.cancelar_texto() && !self.cancelar_desenho() && !self.fechar_painel_ia() {
                    self.fechar();
                }
                true
            }
            gdk::Key::Return | gdk::Key::KP_Enter => {
                if self.texto_aberto() {
                    self.confirmar_texto();
                } else {
                    self.copiar();
                }
                true
            }
            gdk::Key::z | gdk::Key::Z if ctrl && shift => {
                self.refazer();
                true
            }
            gdk::Key::z | gdk::Key::Z if ctrl => {
                self.desfazer();
                true
            }
            gdk::Key::y | gdk::Key::Y if ctrl => {
                self.refazer();
                true
            }
            gdk::Key::plus | gdk::Key::equal | gdk::Key::KP_Add if !ctrl => {
                self.mudar_espessura(1.0)
            }
            gdk::Key::minus | gdk::Key::KP_Subtract if !ctrl => self.mudar_espessura(-1.0),
            gdk::Key::c | gdk::Key::C if ctrl => {
                self.copiar();
                true
            }
            gdk::Key::s | gdk::Key::S if ctrl && shift => {
                self.salvar_como();
                true
            }
            gdk::Key::s | gdk::Key::S if ctrl => {
                self.salvar();
                true
            }
            gdk::Key::a | gdk::Key::A if ctrl => {
                self.selecionar_tudo(idx);
                true
            }
            gdk::Key::Left | gdk::Key::Right | gdk::Key::Up | gdk::Key::Down => {
                let passo = if ctrl { 10.0 } else { 1.0 };
                let (dx, dy) = match tecla {
                    gdk::Key::Left => (-passo, 0.0),
                    gdk::Key::Right => (passo, 0.0),
                    gdk::Key::Up => (0.0, -passo),
                    _ => (0.0, passo),
                };
                {
                    let mut e = self.estado.borrow_mut();
                    if e.monitor != Some(idx) || e.selecao.retangulo().is_none() {
                        return false;
                    }
                    if shift {
                        e.selecao.redimensionar_por(dx, dy);
                    } else {
                        e.selecao.mover_por(dx, dy);
                    }
                }
                self.atualizar();
                true
            }
            // Uma letra sozinha escolhe a ferramenta (V, P, L, A, R, E, H, T, M, N).
            outra if !ctrl && !mods.contains(gdk::ModifierType::ALT_MASK) => outra
                .to_unicode()
                .and_then(Ferramenta::da_tecla)
                .is_some_and(|ferramenta| {
                    self.escolher_ferramenta(ferramenta);
                    true
                }),
            _ => false,
        }
    }

    // ---- o que a captura faz --------------------------------------------------------------------

    /// A área escolhida como imagem nova (com o que foi desenhado por cima, quando houver).
    pub(super) fn recorte(&self) -> Result<Option<cairo::ImageSurface>> {
        Ok(self.recorte_com_origem()?.map(|r| r.imagem))
    }

    /// Troca o `clippit-correct` por um falso (o QA visual conversa com um roteiro, não com o modelo).
    #[cfg(test)]
    pub(super) fn usar_correct(&self, correct: ClippitCorrect) {
        *self.correct.borrow_mut() = correct;
    }

    /// [`recorte`](Self::recorte) com o que as ações de IA precisam para devolver o resultado ao lugar certo
    /// da tela: o monitor, onde o recorte começa na imagem dele e a escala.
    pub(super) fn recorte_com_origem(&self) -> Result<Option<Recorte>> {
        let e = self.estado.borrow();
        let (Some(idx), Some(sel)) = (e.monitor, e.selecao.retangulo()) else {
            return Ok(None);
        };
        let janelas = self.janelas.borrow();
        let janela = janelas
            .get(idx)
            .ok_or_else(|| anyhow!("o monitor da seleção não existe mais"))?;
        let (sx, sy) = janela.quadro.escala();
        let area = geometria::para_pixels(
            &sel,
            sx,
            sy,
            janela.quadro.imagem.width().max(0) as u32,
            janela.quadro.imagem.height().max(0) as u32,
        )
        .ok_or_else(|| anyhow!("a área escolhida é pequena demais"))?;
        Ok(Some(Recorte {
            monitor: idx,
            area,
            escala: (sx, sy),
            imagem: janela.editor.recortar(area)?,
        }))
    }

    pub fn copiar(self: &Rc<Self>) {
        self.confirmar_texto();
        let superficie = match self.recorte() {
            Ok(Some(s)) => s,
            Ok(None) => return,
            Err(erro) => {
                self.aviso(
                    &t!("captura.erro_copiar", motivo = format!("{erro:#}")),
                    true,
                );
                return;
            }
        };
        match self.copiar_imagem(&superficie) {
            Ok(()) => {
                if self.config.fechar_ao_copiar {
                    self.fechar();
                } else {
                    self.aviso(&t!("captura.toast_copiado"), false);
                }
            }
            Err(erro) => {
                self.aviso(
                    &t!("captura.erro_copiar", motivo = format!("{erro:#}")),
                    true,
                );
            }
        }
    }

    fn copiar_imagem(&self, superficie: &cairo::ImageSurface) -> Result<()> {
        let png = png_bytes(superficie)?;
        if saida::copia_do_ambiente() == Copia::WlCopy {
            match saida::copiar_com_wl_copy(&png, saida::TIPO_PNG) {
                Ok(()) => return Ok(()),
                Err(erro) => {
                    eprintln!("clippit-captura: wl-copy falhou ({erro:#}); usando o GTK");
                }
            }
        }
        let textura = gdk::Texture::from_bytes(&glib::Bytes::from_owned(png))
            .context("ler a imagem para a área de transferência")?;
        let display = gdk::Display::default().ok_or_else(|| anyhow!("sem acesso à tela"))?;
        let clipboard = display.clipboard();
        clipboard.set_texture(&textura);
        *self.clipboard.borrow_mut() = Some(clipboard);
        Ok(())
    }

    pub fn salvar(self: &Rc<Self>) {
        self.confirmar_texto();
        let superficie = match self.recorte() {
            Ok(Some(s)) => s,
            Ok(None) => return,
            Err(erro) => {
                self.aviso(
                    &t!("captura.erro_salvar", motivo = format!("{erro:#}")),
                    true,
                );
                return;
            }
        };
        let pasta = self.config.pasta_efetiva();
        let formato = self.config.formato_valido();
        match saida::salvar(&superficie, &pasta, formato, &Local::now().naive_local()) {
            Ok(caminho) => {
                self.aviso(
                    &t!("captura.toast_salvo", caminho = encurtar(&caminho)),
                    false,
                );
                if self.config.fechar_ao_copiar {
                    self.fechar_depois(1100);
                }
            }
            Err(erro) => {
                self.aviso(
                    &t!("captura.erro_salvar", motivo = format!("{erro:#}")),
                    true,
                );
            }
        }
    }

    pub fn salvar_como(self: &Rc<Self>) {
        self.confirmar_texto();
        let superficie = match self.recorte() {
            Ok(Some(s)) => s,
            Ok(None) => return,
            Err(erro) => {
                self.aviso(
                    &t!("captura.erro_salvar", motivo = format!("{erro:#}")),
                    true,
                );
                return;
            }
        };
        let pasta = self.config.pasta_efetiva();
        let _ = std::fs::create_dir_all(&pasta);
        let nome =
            saida::nome_do_arquivo(&Local::now().naive_local(), self.config.formato_valido());
        let janela = self.janela_ativa();
        // Nativo: no Wayland usa o seletor de arquivos do portal (o do GNOME, do KDE...), com o visual do desktop.
        let dialogo = gtk::FileChooserNative::new(
            Some(&t!("captura.salvar_como_titulo")),
            janela.as_ref(),
            gtk::FileChooserAction::Save,
            None,
            None,
        );
        dialogo.set_modal(true);
        dialogo.set_current_name(&nome);
        let _ = dialogo.set_current_folder(Some(&gio::File::for_path(&pasta)));
        let sessao = self.clone();
        dialogo.connect_response(move |dialogo, resposta| {
            // Um diálogo nativo some se ninguém o segura: ficou na sessão até aqui.
            sessao.dialogo_salvar.borrow_mut().take();
            // Cancelar o diálogo não é erro: a captura continua aberta.
            if resposta != gtk::ResponseType::Accept {
                return;
            }
            let Some(caminho) = dialogo.file().and_then(|arquivo| arquivo.path()) else {
                return;
            };
            match saida::salvar_em(&superficie, &caminho) {
                Ok(()) => {
                    sessao.aviso(
                        &t!("captura.toast_salvo", caminho = encurtar(&caminho)),
                        false,
                    );
                    if sessao.config.fechar_ao_copiar {
                        sessao.fechar_depois(1100);
                    }
                }
                Err(erro) => sessao.aviso(
                    &t!("captura.erro_salvar", motivo = format!("{erro:#}")),
                    true,
                ),
            }
        });
        dialogo.show();
        *self.dialogo_salvar.borrow_mut() = Some(dialogo);
    }

    fn janela_ativa(&self) -> Option<gtk::ApplicationWindow> {
        let idx = self.estado.borrow().monitor.unwrap_or(0);
        self.janelas.borrow().get(idx).map(|j| j.janela.clone())
    }

    /// Mostra uma mensagem curta na parte de baixo do monitor ativo. Some sozinha: mais devagar quando é
    /// comprida (um erro tem de dar tempo de ser lido).
    pub(super) fn aviso(self: &Rc<Self>, texto: &str, erro: bool) {
        self.mostrar_aviso(texto, erro, Some(duracao_do_aviso(texto)));
    }

    /// Uma mensagem que fica até outra a substituir (o que está em andamento: "Lendo o texto…").
    pub(super) fn aviso_fixo(self: &Rc<Self>, texto: &str) {
        self.mostrar_aviso(texto, false, None);
    }

    fn mostrar_aviso(self: &Rc<Self>, texto: &str, erro: bool, duracao: Option<Duration>) {
        let (id, idx) = {
            let mut e = self.estado.borrow_mut();
            e.aviso += 1;
            (e.aviso, e.monitor.unwrap_or(0))
        };
        if let Some(j) = self.janelas.borrow().get(idx) {
            j.toast.set_label(texto);
            if erro {
                j.toast.add_css_class("erro");
            } else {
                j.toast.remove_css_class("erro");
            }
            j.toast.set_visible(true);
        }
        let Some(duracao) = duracao else { return };
        let fraca = Rc::downgrade(self);
        glib::timeout_add_local_once(duracao, move || {
            let Some(sessao) = fraca.upgrade() else {
                return;
            };
            if sessao.estado.borrow().aviso != id {
                return;
            }
            for j in sessao.janelas.borrow().iter() {
                j.toast.set_visible(false);
            }
        });
    }

    pub fn fechar_depois(self: &Rc<Self>, ms: u64) {
        let fraca = Rc::downgrade(self);
        glib::timeout_add_local_once(Duration::from_millis(ms), move || {
            if let Some(sessao) = fraca.upgrade() {
                sessao.fechar();
            }
        });
    }

    /// Fecha as janelas. Se a imagem foi copiada pela área de transferência do GTK e ela ainda é nossa,
    /// o programa fica vivo, sem janelas, até outro programa copiar algo: sem isso a imagem some junto.
    pub fn fechar(self: &Rc<Self>) {
        {
            let mut e = self.estado.borrow_mut();
            if e.encerrada {
                return;
            }
            e.encerrada = true;
        }
        let janelas = self.janelas.take();
        for j in &janelas {
            // Sem foco antes de destruir: o campo do painel de IA recebe o "saiu do foco" que o GTK espera
            // (senão ele reclama no terminal).
            GtkWindowExt::set_focus(&j.janela, gtk::Widget::NONE);
            j.janela.destroy();
        }
        drop(janelas);
        if let Some(display) = gdk::Display::default() {
            gtk::style_context_remove_provider_for_display(&display, &self.estilo_texto);
        }
        let clipboard = self.clipboard.borrow().clone();
        if let Some(clipboard) = clipboard.filter(|c| c.is_local()) {
            *self.retencao.borrow_mut() = Some(self.app.hold());
            let app = self.app.clone();
            clipboard.connect_changed(move |c| {
                if !c.is_local() {
                    app.quit();
                }
            });
        }
    }

    // ---- aparência ------------------------------------------------------------------------------

    /// Leva o estado para os widgets: seleção, etiqueta, barra e dica de cada monitor.
    pub(super) fn atualizar(&self) {
        let Ok(e) = self.estado.try_borrow() else {
            return;
        };
        let janelas = self.janelas.borrow();
        let ha_selecao = e.monitor.is_some() && e.selecao.retangulo().is_some();
        let (ferramenta, estilo) = (e.prancheta.ferramenta(), e.prancheta.estilo());
        let ia_ocupada = e.ia.trabalho.is_some();
        for (i, j) in janelas.iter().enumerate() {
            let selecao = if e.monitor == Some(i) {
                e.selecao.retangulo()
            } else {
                None
            };
            j.cena.definir_visao(Visao {
                selecao,
                alcas: selecao.is_some(),
            });
            j.dica.set_visible(!ha_selecao && e.gesto.is_none());
            j.cena
                .definir_previa(selecao.and_then(|_| e.prancheta.previa()));
            j.ferramentas.sincronizar(
                ferramenta,
                estilo,
                j.editor.pode_desfazer(),
                j.editor.pode_refazer(),
            );
            j.texto
                .raiz
                .set_visible(e.texto.as_ref().is_some_and(|t| t.monitor == i));
            for botao in [
                &j.barra.ler_texto,
                &j.barra.esconder,
                &j.barra.perguntar,
                &j.barra.traduzir,
            ] {
                botao.set_sensitive(!ia_ocupada);
            }
            j.painel
                .raiz
                .set_visible(selecao.is_some() && e.ia.painel == Some(i));
            match selecao {
                Some(sel) => {
                    let (sx, sy) = j.quadro.escala();
                    j.etiqueta.set_label(&format!(
                        "{} × {}",
                        (sel.largura * sx).round() as i64,
                        (sel.altura * sy).round() as i64
                    ));
                    j.etiqueta.set_visible(true);
                    j.barra.raiz.set_visible(e.gesto.is_none());
                    j.ferramentas.raiz.set_visible(e.gesto.is_none());
                }
                None => {
                    j.etiqueta.set_visible(false);
                    j.barra.raiz.set_visible(false);
                    j.ferramentas.raiz.set_visible(false);
                }
            }
            j.overlay.queue_allocate();
        }
    }

    /// Onde o overlay deve pôr cada filho desta janela (`get-child-position`): a caixa de texto no clique,
    /// a etiqueta e as duas barras em volta da seleção.
    fn posicao_do_filho(&self, idx: usize, filho: &gtk::Widget) -> Option<gdk::Rectangle> {
        let janelas = self.janelas.try_borrow().ok()?;
        let j = janelas.get(idx)?;
        let e = self.estado.try_borrow().ok()?;
        if e.monitor != Some(idx) {
            return None;
        }
        let em_pixels = |r: Retangulo| {
            Some(gdk::Rectangle::new(
                r.x.round() as i32,
                r.y.round() as i32,
                r.largura.ceil() as i32,
                r.altura.ceil() as i32,
            ))
        };
        if filho == j.texto.raiz.upcast_ref::<gtk::Widget>() {
            let texto = e.texto.as_ref().filter(|t| t.monitor == idx)?;
            let (largura, altura) = tamanho_preferido(&j.texto.raiz);
            // A caixa cresce com o texto, mas não passa da borda da janela.
            let espaco = (j.quadro.geometria.largura - texto.pos.x).max(1.0);
            return em_pixels(Retangulo::novo(
                texto.pos.x,
                texto.pos.y,
                largura.min(espaco),
                altura,
            ));
        }
        let eh_etiqueta = filho == j.etiqueta.upcast_ref::<gtk::Widget>();
        let eh_barra = filho == j.barra.raiz.upcast_ref::<gtk::Widget>();
        let eh_ferramentas = filho == j.ferramentas.raiz.upcast_ref::<gtk::Widget>();
        let eh_painel = filho == j.painel.raiz.upcast_ref::<gtk::Widget>();
        if !eh_etiqueta && !eh_barra && !eh_ferramentas && !eh_painel {
            return None;
        }
        let sel = e.selecao.retangulo()?;
        let limite = Retangulo::novo(
            0.0,
            0.0,
            j.quadro.geometria.largura,
            j.quadro.geometria.altura,
        );
        let d = geometria::dispor(
            &sel,
            tamanho_preferido(&j.etiqueta),
            tamanho_preferido(&j.barra.raiz),
            Some(tamanho_preferido(&j.ferramentas.raiz)),
            &limite,
        );
        if eh_painel {
            if e.ia.painel != Some(idx) {
                return None;
            }
            // A largura é fixa; a altura depende do texto da resposta.
            let largura = f64::from(j.painel.raiz.width_request()).max(1.0);
            let (_, altura, _, _) = j
                .painel
                .raiz
                .measure(gtk::Orientation::Vertical, largura.round() as i32);
            let ocupados: Vec<Retangulo> = [Some(d.acoes), d.ferramentas, Some(d.etiqueta)]
                .into_iter()
                .flatten()
                .collect();
            return em_pixels(geometria::posicionar_painel(
                &sel,
                (largura, f64::from(altura)),
                &ocupados,
                &limite,
            ));
        }
        if eh_etiqueta {
            em_pixels(d.etiqueta)
        } else if eh_barra {
            em_pixels(d.acoes)
        } else {
            em_pixels(d.ferramentas?)
        }
    }
}

/// Monta a janela de um monitor e liga o mouse e o teclado à sessão.
fn construir_janela(
    fraca: &Weak<Sessao>,
    idx: usize,
    app: &gtk::Application,
    entrada: Entrada,
    textura: gdk::Texture,
    modo: Modo,
    ia_acoes: bool,
) -> JanelaMonitor {
    let quadro = entrada.quadro;
    let editor = Editor::novo(quadro.imagem.clone(), quadro.escala());
    let cena = Cena::novo(textura.clone());
    let overlay = gtk::Overlay::new();
    overlay.set_child(Some(&cena));

    let dica = gtk::Label::builder()
        .label(t!("captura.dica").into_owned())
        .css_classes(["captura-dica"])
        .halign(gtk::Align::Center)
        .valign(gtk::Align::Start)
        .margin_top(48)
        .can_target(false)
        .build();
    let etiqueta = gtk::Label::builder()
        .css_classes(["captura-etiqueta"])
        .halign(gtk::Align::Start)
        .valign(gtk::Align::Start)
        .visible(false)
        .can_target(false)
        .build();
    let toast = gtk::Label::builder()
        .css_classes(["captura-toast"])
        .halign(gtk::Align::Center)
        .valign(gtk::Align::End)
        .margin_bottom(56)
        .visible(false)
        .can_target(false)
        .wrap(true)
        .max_width_chars(80)
        .build();
    let barra = barras::barra_acoes(ia_acoes);
    barra.raiz.set_halign(gtk::Align::Start);
    barra.raiz.set_valign(gtk::Align::Start);
    let ferramentas = ferramentas::barra_ferramentas();
    ferramentas.raiz.set_halign(gtk::Align::Start);
    ferramentas.raiz.set_valign(gtk::Align::Start);
    let texto = barras::caixa_de_texto();
    texto.raiz.set_halign(gtk::Align::Start);
    texto.raiz.set_valign(gtk::Align::Start);
    let painel = PainelIa::novo((quadro.geometria.largura, quadro.geometria.altura));
    overlay.add_overlay(&dica);
    overlay.add_overlay(&etiqueta);
    overlay.add_overlay(&barra.raiz);
    overlay.add_overlay(&ferramentas.raiz);
    overlay.add_overlay(&texto.raiz);
    overlay.add_overlay(&painel.raiz);
    overlay.add_overlay(&toast);

    let janela = gtk::ApplicationWindow::builder()
        .application(app)
        .title(t!("captura.titulo_janela").into_owned())
        .decorated(false)
        .child(&overlay)
        .build();
    janela.add_css_class("captura");
    match (modo, entrada.monitor.as_ref()) {
        (Modo::TelaCheia, Some(monitor)) => janela.fullscreen_on_monitor(monitor),
        (Modo::TelaCheia, None) => janela.fullscreen(),
        (Modo::Janela, _) => {
            janela.set_default_size(
                quadro.geometria.largura.round() as i32,
                quadro.geometria.altura.round() as i32,
            );
            janela.set_resizable(false);
        }
    }

    // Botões da barra.
    barra.copiar.connect_clicked({
        let fraca = fraca.clone();
        move |_| {
            if let Some(s) = fraca.upgrade() {
                s.copiar();
            }
        }
    });
    barra.salvar.connect_clicked({
        let fraca = fraca.clone();
        move |_| {
            if let Some(s) = fraca.upgrade() {
                s.salvar();
            }
        }
    });
    barra.fechar.connect_clicked({
        let fraca = fraca.clone();
        move |_| {
            if let Some(s) = fraca.upgrade() {
                s.fechar();
            }
        }
    });
    barra.ler_texto.connect_clicked({
        let fraca = fraca.clone();
        move |_| {
            if let Some(s) = fraca.upgrade() {
                s.ler_texto();
            }
        }
    });
    barra.esconder.connect_clicked({
        let fraca = fraca.clone();
        move |_| {
            if let Some(s) = fraca.upgrade() {
                s.esconder_dados();
            }
        }
    });
    barra.perguntar.connect_clicked({
        let fraca = fraca.clone();
        move |_| {
            if let Some(s) = fraca.upgrade() {
                // O mesmo botão abre e fecha o painel.
                if !s.fechar_painel_ia() {
                    s.abrir_painel_ia(None);
                }
            }
        }
    });
    barra.traduzir.connect_clicked({
        let fraca = fraca.clone();
        move |_| {
            if let Some(s) = fraca.upgrade() {
                s.abrir_painel_ia(Some(Pedido::do_atalho(Atalho::Traduzir)));
            }
        }
    });

    ligar_ferramentas(fraca, &ferramentas);
    ligar_texto(fraca, &texto);
    ligar_painel(fraca, idx, &painel);

    // Mouse: arrastar com o botão esquerdo escolhe, move e redimensiona a área (ou desenha, com uma
    // ferramenta de desenho); o direito desfaz a seleção.
    let arrasto = gtk::GestureDrag::builder().button(1).build();
    arrasto.connect_drag_begin({
        let fraca = fraca.clone();
        move |_, x, y| {
            if let Some(s) = fraca.upgrade() {
                s.pressionar(idx, Ponto::novo(x, y));
            }
        }
    });
    arrasto.connect_drag_update({
        let fraca = fraca.clone();
        move |gesto, dx, dy| {
            if let (Some(s), Some((x0, y0))) = (fraca.upgrade(), gesto.start_point()) {
                s.arrastar(Ponto::novo(x0 + dx, y0 + dy), com_shift(gesto));
            }
        }
    });
    arrasto.connect_drag_end({
        let fraca = fraca.clone();
        move |gesto, dx, dy| {
            if let (Some(s), Some((x0, y0))) = (fraca.upgrade(), gesto.start_point()) {
                s.soltar(idx, Ponto::novo(x0 + dx, y0 + dy), com_shift(gesto));
            }
        }
    });
    cena.add_controller(arrasto);

    let direito = gtk::GestureClick::builder().button(3).build();
    direito.connect_pressed({
        let fraca = fraca.clone();
        move |_, _, _, _| {
            if let Some(s) = fraca.upgrade() {
                s.cancelar_selecao();
            }
        }
    });
    cena.add_controller(direito);

    let movimento = gtk::EventControllerMotion::new();
    movimento.connect_motion({
        let fraca = fraca.clone();
        move |_, x, y| {
            if let Some(s) = fraca.upgrade() {
                s.mover_ponteiro(idx, Ponto::novo(x, y));
            }
        }
    });
    cena.add_controller(movimento);
    cena.set_cursor_from_name(Some("crosshair"));

    // Roda do mouse: espessura do traço (com uma ferramenta de desenho).
    let rolagem = gtk::EventControllerScroll::new(gtk::EventControllerScrollFlags::VERTICAL);
    rolagem.connect_scroll({
        let fraca = fraca.clone();
        move |_, _, dy| {
            let passo = if dy < 0.0 { 1.0 } else { -1.0 };
            match fraca.upgrade() {
                Some(s) if s.mudar_espessura(passo) => Propagation::Stop,
                _ => Propagation::Proceed,
            }
        }
    });
    cena.add_controller(rolagem);

    let teclas = gtk::EventControllerKey::new();
    teclas.connect_key_pressed({
        let fraca = fraca.clone();
        move |_, tecla, _, mods| match fraca.upgrade() {
            Some(s) if s.tecla(idx, tecla, mods) => Propagation::Stop,
            _ => Propagation::Proceed,
        }
    });
    janela.add_controller(teclas);

    overlay.connect_get_child_position({
        let fraca = fraca.clone();
        move |_, filho| fraca.upgrade()?.posicao_do_filho(idx, filho)
    });

    JanelaMonitor {
        janela,
        overlay,
        cena,
        etiqueta,
        dica,
        toast,
        barra,
        ferramentas,
        texto,
        painel,
        editor,
        textura_original: textura,
        quadro,
    }
}

/// Com a depuração ligada, marca na linha do tempo quando a janela `idx` termina de desenhar o primeiro quadro.
fn marcar_primeiro_quadro(janela: &gtk::ApplicationWindow, idx: usize) {
    if !tempo::depurando() {
        return;
    }
    let Some(relogio) = janela.frame_clock() else {
        return;
    };
    let marcado = Cell::new(false);
    relogio.connect_after_paint(move |_| {
        if !marcado.replace(true) {
            tempo::marcar(&format!("janela {idx}: primeiro quadro desenhado"));
        }
    });
}

/// O Shift está apertado neste gesto?
fn com_shift(gesto: &gtk::GestureDrag) -> bool {
    gesto
        .current_event_state()
        .contains(gdk::ModifierType::SHIFT_MASK)
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn encurtar_troca_a_pasta_pessoal_por_til() {
        let casa = dirs::home_dir().unwrap_or_else(|| PathBuf::from("/home/teste"));
        assert_eq!(
            encurtar(&casa.join("Pictures/Clippit/a.png")),
            "~/Pictures/Clippit/a.png"
        );
        assert_eq!(encurtar(Path::new("/tmp/x.png")), "/tmp/x.png");
    }
}

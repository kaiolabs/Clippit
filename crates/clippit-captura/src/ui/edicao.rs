//! A parte da sessão que desenha: escolher ferramenta, cor e espessura, os gestos do mouse com uma
//! ferramenta, a caixa de texto e o desfazer. O estado vive em `Estado` (ferramenta, gesto, texto aberto)
//! e em cada `Editor` (a lista de anotações de um monitor); aqui só se mexe neles e se avisa a tela.

use super::barras::CaixaDeTexto;
use super::ferramentas::BarraFerramentas;
use super::sessao::{textura_de, Sessao};
use crate::anotacao::desenho::medir_texto;
use crate::anotacao::{Anotacao, Cor, Editor, Estilo, Ferramenta, Resultado};
use crate::geometria::{alca_em, Ponto, Retangulo, Selecao, RAIO_ALCA};
use anyhow::{anyhow, Context, Result};
use gtk::gdk;
use gtk::glib::Propagation;
use gtk::prelude::*;
use rust_i18n::t;
use std::path::Path;
use std::rc::{Rc, Weak};

/// Uma caixa de texto aberta, esperando a pessoa digitar.
#[derive(Debug, Clone)]
pub struct EdicaoDeTexto {
    pub monitor: usize,
    /// Canto de cima à esquerda do texto, em pixels lógicos do monitor.
    pub pos: Ponto,
    pub estilo: Estilo,
}

/// Largura mínima (px) que a caixa de texto aberta precisa ter dentro da janela.
const LARGURA_MINIMA_DA_CAIXA: f64 = 160.0;

/// Largura mínima (px) do campo de digitação, para o cursor e a borda aparecerem com o campo vazio.
const LARGURA_MINIMA_DO_CAMPO: f64 = 56.0;

/// Folga (px) à direita do que foi digitado, onde o cursor fica no fim da linha.
const FOLGA_DO_CURSOR: f64 = 4.0;

/// Dá ao campo o tamanho que o texto terá depois de pronto. O GTK não dimensiona um `TextView` pelo
/// conteúdo fora de uma área rolável; medir com o mesmo desenho da anotação também faz o campo mostrar o
/// que vai sair na imagem.
pub fn ajustar_campo(vista: &gtk::TextView, tamanho_do_texto: f64) {
    let buffer = vista.buffer();
    let (inicio, fim) = buffer.bounds();
    let digitado = buffer.text(&inicio, &fim, false);
    let (largura, altura) = medir_texto(&digitado, tamanho_do_texto);
    vista.set_size_request(
        (largura + FOLGA_DO_CURSOR)
            .max(LARGURA_MINIMA_DO_CAMPO)
            .ceil() as i32,
        altura.ceil() as i32,
    );
}

/// O cursor do mouse em `p`: com uma ferramenta de desenho, dentro da seleção, ele é de desenhar; fora
/// dela (e nas alças) continua valendo o da seleção.
pub fn cursor_do_ponteiro(
    selecao: &Selecao,
    ferramenta: Ferramenta,
    desenhando: bool,
    p: Ponto,
) -> &'static str {
    if desenhando {
        return "crosshair";
    }
    if let Some(sel) = selecao.retangulo() {
        if ferramenta.desenha() && sel.contem(p) && alca_em(&sel, p, RAIO_ALCA).is_none() {
            return if ferramenta == Ferramenta::Texto {
                "text"
            } else {
                "crosshair"
            };
        }
    }
    selecao.cursor(p)
}

/// Onde pôr a caixa de texto: no clique, mas recuando o que for preciso para ela caber na janela.
pub fn posicao_da_caixa(clique: Ponto, janela: &Retangulo, tamanho_do_texto: f64) -> Ponto {
    let x_maximo = (janela.largura - LARGURA_MINIMA_DA_CAIXA).max(0.0);
    let y_maximo = (janela.altura - tamanho_do_texto * 1.6).max(0.0);
    Ponto::novo(clique.x.clamp(0.0, x_maximo), clique.y.clamp(0.0, y_maximo))
}

/// Liga os botões da barra de ferramentas à sessão. Enquanto a barra espelha o estado nos widgets
/// (`sincronizando`), o que eles avisam não vira comando de novo.
pub fn ligar_ferramentas(fraca: &Weak<Sessao>, barra: &BarraFerramentas) {
    for (ferramenta, botao) in &barra.ferramentas {
        let (fraca, ferramenta, quieto) = (fraca.clone(), *ferramenta, barra.sincronizando.clone());
        botao.connect_toggled(move |botao| {
            if quieto.get() || !botao.is_active() {
                return;
            }
            if let Some(s) = fraca.upgrade() {
                s.escolher_ferramenta(ferramenta);
            }
        });
    }
    for (cor, botao, _) in &barra.cores {
        let (fraca, cor) = (fraca.clone(), *cor);
        botao.connect_clicked(move |_| {
            if let Some(s) = fraca.upgrade() {
                s.escolher_cor(cor);
            }
        });
    }
    barra.espessura.connect_value_changed({
        let (fraca, quieto) = (fraca.clone(), barra.sincronizando.clone());
        move |escala| {
            if quieto.get() {
                return;
            }
            if let Some(s) = fraca.upgrade() {
                s.escolher_espessura(escala.value());
            }
        }
    });
    barra.preenchido.connect_toggled({
        let (fraca, quieto) = (fraca.clone(), barra.sincronizando.clone());
        move |marca| {
            if quieto.get() {
                return;
            }
            if let Some(s) = fraca.upgrade() {
                s.escolher_preenchido(marca.is_active());
            }
        }
    });
    barra.desfazer.connect_clicked({
        let fraca = fraca.clone();
        move |_| {
            if let Some(s) = fraca.upgrade() {
                s.desfazer();
            }
        }
    });
    barra.refazer.connect_clicked({
        let fraca = fraca.clone();
        move |_| {
            if let Some(s) = fraca.upgrade() {
                s.refazer();
            }
        }
    });
}

/// Liga a caixa de texto: o botão que confirma e as duas teclas que só ela entende (Esc descarta,
/// Ctrl+Enter confirma). Enter sozinho é quebra de linha e o resto é digitar.
pub fn ligar_texto(fraca: &Weak<Sessao>, texto: &CaixaDeTexto) {
    texto.confirmar.connect_clicked({
        let fraca = fraca.clone();
        move |_| {
            if let Some(s) = fraca.upgrade() {
                s.confirmar_texto();
            }
        }
    });
    // O campo acompanha o que se digita.
    texto.vista.buffer().connect_changed({
        let (fraca, vista) = (fraca.clone(), texto.vista.downgrade());
        move |_| {
            let (Some(s), Some(vista)) = (fraca.upgrade(), vista.upgrade()) else {
                return;
            };
            let tamanho = s
                .estado
                .try_borrow()
                .ok()
                .and_then(|e| e.texto.as_ref().map(|t| t.estilo.tamanho_do_texto()));
            if let Some(tamanho) = tamanho {
                ajustar_campo(&vista, tamanho);
            }
        }
    });
    // Na fase de captura, para valer antes de o campo tratar a tecla.
    let teclas = gtk::EventControllerKey::new();
    teclas.set_propagation_phase(gtk::PropagationPhase::Capture);
    teclas.connect_key_pressed({
        let fraca = fraca.clone();
        move |_, tecla, _, mods| {
            let Some(s) = fraca.upgrade() else {
                return Propagation::Proceed;
            };
            match tecla {
                gdk::Key::Escape => {
                    s.cancelar_texto();
                    Propagation::Stop
                }
                gdk::Key::Return | gdk::Key::KP_Enter
                    if mods.contains(gdk::ModifierType::CONTROL_MASK) =>
                {
                    s.confirmar_texto();
                    Propagation::Stop
                }
                _ => Propagation::Proceed,
            }
        }
    });
    texto.vista.add_controller(teclas);
}

impl Sessao {
    // ---- ferramentas, cor e espessura -----------------------------------------------------------

    pub(super) fn escolher_ferramenta(self: &Rc<Self>, ferramenta: Ferramenta) {
        self.confirmar_texto();
        self.estado
            .borrow_mut()
            .prancheta
            .definir_ferramenta(ferramenta);
        self.atualizar();
    }

    pub(super) fn escolher_cor(self: &Rc<Self>, cor: Cor) {
        self.estado.borrow_mut().prancheta.definir_cor(cor);
        self.estilo_mudou();
    }

    pub(super) fn escolher_espessura(self: &Rc<Self>, valor: f64) {
        self.estado.borrow_mut().prancheta.definir_espessura(valor);
        self.estilo_mudou();
    }

    pub(super) fn escolher_preenchido(self: &Rc<Self>, preenchido: bool) {
        self.estado
            .borrow_mut()
            .prancheta
            .definir_preenchido(preenchido);
        self.estilo_mudou();
    }

    /// Roda do mouse e teclas + e -: sobe ou desce a espessura. `false` se a ferramenta não usa espessura.
    pub(super) fn mudar_espessura(self: &Rc<Self>, passos: f64) -> bool {
        let valor = {
            let mut e = self.estado.borrow_mut();
            if !e.prancheta.ferramenta().desenha() {
                return false;
            }
            e.prancheta.mudar_espessura(passos)
        };
        self.estilo_mudou();
        self.aviso(
            &t!("captura.aviso_espessura", valor = valor.round() as i64),
            false,
        );
        true
    }

    /// A cor ou a espessura mudou: se há texto sendo digitado, ele acompanha.
    fn estilo_mudou(self: &Rc<Self>) {
        let estilo = self.estado.borrow().prancheta.estilo();
        {
            let mut e = self.estado.borrow_mut();
            if let Some(texto) = e.texto.as_mut() {
                texto.estilo = estilo;
                self.aplicar_estilo_do_texto(estilo);
            }
        }
        self.atualizar();
    }

    /// Cor e tamanho da letra do campo de texto aberto (vale para a próxima pintura do campo).
    pub(super) fn aplicar_estilo_do_texto(&self, estilo: Estilo) {
        let cor = estilo.cor.hex();
        let tamanho = estilo.tamanho_do_texto();
        self.estilo_texto.load_from_data(&format!(
            "textview.captura-texto {{ color: {cor}; caret-color: {cor}; font-size: {tamanho}px; }}"
        ));
        for janela in self.janelas.borrow().iter() {
            ajustar_campo(&janela.texto.vista, tamanho);
        }
    }

    // ---- gestos do mouse ------------------------------------------------------------------------

    /// O botão foi apertado em `p` com uma ferramenta de desenho, dentro da seleção e fora das alças?
    /// Se sim, o gesto é do desenho e a seleção não se mexe.
    pub(super) fn comecar_desenho(self: &Rc<Self>, idx: usize, p: Ponto) -> bool {
        let sel = {
            let e = self.estado.borrow();
            if e.monitor != Some(idx) || !e.prancheta.ferramenta().desenha() {
                return false;
            }
            e.selecao.retangulo()
        };
        let Some(sel) = sel else { return false };
        if !sel.contem(p) || alca_em(&sel, p, RAIO_ALCA).is_some() {
            return false;
        }
        self.estado.borrow_mut().prancheta.comecar(p, sel)
    }

    /// O botão foi solto: o gesto vira desenho, bolinha numerada ou caixa de texto.
    pub(super) fn terminar_desenho(self: &Rc<Self>, idx: usize, p: Ponto, restringir: bool) {
        let resultado = self.estado.borrow_mut().prancheta.terminar(p, restringir);
        match resultado {
            Resultado::Nada => {}
            Resultado::Desenho(anotacao) => self.adicionar(idx, anotacao),
            Resultado::Passo(pos) => self.adicionar_passo(idx, pos),
            Resultado::Texto(pos) => self.iniciar_texto(idx, pos),
        }
    }

    fn adicionar_passo(self: &Rc<Self>, idx: usize, centro: Ponto) {
        let estilo = self.estado.borrow().prancheta.estilo();
        let numero = self
            .janelas
            .borrow()
            .get(idx)
            .map_or(1, |j| j.editor.proximo_passo());
        self.adicionar(
            idx,
            Anotacao::Passo {
                centro,
                numero,
                cor: estilo.cor,
                diametro: estilo.diametro_do_passo(),
            },
        );
    }

    // ---- lista de anotações ---------------------------------------------------------------------

    /// Põe a anotação na imagem do monitor `idx` e mostra o resultado.
    pub(super) fn adicionar(self: &Rc<Self>, idx: usize, anotacao: Anotacao) {
        let resultado = self
            .janelas
            .borrow_mut()
            .get_mut(idx)
            .map(|j| j.editor.adicionar(anotacao));
        self.depois_de_mexer(idx, resultado.unwrap_or(Ok(())));
    }

    /// Mostra a imagem nova (ou o erro) e atualiza barras e botões.
    fn depois_de_mexer(self: &Rc<Self>, idx: usize, resultado: Result<()>) {
        let resultado = resultado.and_then(|()| self.atualizar_imagem(idx));
        if let Err(erro) = resultado {
            self.aviso(
                &t!("captura.erro_anotar", motivo = format!("{erro:#}")),
                true,
            );
        }
        self.atualizar();
    }

    /// Leva a imagem (com as anotações) do editor para a tela. Sem anotações é a textura original, que
    /// já existe e não precisa ser refeita.
    fn atualizar_imagem(&self, idx: usize) -> Result<()> {
        let mut janelas = self.janelas.borrow_mut();
        let Some(janela) = janelas.get_mut(idx) else {
            return Ok(());
        };
        let textura = if janela.editor.vazio() {
            janela.textura_original.clone()
        } else {
            textura_de(janela.editor.imagem_mut())?
        };
        janela.cena.definir_textura(textura);
        Ok(())
    }

    pub(super) fn desfazer(self: &Rc<Self>) {
        // Com um texto sendo digitado, desfazer descarta o texto, não a anotação anterior.
        if self.cancelar_texto() {
            return;
        }
        self.mexer_no_historico(Editor::desfazer);
    }

    pub(super) fn refazer(self: &Rc<Self>) {
        if self.texto_aberto() {
            return;
        }
        self.mexer_no_historico(Editor::refazer);
    }

    fn mexer_no_historico(self: &Rc<Self>, acao: fn(&mut Editor) -> Result<bool>) {
        let Some(idx) = self.estado.borrow().monitor else {
            return;
        };
        let resultado = self
            .janelas
            .borrow_mut()
            .get_mut(idx)
            .map(|j| acao(&mut j.editor));
        match resultado {
            Some(Ok(true)) => self.depois_de_mexer(idx, Ok(())),
            Some(Ok(false)) | None => {}
            Some(Err(erro)) => self.depois_de_mexer(idx, Err(erro)),
        }
    }

    /// Lê as anotações de um arquivo JSON e as põe na primeira janela (`--anotacoes`: testes e QA).
    pub fn carregar_anotacoes(self: &Rc<Self>, caminho: &Path) -> Result<()> {
        let texto = std::fs::read_to_string(caminho)
            .with_context(|| format!("ler {}", caminho.display()))?;
        let lista: Vec<Anotacao> = serde_json::from_str(&texto)
            .with_context(|| format!("{} não tem anotações válidas", caminho.display()))?;
        {
            let mut janelas = self.janelas.borrow_mut();
            let janela = janelas
                .first_mut()
                .ok_or_else(|| anyhow!("não há janela para receber as anotações"))?;
            janela.editor.definir(lista)?;
        }
        self.atualizar_imagem(0)?;
        self.atualizar();
        Ok(())
    }

    // ---- texto ----------------------------------------------------------------------------------

    pub(super) fn texto_aberto(&self) -> bool {
        self.estado.borrow().texto.is_some()
    }

    /// Abre a caixa de texto no clique e põe o foco do teclado nela.
    pub(super) fn iniciar_texto(self: &Rc<Self>, idx: usize, clique: Ponto) {
        self.confirmar_texto();
        let estilo = self.estado.borrow().prancheta.estilo();
        let pos = posicao_da_caixa(clique, &self.limite(idx), estilo.tamanho_do_texto());
        self.estado.borrow_mut().texto = Some(EdicaoDeTexto {
            monitor: idx,
            pos,
            estilo,
        });
        self.aplicar_estilo_do_texto(estilo);
        self.atualizar();
        if let Some(j) = self.janelas.borrow().get(idx) {
            j.texto.vista.buffer().set_text("");
            j.texto.vista.grab_focus();
        }
    }

    /// Fecha a caixa de texto guardando o que foi digitado como anotação (nada, se estiver vazio).
    pub(super) fn confirmar_texto(self: &Rc<Self>) {
        let Some(edicao) = self.estado.borrow_mut().texto.take() else {
            return;
        };
        let digitado = self.janelas.borrow().get(edicao.monitor).map(|j| {
            let buffer = j.texto.vista.buffer();
            let (inicio, fim) = buffer.bounds();
            buffer.text(&inicio, &fim, false).to_string()
        });
        self.atualizar();
        let Some(digitado) = digitado else { return };
        let texto = digitado.trim_end().to_string();
        if texto.trim().is_empty() {
            return;
        }
        self.adicionar(
            edicao.monitor,
            Anotacao::Texto {
                pos: edicao.pos,
                texto,
                cor: edicao.estilo.cor,
                tamanho: edicao.estilo.tamanho_do_texto(),
            },
        );
    }

    /// Descarta o desenho que está sendo feito (botão ainda apertado). `false` se não havia.
    pub(super) fn cancelar_desenho(self: &Rc<Self>) -> bool {
        let desenhando = self.estado.borrow().prancheta.desenhando();
        if desenhando {
            self.estado.borrow_mut().prancheta.cancelar();
            self.atualizar();
        }
        desenhando
    }

    /// Fecha a caixa de texto sem guardar nada. `false` se não havia caixa aberta.
    pub(super) fn cancelar_texto(self: &Rc<Self>) -> bool {
        let tinha = self.estado.borrow_mut().texto.take().is_some();
        if tinha {
            self.atualizar();
        }
        tinha
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn tela() -> Retangulo {
        Retangulo::novo(0.0, 0.0, 1000.0, 600.0)
    }

    fn selecao() -> Selecao {
        let mut s = Selecao::nova(tela());
        s.definir(Retangulo::novo(100.0, 100.0, 400.0, 300.0));
        s
    }

    #[test]
    fn cursor_de_desenho_so_dentro_da_selecao_e_fora_das_alcas() {
        let s = selecao();
        let p = |x, y| Ponto::novo(x, y);
        assert_eq!(
            cursor_do_ponteiro(&s, Ferramenta::Lapis, false, p(300.0, 250.0)),
            "crosshair"
        );
        assert_eq!(
            cursor_do_ponteiro(&s, Ferramenta::Texto, false, p(300.0, 250.0)),
            "text"
        );
        // Sem ferramenta de desenho, dentro da seleção, é o de mover.
        assert_eq!(
            cursor_do_ponteiro(&s, Ferramenta::Selecionar, false, p(300.0, 250.0)),
            "move"
        );
        // Na alça, o cursor é o de redimensionar mesmo com a caneta na mão.
        let alca = cursor_do_ponteiro(&s, Ferramenta::Lapis, false, p(100.0, 100.0));
        assert_ne!(alca, "crosshair");
        assert_ne!(alca, "move");
        // Fora da seleção, escolher outra área.
        assert_eq!(
            cursor_do_ponteiro(&s, Ferramenta::Seta, false, p(700.0, 500.0)),
            "crosshair"
        );
        // No meio de um desenho o cursor não muda.
        assert_eq!(
            cursor_do_ponteiro(&s, Ferramenta::Texto, true, p(100.0, 100.0)),
            "crosshair"
        );
    }

    #[test]
    fn caixa_de_texto_recua_para_caber_na_janela() {
        let janela = tela();
        let tamanho = 22.0;
        let p = Ponto::novo;
        assert_eq!(
            posicao_da_caixa(p(300.0, 200.0), &janela, tamanho),
            p(300.0, 200.0)
        );
        let perto_da_direita = posicao_da_caixa(p(990.0, 200.0), &janela, tamanho);
        assert_eq!(perto_da_direita.x, 1000.0 - LARGURA_MINIMA_DA_CAIXA);
        let perto_de_baixo = posicao_da_caixa(p(300.0, 599.0), &janela, tamanho);
        assert!((perto_de_baixo.y - (600.0 - tamanho * 1.6)).abs() < 1e-9);
        // Janela menor que a caixa: fica no canto, sem valores negativos.
        let minuscula = Retangulo::novo(0.0, 0.0, 100.0, 20.0);
        assert_eq!(
            posicao_da_caixa(p(50.0, 10.0), &minuscula, tamanho),
            p(0.0, 0.0)
        );
    }
}

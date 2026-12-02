//! O que está escolhido na barra de ferramentas (ferramenta, cor, espessura) e o gesto em andamento.
//! Sem GTK: a sessão só repassa o mouse e o teclado para cá e desenha o que voltar.

use super::cor::Cor;
use super::modelo::{cor_padrao_do_marcador, Anotacao, Estilo, Ferramenta, Rascunho};
use crate::geometria::{Ponto, Retangulo};

/// O que um gesto do mouse produziu ao ser solto.
#[derive(Debug, Clone, PartialEq)]
pub enum Resultado {
    /// Foi só um clique solto, sem nada para desenhar.
    Nada,
    /// Um desenho pronto para ir para a lista.
    Desenho(Anotacao),
    /// Clique com a ferramenta de texto: abrir a caixa de texto neste ponto.
    Texto(Ponto),
    /// Clique com a ferramenta de passos: pôr a próxima bolinha numerada neste ponto.
    Passo(Ponto),
}

#[derive(Debug, Clone, Default)]
pub struct Prancheta {
    ferramenta: Ferramenta,
    estilo: Estilo,
    /// A pessoa já escolheu uma cor na paleta. Até lá o marca-texto usa o amarelo, não o vermelho.
    cor_escolhida: bool,
    rascunho: Option<Rascunho>,
}

impl Prancheta {
    pub fn ferramenta(&self) -> Ferramenta {
        self.ferramenta
    }

    /// Troca de ferramenta. Um gesto que estivesse no meio é descartado.
    pub fn definir_ferramenta(&mut self, ferramenta: Ferramenta) {
        self.ferramenta = ferramenta;
        self.rascunho = None;
    }

    /// O estilo que vale agora, já com a cor padrão do marca-texto quando for o caso.
    pub fn estilo(&self) -> Estilo {
        if self.ferramenta() == Ferramenta::Marcador && !self.cor_escolhida {
            Estilo {
                cor: cor_padrao_do_marcador(),
                ..self.estilo
            }
        } else {
            self.estilo
        }
    }

    pub fn definir_cor(&mut self, cor: Cor) {
        self.estilo.cor = cor;
        self.cor_escolhida = true;
    }

    pub fn definir_espessura(&mut self, espessura: f64) {
        self.estilo = self.estilo.com_espessura(espessura);
    }

    /// Soma `passos` à espessura (roda do mouse, teclas + e -). Devolve o valor novo.
    pub fn mudar_espessura(&mut self, passos: f64) -> f64 {
        self.definir_espessura(self.estilo.espessura + passos);
        self.estilo.espessura
    }

    pub fn definir_preenchido(&mut self, preenchido: bool) {
        self.estilo.preenchido = preenchido;
    }

    /// Tem um gesto de desenho em andamento (botão apertado)?
    pub fn desenhando(&self) -> bool {
        self.rascunho.is_some()
    }

    /// Começa um gesto em `ponto`, limitado à seleção. `false` se a ferramenta não desenha.
    pub fn comecar(&mut self, ponto: Ponto, limite: Retangulo) -> bool {
        let ferramenta = self.ferramenta();
        if !ferramenta.desenha() {
            return false;
        }
        self.rascunho = Some(Rascunho::novo(ferramenta, self.estilo(), ponto, limite));
        true
    }

    pub fn mover(&mut self, ponto: Ponto, restringir: bool) {
        if let Some(rascunho) = self.rascunho.as_mut() {
            rascunho.mover(ponto, restringir);
        }
    }

    /// O desenho como está agora, para mostrar enquanto o botão está apertado.
    pub fn previa(&self) -> Option<Anotacao> {
        self.rascunho.as_ref().and_then(Rascunho::anotacao)
    }

    /// Solta o botão em `ponto` e entrega o que o gesto virou.
    pub fn terminar(&mut self, ponto: Ponto, restringir: bool) -> Resultado {
        let Some(mut rascunho) = self.rascunho.take() else {
            return Resultado::Nada;
        };
        rascunho.mover(ponto, restringir);
        match rascunho.ferramenta() {
            Ferramenta::Texto => Resultado::Texto(rascunho.inicio()),
            Ferramenta::Passos => Resultado::Passo(rascunho.inicio()),
            _ => rascunho
                .anotacao()
                .map_or(Resultado::Nada, Resultado::Desenho),
        }
    }

    pub fn cancelar(&mut self) {
        self.rascunho = None;
    }
}

#[cfg(test)]
mod testes {
    use super::*;
    use crate::anotacao::cor::{AMARELO, PALETA, VERMELHO};
    use crate::anotacao::modelo::{ESPESSURA_MAXIMA, ESPESSURA_MINIMA};

    const SEL: Retangulo = Retangulo::novo(100.0, 100.0, 400.0, 300.0);

    fn p(x: f64, y: f64) -> Ponto {
        Ponto::novo(x, y)
    }

    #[test]
    fn comeca_sem_desenhar_e_com_o_estilo_padrao() {
        let mut t = Prancheta::default();
        assert_eq!(t.ferramenta(), Ferramenta::Selecionar);
        assert!(!t.desenhando());
        assert!(!t.comecar(p(200.0, 200.0), SEL), "selecionar não desenha");
        assert_eq!(t.estilo(), Estilo::default());
        assert_eq!(t.terminar(p(210.0, 210.0), false), Resultado::Nada);
    }

    #[test]
    fn marcador_usa_amarelo_ate_a_pessoa_escolher_cor() {
        let mut t = Prancheta::default();
        t.definir_ferramenta(Ferramenta::Lapis);
        assert_eq!(t.estilo().cor, VERMELHO);
        t.definir_ferramenta(Ferramenta::Marcador);
        assert_eq!(t.estilo().cor, AMARELO);
        t.definir_ferramenta(Ferramenta::Seta);
        assert_eq!(t.estilo().cor, VERMELHO, "o amarelo é só do marca-texto");

        t.definir_cor(PALETA[5]);
        for f in [Ferramenta::Seta, Ferramenta::Marcador] {
            t.definir_ferramenta(f);
            assert_eq!(t.estilo().cor, PALETA[5], "{f:?} segue a cor escolhida");
        }
    }

    #[test]
    fn espessura_muda_de_passo_em_passo_e_para_nos_limites() {
        let mut t = Prancheta::default();
        assert_eq!(t.mudar_espessura(1.0), 5.0);
        assert_eq!(t.mudar_espessura(-10.0), ESPESSURA_MINIMA);
        assert_eq!(t.mudar_espessura(-1.0), ESPESSURA_MINIMA);
        assert_eq!(t.mudar_espessura(100.0), ESPESSURA_MAXIMA);
        t.definir_espessura(7.0);
        assert_eq!(t.estilo().espessura, 7.0);
    }

    #[test]
    fn desenho_nasce_do_gesto_e_a_previa_acompanha() {
        let mut t = Prancheta::default();
        t.definir_ferramenta(Ferramenta::Retangulo);
        t.definir_preenchido(true);
        assert!(t.comecar(p(150.0, 150.0), SEL));
        assert!(t.desenhando());
        assert_eq!(t.previa(), None, "ainda só um clique");
        t.mover(p(250.0, 220.0), false);
        let Some(Anotacao::Retangulo {
            area, preenchido, ..
        }) = t.previa()
        else {
            panic!("faltou a prévia");
        };
        assert_eq!(area, Retangulo::novo(150.0, 150.0, 100.0, 70.0));
        assert!(preenchido);

        let Resultado::Desenho(Anotacao::Retangulo { area, .. }) =
            t.terminar(p(300.0, 250.0), false)
        else {
            panic!("faltou o desenho");
        };
        assert_eq!(area, Retangulo::novo(150.0, 150.0, 150.0, 100.0));
        assert!(!t.desenhando());
        assert_eq!(t.previa(), None);
    }

    #[test]
    fn texto_e_passos_viram_clique_no_ponto_onde_apertou() {
        let mut t = Prancheta::default();
        t.definir_ferramenta(Ferramenta::Texto);
        assert!(t.comecar(p(200.0, 210.0), SEL));
        assert_eq!(
            t.terminar(p(260.0, 240.0), false),
            Resultado::Texto(p(200.0, 210.0))
        );
        t.definir_ferramenta(Ferramenta::Passos);
        assert!(t.comecar(p(300.0, 310.0), SEL));
        assert_eq!(t.previa(), None);
        assert_eq!(
            t.terminar(p(300.0, 310.0), false),
            Resultado::Passo(p(300.0, 310.0))
        );
    }

    #[test]
    fn trocar_de_ferramenta_ou_cancelar_larga_o_gesto() {
        let mut t = Prancheta::default();
        t.definir_ferramenta(Ferramenta::Linha);
        t.comecar(p(150.0, 150.0), SEL);
        t.mover(p(250.0, 250.0), false);
        assert!(t.previa().is_some());
        t.definir_ferramenta(Ferramenta::Seta);
        assert!(!t.desenhando());
        t.comecar(p(150.0, 150.0), SEL);
        t.cancelar();
        assert_eq!(t.terminar(p(250.0, 250.0), false), Resultado::Nada);
    }

    #[test]
    fn o_gesto_guarda_o_estilo_do_momento_em_que_comecou() {
        let mut t = Prancheta::default();
        t.definir_ferramenta(Ferramenta::Linha);
        t.comecar(p(150.0, 150.0), SEL);
        t.definir_cor(PALETA[3]);
        let Resultado::Desenho(Anotacao::Linha { cor, .. }) = t.terminar(p(300.0, 150.0), false)
        else {
            panic!("faltou a linha");
        };
        assert_eq!(
            cor, VERMELHO,
            "mudar a cor no meio do gesto não pinta o que já começou"
        );
    }
}

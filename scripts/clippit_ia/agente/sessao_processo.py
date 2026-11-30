"""Lógica comum de turno (laço, aprovação, publicação ao vivo)."""

from __future__ import annotations

import os
import time
from typing import Callable, Optional

from .. import erros
from . import arquivos, passos, processo
from .evento import TIMEOUT_FILA, FimTurno
from .pensando import ControlePensando
from .sessao import Aprovacao, ParametrosSessao, Resultado, SessaoAgente


class SessaoProcesso(SessaoAgente):
    def __init__(self, params: ParametrosSessao):
        self.params = params
        self._proc: Optional[processo.ProcessoLinhas] = None
        self._passos = passos.RegistroPassos()
        self._texto_vivo = ""
        self._texto_ref = [""]
        self._uso: Optional[dict] = None
        self._modelo: Optional[str] = None
        self._pensando = ControlePensando()
        self._aprovacao: Optional[Aprovacao] = None
        self._em_turno = False
        self._interrompido_por_nos = False
        self._reserva: Optional[str] = None
        self._inicio_turno: float = 0.0

    @property
    def aberta(self) -> bool:
        return self._proc is not None and self._proc.aberta

    def _reset_turno(self) -> None:
        self._passos = passos.RegistroPassos()
        self._texto_vivo = ""
        self._texto_ref[0] = ""
        self._aprovacao = None
        self._pensando.inicio_turno()
        self._interrompido_por_nos = False
        self._inicio_turno = time.time()

    def _cwd_turno(self) -> str:
        return (self.params.cwd or "").strip() or os.path.expanduser("~")

    def _publicar(self, ao_mudar: Callable) -> None:
        self._texto_vivo = self._texto_ref[0]
        ao_mudar(self._passos.passos, self._pensando.ativo, self._texto_vivo)

    def _drenar_restantes(self, processar):
        if not self._proc:
            return None
        for _ in range(80):
            msg = self._proc.consumir(timeout=0.02)
            if msg is None or msg is TIMEOUT_FILA:
                break
            if isinstance(msg, dict) and msg.get("_erro"):
                continue
            efeito = processar(msg)
            if efeito.fim == FimTurno.APROVACAO:
                return self._resultado_aprovacao()
        return None

    def _extras_resultado(self) -> dict:
        """Campos extras no `Resultado` (ex.: `sessao_id`, `limites` no Codex)."""
        return {}

    def _resultado_aprovacao(self) -> Resultado:
        return Resultado(
            fim="aprovacao",
            texto=self._texto_vivo,
            aprovacao=self._aprovacao,
            passos=list(self._passos.passos),
            uso=self._uso,
            modelo=self._modelo,
            **self._extras_resultado(),
        )

    def _resultado_completo(self) -> Resultado:
        texto, citadas = arquivos.do_texto(self._texto_final(), desde=self._inicio_turno, base=self._cwd_turno())
        texto = texto.strip()
        mostradas = self._passos.caminhos_atribuidos()
        soltas = [img for img in citadas if img["caminho"] not in mostradas]
        if soltas:
            self._passos.adicionar(arquivos.passo_imagens(soltas))
        if not texto and self._passos.caminhos_atribuidos():
            texto = "Pronto."  # sem texto a resposta viria vazia, mesmo com o arquivo na tela
        return Resultado(
            fim="completo",
            texto=texto,
            aprovacao=None,
            passos=list(self._passos.passos),
            uso=self._uso,
            modelo=self._modelo,
            **self._extras_resultado(),
        )

    def _texto_final(self) -> str:
        raise NotImplementedError

    def _processar_evento(self, msg: dict):
        raise NotImplementedError

    def _preparar_turno(self, texto: str) -> None:
        raise NotImplementedError

    def _apos_aprovacao(self, decisao: str) -> None:
        raise NotImplementedError

    def _rodar_loop(self, ao_mudar: Callable) -> Resultado:
        while self._em_turno:
            fim = self._proc.processar_ciclo(  # type: ignore
                publicar=lambda: self._publicar(ao_mudar),
                em_turno=lambda: self._em_turno,
                processar=self._processar_evento,
                pensando=self._pensando,
                texto_ref=self._texto_ref,
            )
            if fim == FimTurno.APROVACAO:
                self._publicar(ao_mudar)
                return self._resultado_aprovacao()
            if fim in (FimTurno.COMPLETO, FimTurno.INTERROMPIDO) or not self._em_turno:
                break
        pendente = self._drenar_restantes(self._processar_evento)
        if pendente is not None:
            return pendente
        return self._resultado_completo()

    def enviar(self, texto: str, ao_mudar: Callable, reserva: Optional[str] = None) -> Resultado:
        self._reserva = reserva
        try:
            self._reset_turno()
            self._preparar_turno(texto)
            self._em_turno = True
            self._publicar(ao_mudar)
            return self._rodar_loop(ao_mudar)
        except erros.ErroProvedor:
            self.fechar()
            raise
        except Exception:
            self.fechar()
            raise
        finally:
            # `manter_viva`: o dono (SessoesQuentes) quer o programa aberto para a próxima pergunta da conversa.
            if self._aprovacao is None and not self.manter_viva:
                self.fechar()

    def responder(self, aprovacao_id: str, decisao: str, ao_mudar: Callable) -> Resultado:
        if self._aprovacao is None or self._aprovacao.id != aprovacao_id:
            raise ValueError("Aprovação desconhecida.")
        if decisao not in {o["id"] for o in self._aprovacao.opcoes}:
            raise ValueError("Opção de aprovação inválida.")
        try:
            self._apos_aprovacao(decisao)
            self._proc.set_aprovacao(False)  # type: ignore
            self._aprovacao = None
            self._em_turno = True
            return self._rodar_loop(ao_mudar)
        except Exception:
            self.fechar()
            raise
        finally:
            # Um comando atrás do outro: se o programa já pediu a próxima aprovação, a sessão segue viva à espera
            # dela (fechar aqui matava o programa e a pessoa não conseguia mais responder).
            if self._aprovacao is None and not self.manter_viva:
                self.fechar()

    def fechar(self) -> None:
        if self._proc:
            self._proc.fechar()
            self._proc = None
        self._em_turno = False
        self._aprovacao = None
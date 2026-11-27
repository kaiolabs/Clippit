"""Fachada dos provedores de IA: o único ponto que o resto do Clippit chama.

`Cliente.completar(tarefa, corpo)` descobre para onde a tarefa vai (`modelo_<tarefa>` no conf),
confere a guarda (nuvem ligada, limite do dia), pega a chave, chama o adaptador do protocolo,
tenta de novo quando vale a pena, passa para os modelos reserva e, se a pessoa deixou, cai para o
modelo local. Quem chama não sabe de provedor: recebe sempre `base.resultado(...)`.

O `corpo` tem o formato do corpo de `/v1/chat/completions` (`messages`, `tools`, `temperature`,
`max_tokens`). Os campos que só o llama-server entende (`id_slot`, `cache_prompt`,
`chat_template_kwargs`) seguem apenas quando a tarefa vai para o modelo local.
"""

from __future__ import annotations

import dataclasses
import os
import time
from typing import Callable, Optional

from . import base, erros, guarda as guarda_mod, registro as registro_mod, segredos as segredos_mod

# Campos do corpo que o Cliente traduz sozinho; o que sobrar vai como extra para o provedor.
CAMPOS_DO_CORPO = frozenset({"messages", "tools", "temperature", "max_tokens", "stream"})
# Só o llama-server local entende estes.
CHAVES_LOCAIS = ("id_slot", "cache_prompt", "chat_template_kwargs")

TENTATIVAS = 3  # pedidos seguidos quando o erro passa sozinho (rede, 429, 5xx)
ESPERA_MAXIMA = 10.0  # segundos entre tentativas, mesmo que o provedor peça mais
TIMEOUT_PADRAO = 120.0
# O corretor roda enquanto a pessoa digita: nuvem lenta é pior que o dicionário.
TIMEOUT_RAPIDO = 8.0

# Erros em que vale tentar o próximo modelo da lista `a|b|c`.
_TROCA_DE_MODELO = (erros.ErroModelo, erros.ErroLimite, erros.ErroServidor, erros.ErroCredito, erros.ErroConteudo)


class Cliente:
    """
    Ganchos (todos opcionais; o Clippit passa os do servidor do modelo local):
      preparar_local(tarefa)         garante o modelo local carregado para a tarefa
      local_pode_assumir(tarefa)     o modelo local pode atender a tarefa agora, se a nuvem falhar?
      visao_local()                  o modelo local está vendo imagens?
    `ambiente`, `executar` e `dormir` existem para os testes (variáveis de ambiente, secret-tool, espera).
    """

    def __init__(self, config_dir, state_dir, cache_dir, url_local, carregar_config, tarefas=None, *,
                 preparar_local: Optional[Callable] = None, local_pode_assumir: Optional[Callable] = None,
                 visao_local: Optional[Callable] = None, chaves_locais=CHAVES_LOCAIS, ambiente=None,
                 executar=None, dormir=time.sleep):
        self.config_dir = config_dir
        self.state_dir = state_dir
        self.cache_dir = cache_dir
        self.url_local = url_local
        self.carregar_config = carregar_config
        self.tarefas = dict(tarefas or {})  # {id: {"nome": ..., "rapida": bool}}
        self._assinatura = None
        self.recarregar_registro()
        self.segredos = segredos_mod.Segredos(config_dir, ambiente, executar)
        self.guarda = guarda_mod.Guarda(carregar_config, state_dir)
        self._preparar_local = preparar_local
        self._local_pode_assumir = local_pode_assumir
        self._visao_local = visao_local
        self._chaves_locais = tuple(chaves_locais)
        self._dormir = dormir

    # ---- provedores e tarefas

    def _assinatura_registro(self):
        """Muda quando alguém mexe em provedores.d (o painel, outro processo)."""
        try:
            arquivos = sorted(os.scandir(os.path.join(self.config_dir, "provedores.d")), key=lambda e: e.name)
            return tuple((e.name, e.stat().st_mtime_ns, e.stat().st_size) for e in arquivos)
        except OSError:
            return ()

    def recarregar_registro(self):
        self._assinatura = self._assinatura_registro()
        self._registro = registro_mod.carregar(self.config_dir, self.url_local)

    @property
    def registro(self):
        """O servidor fica horas rodando: um provedor cadastrado depois vale sem reiniciar."""
        if self._assinatura_registro() != self._assinatura:
            self.recarregar_registro()
        return self._registro

    def criar_adaptador(self, provedor):
        return base.criar_adaptador(provedor, self.segredos.ler(provedor))

    def alvo(self, tarefa) -> base.Alvo:
        """Para onde a tarefa vai (provedor, modelo e esforço). `ErroConfiguracao` se o `modelo_<tarefa>` aponta
        para um provedor que não existe. O `esforco_<tarefa>` que não for um nível (texto solto, opção de linha
        de comando) é ignorado: vale o padrão do programa."""
        cfg = self.carregar_config()
        alvo = registro_mod.parse_ref(cfg.get(f"modelo_{tarefa}", ""), self.registro)
        alvo.esforco = base.esforco_valido(cfg.get(f"esforco_{tarefa}", ""))
        return alvo

    def eh_local(self, tarefa) -> bool:
        return self.alvo(tarefa).local

    def precisa_local(self, tarefas) -> bool:
        """Alguma dessas tarefas usa o modelo local? Se nenhuma usa, o servidor nem sobe o llama-server."""
        for tarefa in tarefas:
            try:
                if self.eh_local(tarefa):
                    return True
            except erros.ErroConfiguracao:
                continue  # o erro aparece quando a tarefa rodar; quem sobe o modelo é o fallback
        return False

    def preparar(self, tarefa):
        """Antes de uma tarefa: se ela usa o modelo local, deixa ele carregado."""
        if self._preparar_local and self.eh_local(tarefa):
            self._preparar_local(tarefa)

    def tem_visao(self, tarefa) -> bool:
        """A tarefa consegue ver imagens agora? (Ver na nuvem manda a imagem para fora: a pessoa escolheu isso.)"""
        alvo = self.alvo(tarefa)
        if alvo.local:
            return bool(self._visao_local and self._visao_local())
        return alvo.provedor.capacidade("visao")

    def aceita_ferramentas(self, tarefa) -> bool:
        """A tarefa consegue usar as ferramentas do Clippit (ler a tela, abrir programas, rodar comandos)? O
        modelo local sim. Na nuvem só se o provedor aceita: o Claude Code e o Codex são programas inteiros, com
        ferramentas próprias, e aqui só respondem com texto."""
        alvo = self.alvo(tarefa)
        return alvo.local or alvo.provedor.capacidade("tools", True)

    def rotulo(self, tarefa) -> dict:
        """Quem atende a tarefa, com o nome que a pessoa lê: "IA local" ou "Codex · gpt-6-luna" (`curto`) e
        "Codex · gpt-6-luna · esforço Baixo" (`completo`). `valido` é falso quando o `modelo_<tarefa>` aponta
        para um provedor que não existe: aí o rótulo é o texto da configuração, como está."""
        try:
            alvo = self.alvo(tarefa)
        except erros.ErroConfiguracao:
            cru = str(self.carregar_config().get(f"modelo_{tarefa}", "")).strip()
            return {"valido": False, "local": False, "nuvem": True, "provedor": "", "modelo": cru, "esforco": "",
                    "ferramentas": True, "curto": cru, "completo": cru}
        if alvo.local:
            return {"valido": True, "local": True, "nuvem": False, "provedor": "IA local", "modelo": alvo.modelo,
                    "esforco": "", "ferramentas": True, "curto": "IA local", "completo": "IA local"}
        # "Codex (sua assinatura ChatGPT)" → "Codex": o que vem entre parênteses é explicação do painel.
        nome = alvo.provedor.nome.split("(")[0].strip() or alvo.provedor.id
        modelo = "modelo padrão" if alvo.modelo in ("", "padrao") else alvo.modelo
        curto = f"{nome} · {modelo}"
        nivel = base.rotulo_esforco(alvo.esforco) if alvo.esforco else ""
        return {"valido": True, "local": False, "nuvem": alvo.provedor.nuvem, "provedor": nome,
                "modelo": alvo.modelo, "esforco": nivel, "ferramentas": alvo.provedor.capacidade("tools", True),
                "curto": curto, "completo": f"{curto} · esforço {nivel}" if nivel else curto}

    # ---- pedidos

    def completar(self, tarefa, corpo, on_text=None, timeout=None, stream=True, cancel_check=None):
        """Faz o pedido da tarefa e devolve `base.resultado(...)`, mais `sem_ferramentas` (as ferramentas foram
        ignoradas) e `aviso` (o modelo local assumiu) quando for o caso. Levanta `ErroProvedor`."""
        alvo = self.alvo(tarefa)
        if cancel_check:
            cancel_check()
        if alvo.local:
            return self._completar_local(corpo, on_text, timeout, stream, cancel_check)
        try:
            return self._completar_remoto(tarefa, alvo, corpo, on_text, timeout, stream, cancel_check)
        except erros.ErroProvedor as erro:
            resposta = self._reserva_local(tarefa, erro, corpo, on_text, timeout, stream, cancel_check)
            if resposta is None:
                raise
            return resposta

    def _extras_locais(self, corpo):
        """O que só o llama-server entende (espaço do cache, desligar o raciocínio...)."""
        return {k: corpo[k] for k in self._chaves_locais if k in corpo}

    def _extras_gerais(self, corpo):
        """O que sobra do corpo depois do que o Cliente traduz e do que é só do llama-server."""
        return {k: v for k, v in corpo.items() if k not in CAMPOS_DO_CORPO and k not in self._chaves_locais}

    def _completar_local(self, corpo, on_text, timeout, stream, cancel_check):
        req = base.Requisicao(
            modelo="", mensagens=corpo["messages"], temperatura=corpo.get("temperature"),
            max_tokens=corpo.get("max_tokens"), ferramentas=corpo.get("tools") or None, stream=stream,
            on_text=on_text, timeout=timeout or TIMEOUT_PADRAO, cancel_check=cancel_check,
            extras=self._extras_gerais(corpo), extras_locais=self._extras_locais(corpo))
        return base.criar_adaptador(self.registro.local()).executar(req)

    def _completar_remoto(self, tarefa, alvo, corpo, on_text, timeout, stream, cancel_check):
        provedor = alvo.provedor
        rapida = bool((self.tarefas.get(tarefa) or {}).get("rapida"))
        if rapida and not provedor.capacidade("rapido", True):
            raise erros.ErroConfiguracao(
                f"{provedor.nome} é lento demais para o corretor. Escolha outro modelo em Provedores de IA.",
                provedor=provedor.id)
        adaptador = self.criar_adaptador(provedor)
        adaptador.exigir_chave()  # sem chave o pedido nem sai: não gasta o limite do dia
        dia_contado = self.guarda.verificar(provedor, tarefa)

        usa_ferramentas = bool(corpo.get("tools"))
        aceita_ferramentas = provedor.capacidade("tools", True)
        extras = self._extras_gerais(corpo)
        if self.guarda.negar_coleta():
            extras = base.mesclar(extras, (provedor.compat or {}).get("negar_coleta") or {})
        req = base.Requisicao(
            modelo=alvo.modelo, mensagens=corpo["messages"], temperatura=corpo.get("temperature"),
            max_tokens=corpo.get("max_tokens"),
            ferramentas=corpo["tools"] if usa_ferramentas and aceita_ferramentas else None,
            stream=stream, on_text=on_text, cancel_check=cancel_check, extras=extras,
            alternativos=list(alvo.alternativos), esforco=alvo.esforco,
            timeout=TIMEOUT_RAPIDO if rapida else (timeout or TIMEOUT_PADRAO))

        try:
            resposta = self._com_modelos_reserva(adaptador, req, provedor, 1 if rapida else TENTATIVAS)
        except (erros.ErroRede, erros.ErroConfiguracao):
            # Sem rede o pedido não foi atendido: não gasta o limite do dia.
            self.guarda.devolver(provedor, tarefa, dia_contado)
            raise
        if usa_ferramentas and not aceita_ferramentas:
            resposta["sem_ferramentas"] = True
        self.guarda.registrar_uso(provedor, resposta.get("usage"))
        return resposta

    def _com_modelos_reserva(self, adaptador, req, provedor, tentativas):
        """Principal e reservas (`a|b|c`). Na OpenRouter o próprio provedor faz a troca (array `models`)."""
        if (provedor.compat or {}).get("models_array"):
            return self._com_tentativas(adaptador, req, tentativas)
        modelos = [req.modelo, *req.alternativos]
        for i, modelo in enumerate(modelos):
            try:
                return self._com_tentativas(adaptador, dataclasses.replace(req, modelo=modelo, alternativos=[]),
                                            tentativas)
            except _TROCA_DE_MODELO:
                if i == len(modelos) - 1:
                    raise

    def _com_tentativas(self, adaptador, req, tentativas):
        for n in range(1, tentativas + 1):
            try:
                return self._executar_ou_sem_ferramentas(adaptador, req)
            except erros.ErroProvedor as erro:
                if not erro.recuperavel or n == tentativas:
                    raise
                if req.cancel_check:
                    req.cancel_check()
                self._dormir(self._espera(erro, n))

    @staticmethod
    def _executar_ou_sem_ferramentas(adaptador, req):
        """O modelo não aceita ferramentas: repete só com texto e avisa quem chamou."""
        try:
            return adaptador.executar(req)
        except erros.ErroSemFerramentas:
            if not req.ferramentas:
                raise
        resposta = adaptador.executar(dataclasses.replace(req, ferramentas=None))
        resposta["sem_ferramentas"] = True
        return resposta

    @staticmethod
    def _espera(erro, tentativa):
        pedido = getattr(erro, "retry_after", None)
        return min(ESPERA_MAXIMA, pedido if pedido is not None else 2.0 ** (tentativa - 1))

    def _reserva_local(self, tarefa, erro, corpo, on_text, timeout, stream, cancel_check):
        """A nuvem não atendeu: o modelo local assume, se a pessoa deixou (`nuvem_fallback_local`) e se ele pode.
        Configuração errada (chave que falta, provedor que não existe) a pessoa precisa ver, então não vem para cá."""
        if isinstance(erro, erros.ErroConfiguracao) or not self.guarda.fallback_local():
            return None
        if not (self._local_pode_assumir and self._local_pode_assumir(tarefa)):
            return None
        if self._preparar_local:
            self._preparar_local(tarefa)
        resposta = self._completar_local(corpo, on_text, timeout, stream, cancel_check)
        resposta["aviso"] = f"{erro.mensagem} Usei o modelo local."
        return resposta

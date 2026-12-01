"""Contratos da camada de provedores.

Formato interno único (o mesmo que o llama-server já fala):
  - mensagens: lista no formato OpenAI chat (`role` system/user/assistant/tool; `content` texto ou
    lista de partes com `{"type": "text"}` e `{"type": "image_url"}`; assistant com `tool_calls`).
  - ferramentas: `[{"type": "function", "function": {"name", "description", "parameters"}}]`.
  - resultado: dict de `resultado()` (content, tool_calls, usage, modelo, finish_reason).
Cada adaptador traduz isso para o protocolo do provedor e de volta. Nada aqui conhece um provedor.
"""

from __future__ import annotations

import re
from dataclasses import dataclass, field
from typing import Callable, Optional

from . import erros

CAPACIDADES_PADRAO = {"stream": True, "tools": True, "visao": False, "rapido": True}

# O nível de esforço de raciocínio é a palavra que o programa oficial usa ("low", "high", "xhigh", "max"...).
_ESFORCO = re.compile(r"^[a-z][a-z0-9_]{0,19}$")


def esforco_valido(valor) -> str:
    """O nível de esforço pronto para ir numa linha de comando, ou "" se não for um. Só letras minúsculas,
    números e `_`, começando por letra: nunca uma opção (`-x`), um espaço ou uma aspa. Vazio = o padrão
    do programa (a opção nem é enviada)."""
    texto = str(valor or "").strip().lower()
    return texto if _ESFORCO.match(texto) else ""


# Os nomes que o painel usa para os níveis (`dash.modelos.esforco_*`, em `locales/dashboard/modelos.pt.yml`); um teste
# confere que os dois não se afastam.
_ROTULOS_ESFORCO = {"none": "Nenhum", "minimal": "Mínimo", "low": "Baixo", "medium": "Médio", "high": "Alto",
                    "xhigh": "Extra alto", "max": "Máximo"}


def rotulo_esforco(nivel) -> str:
    """O nível de esforço como a pessoa lê ("xhigh" → "Extra alto"). Um nível que não conhecemos (o programa
    pode ganhar um amanhã) aparece com o nome que ele deu, com a primeira letra maiúscula."""
    nivel = esforco_valido(nivel)
    if nivel in _ROTULOS_ESFORCO:
        return _ROTULOS_ESFORCO[nivel]
    texto = nivel.replace("_", " ")
    return texto[:1].upper() + texto[1:]


# O esforço que o Clippit usa, nos programas de assinatura (Codex, Claude Code), quando a pessoa não escolheu um para a
# tarefa. Sem isso o programa herda o da configuração pessoal dela, que pode ser o máximo: a mesma pergunta levou
# 13,5 s no máximo e 5,1 s no baixo. Quem quer mais raciocínio escolhe o nível (o chip "Esforço" de cada função) em
# Configurações → Inteligência artificial → Modelos locais.
ESFORCO_PADRAO_CLI = {"chat": "low", "assistente": "low", "acoes": "low", "doutor": "medium"}


def esforco_padrao_cli(tarefa) -> str:
    """O esforço de uma tarefa quando a pessoa não escolheu ("" = o programa decide: o corretor, que nem usa isto)."""
    return ESFORCO_PADRAO_CLI.get(str(tarefa or ""), "")


@dataclass
class Provedor:
    """Um provedor do catálogo (catalogo.json), de um arquivo em provedores.d ou o modelo local.

    Campos (todos opcionais, menos id/nome/protocolo):
      auth:   {"tipo": "bearer"|"header"|"nenhuma", "cabecalho": "x-api-key", "env": ["..._API_KEY"],
               "arquivo": "/caminho/da/chave",
               "teste": {"metodo": "GET", "caminho": "/key", "formato": "openrouter"}}
      modelos: {"fonte": {"metodo": "GET", "caminho": "/models"}, "formato": "openrouter"|"openai"|
               "anthropic"|"gemini"|"ollama", "sugeridos": ["id", ...],
               "publico": true se a lista de modelos não exige chave (OpenRouter)}
      capacidades: {"stream", "tools", "visao", "rapido"} (rapido=False: pouco serve para o corretor)
      compat: peculiaridades do protocolo openai: max_tokens_param ("max_tokens"|"max_completion_tokens"),
              enviar_modelo (False no llama-server), extras_locais (True só no local), stream_usage,
              temperatura_ignorar (regex de modelos que não aceitam temperature), models_array (OpenRouter),
              negar_coleta (campos extras enviados quando `openrouter_negar_coleta=true`)
      cli:    só protocolo "cli" (comando, login, entrar, remover_env, formato, args; `args_modelo` e
              `args_esforco` dizem como o programa recebe o modelo (`{modelo}`) e o esforço (`{esforco}`);
              `sonda` ({"formato", "args"}) diz como perguntar a ele os modelos e níveis de esforço da conta)
      extras: campos mesclados no corpo de todo pedido (ex.: {"provider": {"data_collection": "deny"}})
    """

    id: str
    nome: str
    protocolo: str
    base_url: str = ""
    nuvem: bool = True  # False = fica neste computador ou na rede local (llama-server, Ollama, LM Studio)
    descricao: str = ""
    auth: dict = field(default_factory=dict)
    cabecalhos: dict = field(default_factory=dict)
    modelos: dict = field(default_factory=dict)
    capacidades: dict = field(default_factory=lambda: dict(CAPACIDADES_PADRAO))
    extras: dict = field(default_factory=dict)
    compat: dict = field(default_factory=dict)
    cli: dict = field(default_factory=dict)
    chave_url: str = ""  # onde a pessoa cria a chave
    oauth: str = ""  # id de um fluxo "Entrar com ..." (oauth.py)
    aviso: str = ""
    experimental: bool = False
    personalizado: bool = False  # veio de provedores.d (a pessoa adicionou)
    origem: str = "embutido"

    @property
    def precisa_chave(self):
        return (self.auth or {}).get("tipo", "bearer") != "nenhuma"

    def capacidade(self, nome, padrao=False):
        return bool((self.capacidades or {}).get(nome, padrao))


@dataclass
class Alvo:
    """Para onde uma tarefa vai: o provedor, o modelo, os modelos de reserva e o esforço de raciocínio."""

    provedor: Provedor
    modelo: str = ""  # id no provedor; no local, o caminho do .gguf ("" = o padrão)
    alternativos: list = field(default_factory=list)
    esforco: str = ""  # nível de esforço do `esforco_<tarefa>` ("" = o padrão do programa)

    @property
    def local(self):
        return self.provedor.id == "local"


@dataclass
class Requisicao:
    modelo: str
    mensagens: list
    temperatura: Optional[float] = None
    max_tokens: Optional[int] = None
    ferramentas: Optional[list] = None
    stream: bool = False
    on_text: Optional[Callable[[str], None]] = None  # recebe o texto acumulado até agora
    timeout: float = 120
    cancel_check: Optional[Callable[[], None]] = None  # roda a cada pedaço; levantar cancela
    extras: dict = field(default_factory=dict)  # mesclado no corpo (extras do provedor + da config)
    extras_locais: dict = field(default_factory=dict)  # só o servidor local usa (id_slot, cache_prompt...)
    alternativos: list = field(default_factory=list)  # modelos de reserva
    esforco: str = ""  # nível de esforço de raciocínio ("" = o padrão do programa); só o cli usa por enquanto


def resultado(content="", tool_calls=None, usage=None, modelo=None, finish_reason=None):
    """Resposta normalizada de qualquer adaptador. tool_calls no formato OpenAI:
    [{"id", "type": "function", "function": {"name", "arguments": "<json em texto>"}}]."""
    return {"content": content or "", "tool_calls": list(tool_calls or []), "usage": usage,
            "modelo": modelo, "finish_reason": finish_reason}


def uso(entrada=0, saida=0):
    return {"prompt_tokens": int(entrada or 0), "completion_tokens": int(saida or 0)}


def modelo_info(id, nome=None, contexto=None, gratis=False, tools=None, visao=None, entrada=None, saida=None,
                descricao=None, esforcos=None, esforco_padrao=None):
    """Um item da lista de modelos mostrada no painel. tools/visao: True, False ou None (não sei).
    entrada/saida: dólares por milhão de tokens (None = não sei). descricao: uma frase do próprio provedor.
    esforcos: os níveis de esforço de raciocínio que o modelo aceita, do menor para o maior (vazio = o modelo
    não tem essa escolha); esforco_padrao: o nível que o programa usa quando nada é pedido (None = não sei)."""
    niveis = []
    for nivel in esforcos or ():
        nivel = esforco_valido(nivel)
        if nivel and nivel not in niveis:
            niveis.append(nivel)
    return {"id": id, "nome": nome or id, "contexto": contexto, "gratis": bool(gratis), "tools": tools,
            "visao": visao, "preco": {"entrada": entrada, "saida": saida},
            "descricao": str(descricao or "").strip(), "esforcos": niveis,
            "esforco_padrao": esforco_valido(esforco_padrao) or None}


def teste(ok, mensagem, **detalhes):
    """Resposta de Adaptador.testar()."""
    return {"ok": bool(ok), "mensagem": mensagem, "detalhes": detalhes}


def mesclar(base, extra):
    """Cópia de `base` com `extra` por cima (dicionários dentro de dicionários também se mesclam)."""
    saida = dict(base or {})
    for k, v in (extra or {}).items():
        if isinstance(v, dict) and isinstance(saida.get(k), dict):
            saida[k] = mesclar(saida[k], v)
        else:
            saida[k] = v
    return saida


class Adaptador:
    """Um protocolo (openai, anthropic, cli). Instância = um provedor + a chave dele (só em memória)."""

    protocolo = ""

    def __init__(self, provedor: Provedor, chave: Optional[str] = None):
        self.provedor = provedor
        self.chave = chave

    @property
    def segredos(self):
        """Textos que nunca podem aparecer numa mensagem de erro (a chave, quando existe)."""
        return (self.chave,) if self.chave else ()

    def exigir_chave(self):
        """ErroConfiguracao se o provedor usa chave e ela não foi salva."""
        if self.provedor.precisa_chave and not self.chave:
            raise erros.ErroConfiguracao(
                f"Falta a chave de {self.provedor.nome}. "
                "Salve em Configurações → Inteligência artificial → Nuvem e assinaturas.",
                provedor=self.provedor.id)

    def executar(self, req: Requisicao) -> dict:
        """Faz o pedido e devolve `resultado(...)`. Com `req.stream`, chama `req.on_text(texto_acumulado)`
        e `req.cancel_check()` a cada pedaço. Qualquer falha vira um ErroProvedor (nunca urllib cru)."""
        raise NotImplementedError

    def listar_modelos(self, timeout: float = 15) -> list:
        """Lista de `modelo_info(...)`. Sem fonte de modelos: lista vazia. Falha: ErroProvedor."""
        return []

    def sugeridos(self) -> list:
        """Os modelos que o catálogo sugere (`modelos.sugeridos`): o que o painel mostra quando a lista de
        verdade não pôde ser pedida (sem chave, sem rede, programa que não respondeu)."""
        return [modelo_info(mid) for mid in (self.provedor.modelos or {}).get("sugeridos") or []]

    def testar(self, timeout: float = 15) -> dict:
        """`teste(ok, mensagem, **detalhes)`: a chave/endereço funcionam? Não levanta por chave errada."""
        raise NotImplementedError

    def status(self) -> Optional[dict]:
        """Só protocolo cli: {"instalado": bool, "logado": bool, "comando": str, "dica_login": str}."""
        return None


ADAPTADORES: dict = {}


def adaptador(protocolo):
    """Decorador: registra a classe como o adaptador de `protocolo`."""

    def registrar(cls):
        cls.protocolo = protocolo
        ADAPTADORES[protocolo] = cls
        return cls

    return registrar


def criar_adaptador(provedor: Provedor, chave: Optional[str] = None) -> Adaptador:
    from . import adaptadores  # noqa: F401 - importar registra todos os adaptadores

    cls = ADAPTADORES.get(provedor.protocolo)
    if cls is None:
        raise erros.ErroConfiguracao(
            f"O provedor {provedor.nome} usa o protocolo '{provedor.protocolo}', que esta versão não conhece.",
            provedor=provedor.id)
    return cls(provedor, chave)

"""Erros dos provedores de IA.

Cada erro já carrega a mensagem que a pessoa lê (pt-BR) em `mensagem`. `recuperavel`
diz se vale tentar de novo ou cair para o modelo local: rede fora, limite de pedidos
e erro do servidor passam; chave errada, modelo que não existe e nuvem desligada não.
"""

from __future__ import annotations


class ErroProvedor(Exception):
    recuperavel = False

    def __init__(self, mensagem, *, provedor=None, status=None, detalhe=None):
        super().__init__(mensagem)
        self.mensagem = mensagem
        self.provedor = provedor  # id do provedor (ex.: "openrouter")
        self.status = status  # código HTTP, quando houver
        self.detalhe = detalhe  # texto técnico já sem segredos (para o log, não para a tela)

    def __str__(self):
        return self.mensagem


class ErroConfiguracao(ErroProvedor):
    """Provedor, endereço ou modelo mal configurado; falta de chave."""


class ProvedorLento(ErroProvedor):
    """O provedor é lento demais para o corretor (ex.: Codex ou Claude Code na nuvem)."""

    recuperavel = True


class ErroNuvemDesligada(ErroProvedor):
    """A chave `nuvem` está desligada: nada sai do computador."""


class ErroLimiteDia(ErroProvedor):
    """Passou do `nuvem_limite_dia` de pedidos de hoje."""


class ErroAutenticacao(ErroProvedor):
    """401/403: a chave foi recusada."""


class ErroCredito(ErroProvedor):
    """402: acabaram os créditos."""


class ErroModelo(ErroProvedor):
    """404: o modelo não existe ou está indisponível agora."""


class ErroSemFerramentas(ErroModelo):
    """O modelo não aceita ferramentas (tools); dá para repetir sem elas."""


class ErroConteudo(ErroProvedor):
    """400 e outras recusas: o pedido ou a resposta não servem."""


class ErroLimite(ErroProvedor):
    """429: pedidos demais. `retry_after` (segundos) quando o provedor disse."""

    recuperavel = True

    def __init__(self, mensagem, *, retry_after=None, **kw):
        super().__init__(mensagem, **kw)
        self.retry_after = retry_after


class ErroServidor(ErroProvedor):
    """5xx: o provedor está com problema."""

    recuperavel = True


class ErroRede(ErroProvedor):
    """Sem internet, DNS, conexão caída ou tempo esgotado."""

    recuperavel = True

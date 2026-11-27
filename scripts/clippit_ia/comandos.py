"""Respostas JSON para o painel (--provedores, --modelos, etc.)."""

from __future__ import annotations

import json
import os
import time

from . import base, erros, instalador, registro as registro_mod, segredos
from .agente import acesso as agente_acesso

_CACHE_TTL = 3600
# Muda quando a lista de modelos ganha campos: o cache de uma versão antiga não tem os novos (esforço) e
# não pode esconder a lista nova por uma hora.
_FORMATO_CACHE = 2


def _provedor_resumo(p, cliente) -> dict:
    chave = cliente.segredos.ler(p)  # antes de `fonte`: um só lookup no chaveiro (o resultado fica no cache)
    fonte = cliente.segredos.fonte(p)
    tem_chave = fonte != "nenhuma" if p.precisa_chave else False
    item = {
        "id": p.id,
        "nome": p.nome,
        "descricao": p.descricao or "",
        "protocolo": p.protocolo,
        "nuvem": p.nuvem,
        "precisa_chave": p.precisa_chave,
        "tem_chave": tem_chave,
        "fonte_chave": fonte if p.precisa_chave else "nenhuma",
        "chave_mascara": segredos.mascarar(chave),
        "chave_url": p.chave_url or "",
        "oauth": bool(p.oauth),
        "capacidades": dict(p.capacidades or {}),
        "aviso": p.aviso or "",
        "experimental": p.experimental,
        "personalizado": p.personalizado,
        "cli": None,
        # O que o programa faz no chat com as ferramentas dele (níveis de acesso, terminal); None se não faz.
        "agente": agente_acesso.descrever(p.cli) if p.protocolo == "cli" else None,
        "sugeridos": list((p.modelos or {}).get("sugeridos") or []),
    }
    if p.protocolo == "cli":
        item["cli"] = _cli_status(cliente, p)
    return item


def _cli_status(cliente, p) -> dict:
    """O que o painel mostra de um programa de linha de comando: se está instalado (onde, que versão), se a
    pessoa já entrou na conta e se o Clippit sabe instalá-lo (com o comando que será executado)."""
    cli = p.cli or {}
    receita = instalador.receita(p)
    resumo = {
        "instalado": False,
        "logado": False,
        "comando": cli.get("comando", ""),
        "caminho": "",
        "origem": "",
        "versao": "",
        "conta": "",
        "dica_login": cli.get("entrar", ""),
        "instalavel": receita is not None,
        "instalar_comando": receita["comando"] if receita else "",
        "docs_url": receita["docs"] if receita else "",
    }
    try:
        status = cliente.criar_adaptador(p).status()
    except Exception:  # noqa: BLE001 — sem o status o painel mostra "não instalado" em vez de quebrar
        status = None
    if status:
        resumo["instalado"] = bool(status.get("instalado"))
        resumo["logado"] = bool(status.get("logado"))
        for campo in ("comando", "caminho", "origem", "versao", "conta"):
            if status.get(campo):
                resumo[campo] = str(status[campo])
    return resumo


def provedores(cliente) -> dict:
    cfg = cliente.carregar_config()
    tarefas = []
    escolhas = {}
    for tid, meta in (cliente.tarefas or {}).items():
        tarefas.append({"id": tid, "nome": meta.get("nome", tid), "rapida": bool(meta.get("rapida"))})
        escolhas[tid] = (cfg.get(f"modelo_{tid}") or "").strip()

    lista = [_provedor_resumo(p, cliente) for p in cliente.registro.todos()]
    return {
        "nuvem": cliente.guarda.nuvem_ligada(),
        "limite_dia": cliente.guarda.limite_dia(),
        "fallback_local": cliente.guarda.fallback_local(),
        "negar_coleta": cliente.guarda.negar_coleta(),
        "keyring": cliente.segredos.keyring_disponivel(),
        "uso_hoje": cliente.guarda.uso_hoje(),
        "tarefas": tarefas,
        "escolhas": escolhas,
        "provedores": lista,
        "avisos": list(cliente.registro.avisos),
    }


_LEMBRA = "Ela lembra da conversa."

_TEXTO_ACESSO_AGENTE = {
    "perguntar": "Pede a sua aprovação antes de mudar algo",
    "leitura": "Só lê e consulta, não muda nada",
    "edicoes": "Edita arquivos da sua pasta pessoal sozinho e pede aprovação para o resto",
    "total": "Acesso total: faz tudo sem perguntar",
}


def _apresentacao_do_chat(r) -> str:
    """O que a tela vazia do chat diz: só o que o modelo escolhido de fato faz."""
    if not r["valido"]:
        return (f"O modelo do chat está como \"{r['curto']}\", e esse provedor não existe. "
                "Escolha outro em Provedores de IA.")
    if r["local"]:
        return f"Responde com a IA do seu computador. Ela vê o sistema, cotações, clima, notícias e a web. {_LEMBRA}"
    if r.get("agente") and r.get("modo") == "terminal":
        return (f"Abre o {r['provedor']} num terminal com a sua pergunta: "
                "ele trabalha ali, do jeito que você já conhece.")
    if r.get("agente") and r.get("modo") == "conversa":
        acesso = _TEXTO_ACESSO_AGENTE.get(r.get("acesso") or "", _TEXTO_ACESSO_AGENTE["perguntar"])
        return (f"Responde com {r['completo']}, que trabalha neste computador: lê arquivos, roda comandos "
                f"e pesquisa com as ferramentas dele. {acesso}. Ele lembra da conversa.")
    if r["ferramentas"]:
        return f"Responde com {r['completo']}. Ela vê o sistema, cotações, clima, notícias e a web. {_LEMBRA}"
    return (f"Responde com {r['completo']}, só com texto: não abre programas nem vê o sistema. "
            f"Para isso, escolha o modelo local em Provedores de IA. {_LEMBRA}")


def rotulos(cliente) -> dict:
    """Quem atende cada tarefa, com o nome que a pessoa lê (a interface mostra "Codex · gpt-6-luna" no rodapé do
    chat em vez de um "IA local" fixo); o do chat leva também o texto da tela vazia (`apresentacao`). Só lê a
    configuração: não sobe servidor nem fala com nenhum provedor."""
    saida = {tid: cliente.rotulo(tid) for tid in (cliente.tarefas or {})}
    if "chat" in saida:
        saida["chat"]["apresentacao"] = _apresentacao_do_chat(saida["chat"])
    return saida


def _caminho_cache(cliente, provedor_id: str) -> str:
    return os.path.join(cliente.cache_dir, f"modelos-{provedor_id}.json")


def _ler_cache(cliente, provedor_id: str, ignorar_ttl: bool = False):
    caminho = _caminho_cache(cliente, provedor_id)
    try:
        with open(caminho, encoding="utf-8") as f:
            dados = json.load(f)
        if not ignorar_ttl and (dados.get("formato") != _FORMATO_CACHE
                                or time.time() - float(dados.get("quando") or 0) > _CACHE_TTL):
            return None
        return dados.get("modelos") or []
    except (OSError, json.JSONDecodeError, TypeError, ValueError):
        return None


def _gravar_cache(cliente, provedor_id: str, modelos: list) -> None:
    os.makedirs(cliente.cache_dir, exist_ok=True)
    caminho = _caminho_cache(cliente, provedor_id)
    tmp = caminho + ".tmp"
    with open(tmp, "w", encoding="utf-8") as f:
        json.dump({"formato": _FORMATO_CACHE, "quando": time.time(), "modelos": modelos}, f, ensure_ascii=False)
        f.write("\n")
    os.replace(tmp, caminho)


def _sugeridos_como_modelos(p) -> list:
    try:
        return base.criar_adaptador(p).sugeridos()  # o adaptador sabe o nome legível (assinaturas)
    except erros.ErroProvedor:  # protocolo que esta versão não conhece
        return [base.modelo_info(mid) for mid in (p.modelos or {}).get("sugeridos") or []]


def _filtrar_modelos(modelos, *, gratis, tools, visao, busca, ordenar=True):
    """Aplica os filtros. A lista que o provedor devolve (centenas de modelos) sai em ordem alfabética; a
    lista curta que o catálogo sugere (ou a do programa de uma assinatura) mantém a ordem de quem a escolheu,
    com o padrão em primeiro."""
    saida = list(modelos)
    if gratis:
        saida = [m for m in saida if m.get("gratis")]
    if tools:
        saida = [m for m in saida if m.get("tools") is True]
    if visao:
        saida = [m for m in saida if m.get("visao") is True]
    if busca and busca.strip():
        palavras = busca.strip().lower().split()
        filtrados = []
        for m in saida:
            texto = f"{m.get('id', '')} {m.get('nome', '')}".lower()
            if all(p in texto for p in palavras):
                filtrados.append(m)
        saida = filtrados
    if ordenar:
        saida.sort(key=lambda m: (m.get("nome") or m.get("id") or "").lower())
    return saida


def modelos(cliente, id, gratis=False, tools=False, visao=False, busca="", atualizar=False) -> dict:
    p = cliente.registro.obter(id)
    base_resp = {
        "provedor": id,
        "modelos": [],
        "total": 0,
        "do_cache": False,
        "apenas_sugeridos": False,
        "erro": None,
    }
    if p is None:
        base_resp["erro"] = f"O provedor '{id}' não existe."
        return base_resp

    lista_publica = bool((p.modelos or {}).get("publico"))  # OpenRouter lista sem chave
    if p.precisa_chave and not lista_publica and cliente.segredos.fonte(p) == "nenhuma":
        sugeridos = _sugeridos_como_modelos(p)
        base_resp["modelos"] = _filtrar_modelos(
            sugeridos, gratis=gratis, tools=tools, visao=visao, busca=busca, ordenar=False)
        base_resp["total"] = len(base_resp["modelos"])
        base_resp["apenas_sugeridos"] = True
        base_resp["erro"] = f"Salve a chave de {p.nome} para ver todos os modelos."
        return base_resp

    lista = None
    do_cache = False
    if not atualizar:
        lista = _ler_cache(cliente, id)
        if lista is not None:
            do_cache = True

    erro_msg = None
    if lista is None:
        try:
            adaptador = cliente.criar_adaptador(p)
            lista = adaptador.listar_modelos()
            _gravar_cache(cliente, id, lista)
        except erros.ErroProvedor as e:
            erro_msg = e.mensagem
            velho = _ler_cache(cliente, id, ignorar_ttl=True)
            if velho:
                lista = velho
                do_cache = True
            else:
                lista = _sugeridos_como_modelos(p)
                base_resp["apenas_sugeridos"] = True

    if lista is None:
        lista = []

    lista_curta = p.protocolo == "cli" or base_resp["apenas_sugeridos"]
    filtrados = _filtrar_modelos(
        lista, gratis=gratis, tools=tools, visao=visao, busca=busca, ordenar=not lista_curta)
    base_resp["modelos"] = filtrados
    base_resp["total"] = len(filtrados)
    base_resp["do_cache"] = do_cache
    base_resp["erro"] = erro_msg
    return base_resp


def testar(cliente, id) -> dict:
    p = cliente.registro.obter(id)
    if p is None:
        return base.teste(False, f"O provedor '{id}' não existe.")
    if p.precisa_chave and not cliente.segredos.ler(p):
        return base.teste(False, f"Salve a chave de {p.nome} antes de testar.")
    try:
        adaptador = cliente.criar_adaptador(p)
        return adaptador.testar()
    except erros.ErroProvedor as e:  # inclui ErroConfiguracao
        return base.teste(False, e.mensagem)


def salvar_chave(cliente, id, chave, permitir_arquivo=False) -> dict:
    p = cliente.registro.obter(id)
    if p is None:
        return {"ok": False, "erro": f"O provedor '{id}' não existe.", "codigo": None}
    if not p.precisa_chave:
        return {"ok": False, "erro": f"{p.nome} não usa chave de API.", "codigo": None}
    try:
        onde = cliente.segredos.salvar(p, chave, permitir_arquivo=permitir_arquivo)
        return {"ok": True, "onde": onde}
    except erros.ErroConfiguracao as e:
        codigo = "sem_keyring" if getattr(e, "detalhe", None) == "sem_keyring" else None
        return {"ok": False, "erro": e.mensagem, "codigo": codigo}


def apagar_chave(cliente, id) -> dict:
    p = cliente.registro.obter(id)
    if p is None:
        return {"ok": False, "erro": f"O provedor '{id}' não existe."}
    cliente.segredos.apagar(p)
    return {"ok": True}


def adicionar(cliente, dados) -> dict:
    try:
        p = registro_mod.adicionar_personalizado(cliente.config_dir, dados)
        cliente.recarregar_registro()
        return {"ok": True, "id": p.id}
    except erros.ErroConfiguracao as e:
        return {"ok": False, "erro": e.mensagem}


def remover(cliente, id) -> dict:
    p = cliente.registro.obter(id)
    try:
        registro_mod.remover_personalizado(cliente.config_dir, id)
        if p:
            cliente.segredos.apagar(p)
        cliente.recarregar_registro()
        return {"ok": True}
    except erros.ErroConfiguracao as e:
        return {"ok": False, "erro": e.mensagem}
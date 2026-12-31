"""Catálogo embutido + provedores.d: carrega, mescla e referências modelo_<tarefa>."""

from __future__ import annotations

import glob
import json
import os
import re
import tempfile
from types import SimpleNamespace
from typing import Optional

from . import base, erros, rede

_ID_VALIDO = re.compile(r"^[a-z0-9][a-z0-9_-]{0,31}$")
_REF_PROVEDOR = re.compile(r"^([a-z0-9][a-z0-9_-]*):(.*)$", re.DOTALL)

_LIMITE_JSON_PROVEDOR = 1 << 20  # 1 MiB: catálogo e provedores.d
_LIMITE_JSON_MODELOS = 8 << 20  # 8 MiB: cache de modelos no painel
_CABECALHOS_RESERVADOS = frozenset({"host", "content-length", "transfer-encoding"})
_CARACTERE_CABECALHO = re.compile(r"[\r\n\0]")

_CAMPOS_PROVEDOR = frozenset({
    "id", "nome", "protocolo", "base_url", "nuvem", "descricao", "auth", "cabecalhos",
    "modelos", "capacidades", "extras", "compat", "cli", "chave_url", "oauth", "aviso",
    "experimental",
})


def _slug(nome: str) -> str:
    """Nome legível -> id de arquivo (só minúsculas, números, _ e -)."""
    s = re.sub(r"[^a-z0-9]+", "-", nome.strip().lower()).strip("-")
    if not s or not _ID_VALIDO.match(s):
        s = "provedor"
    return s[:32]


def _sanitizar_cabecalhos(cabecalhos: dict, avisos: list, origem: str) -> dict:
    if not cabecalhos:
        return {}
    saida = {}
    for nome, valor in cabecalhos.items():
        n = str(nome).strip()
        v = str(valor)
        if not n or _CARACTERE_CABECALHO.search(n) or _CARACTERE_CABECALHO.search(v):
            avisos.append(f"{origem}: cabeçalho HTTP ignorado (caracteres inválidos).")
            continue
        if n.lower() in _CABECALHOS_RESERVADOS:
            avisos.append(f"{origem}: cabeçalho reservado '{n}' ignorado.")
            continue
        saida[n] = v
    return saida


def _inferir_nuvem(dados: dict) -> bool:
    if "nuvem" in dados:
        return bool(dados["nuvem"])
    protocolo = dados.get("protocolo", "")
    if protocolo == "cli":
        return True
    base_url = dados.get("base_url", "")
    if base_url:
        return not rede.host_local(base_url)
    return True


def _validar_entrada(dados: dict, avisos: list, origem: str) -> Optional[dict]:
    """Retorna dict sanitizado ou None (com aviso em pt-BR)."""
    if not isinstance(dados, dict):
        avisos.append(f"{origem}: entrada deve ser um objeto JSON, não uma lista ou valor solto.")
        return None
    pid = dados.get("id")
    if not pid or not isinstance(pid, str):
        avisos.append(f"{origem}: falta o campo 'id' do provedor.")
        return None
    if pid == "local":
        avisos.append(f"{origem}: o id 'local' é reservado; entrada ignorada.")
        return None
    if not _ID_VALIDO.match(pid):
        avisos.append(f"{origem}: id '{pid}' inválido (use só letras minúsculas, números, _ e -).")
        return None
    nome = dados.get("nome")
    if not nome or not str(nome).strip():
        avisos.append(f"{origem}: falta o nome do provedor '{pid}'.")
        return None
    protocolo = dados.get("protocolo")
    if not protocolo:
        avisos.append(f"{origem}: falta o protocolo do provedor '{pid}'.")
        return None
    if protocolo in ("openai", "anthropic"):
        base_url = dados.get("base_url", "")
        try:
            rede.validar_url(base_url, None)
        except erros.ErroConfiguracao:
            avisos.append(f"{origem}: endereço inválido para o provedor '{pid}'.")
            return None
    elif protocolo == "cli":
        cli = dados.get("cli") or {}
        if not cli.get("comando"):
            avisos.append(f"{origem}: provedor CLI '{pid}' precisa de cli.comando.")
            return None
    saida = {k: dados[k] for k in _CAMPOS_PROVEDOR if k in dados}
    if "cabecalhos" in saida and isinstance(saida["cabecalhos"], dict):
        saida["cabecalhos"] = _sanitizar_cabecalhos(saida["cabecalhos"], avisos, origem)
    saida.setdefault("auth", {"tipo": "bearer"})
    if "capacidades" in saida:
        saida["capacidades"] = base.mesclar(base.CAPACIDADES_PADRAO, saida["capacidades"])
    else:
        saida["capacidades"] = dict(base.CAPACIDADES_PADRAO)
    if "nuvem" not in saida:
        saida["nuvem"] = _inferir_nuvem(saida)
    elif not saida["nuvem"] and protocolo in ("openai", "anthropic") and not rede.host_local(saida["base_url"]):
        # `nuvem: false` só vale para este computador e a rede local: senão um arquivo em provedores.d
        # contornaria o interruptor da nuvem e o limite do dia.
        saida["nuvem"] = True
        avisos.append(f"{origem}: '{pid}' fala com a internet, então conta como nuvem (nuvem: false ignorado).")
    return saida


def _dict_para_provedor(dados: dict, *, personalizado: bool, origem: str) -> base.Provedor:
    return base.Provedor(
        id=dados["id"],
        nome=str(dados["nome"]).strip(),
        protocolo=dados["protocolo"],
        base_url=dados.get("base_url", ""),
        nuvem=bool(dados.get("nuvem", True)),
        descricao=dados.get("descricao", ""),
        auth=dict(dados.get("auth") or {"tipo": "bearer"}),
        cabecalhos=dict(dados.get("cabecalhos") or {}),
        modelos=dict(dados.get("modelos") or {}),
        capacidades=dict(dados.get("capacidades") or base.CAPACIDADES_PADRAO),
        extras=dict(dados.get("extras") or {}),
        compat=dict(dados.get("compat") or {}),
        cli=dict(dados.get("cli") or {}),
        chave_url=dados.get("chave_url", ""),
        oauth=dados.get("oauth", ""),
        aviso=dados.get("aviso", ""),
        experimental=bool(dados.get("experimental", False)),
        personalizado=personalizado,
        origem=origem,
    )


class Registro:

    def __init__(self, url_local: Optional[str], embutidos: dict, personalizados: dict,
                 ordem_embutidos: list, avisos: list):
        self._url_local = url_local
        self._embutidos = embutidos
        self._personalizados = personalizados
        self._ordem_embutidos = ordem_embutidos
        self.avisos = list(avisos)
        self._local: Optional[base.Provedor] = None

    def local(self) -> base.Provedor:
        if self._local is None:
            if self._url_local is None:
                raise erros.ErroConfiguracao("Este registro foi carregado só para consultar provedores, "
                                             "sem o endereço do servidor local.")
            url = self._url_local.rstrip("/") + "/v1"
            self._local = base.Provedor(
                id="local",
                nome="Modelo local (llama.cpp)",
                protocolo="openai",
                base_url=url,
                nuvem=False,
                auth={"tipo": "nenhuma"},
                capacidades={"stream": True, "tools": True, "visao": True, "rapido": True},
                compat={"enviar_modelo": False, "extras_locais": True},
                origem="sistema",
            )
        return self._local

    def obter(self, id: str) -> Optional[base.Provedor]:
        if id == "local":
            return self.local()
        if id in self._personalizados:
            return self._personalizados[id]
        return self._embutidos.get(id)

    def todos(self) -> list:
        """Sem o local: ordem do catálogo, depois personalizados por id."""
        vistos = set()
        saida = []
        for pid in self._ordem_embutidos:
            p = self._embutidos.get(pid)
            if p and pid not in vistos:
                saida.append(p)
                vistos.add(pid)
        for pid in sorted(self._personalizados):
            if pid not in vistos:
                saida.append(self._personalizados[pid])
        return saida


def _ler_json_arquivo(caminho: str, avisos: list, limite: int = _LIMITE_JSON_PROVEDOR) -> Optional[object]:
    try:
        with open(caminho, "rb") as f:
            bruto = f.read(limite + 1)
        if len(bruto) > limite:
            avisos.append(f"{caminho}: arquivo grande demais (acima de {limite // (1 << 20)} MiB); ignorado.")
            return None
        return json.loads(bruto.decode("utf-8"))
    except (OSError, json.JSONDecodeError, UnicodeDecodeError) as e:
        avisos.append(f"{caminho}: não foi possível ler o JSON ({e}).")
        return None


def carregar(config_dir: str, url_local: Optional[str] = None, catalogo_path: Optional[str] = None, *,
             incluir_personalizados: bool = True) -> Registro:
    """`url_local` é o servidor do modelo local (llama-server). Sem ele o registro só serve para
    consultar e editar provedores (ids existentes, cadastro, remoção): `local()` recusa.
    `incluir_personalizados=False` fixa destinos no catálogo distribuído (interface macOS)."""
    avisos: list = []
    if catalogo_path is None:
        catalogo_path = os.path.join(os.path.dirname(__file__), "catalogo.json")

    embutidos: dict = {}
    ordem_embutidos: list = []
    personalizados: dict = {}

    bruto = _ler_json_arquivo(catalogo_path, avisos)
    if isinstance(bruto, list):
        for i, entrada in enumerate(bruto):
            origem = f"{catalogo_path} [{i}]"
            sanit = _validar_entrada(entrada, avisos, origem)
            if sanit:
                p = _dict_para_provedor(sanit, personalizado=False, origem="embutido")
                embutidos[p.id] = p
                ordem_embutidos.append(p.id)
    elif bruto is not None:
        avisos.append(f"{catalogo_path}: o catálogo deve ser uma lista de provedores.")

    prov_dir = os.path.join(config_dir, "provedores.d")
    if incluir_personalizados and os.path.isdir(prov_dir):
        for caminho in sorted(glob.glob(os.path.join(prov_dir, "*.json"))):
            conteudo = _ler_json_arquivo(caminho, avisos)
            if conteudo is None:
                continue
            entradas = conteudo if isinstance(conteudo, list) else [conteudo]
            for j, entrada in enumerate(entradas):
                origem = f"{caminho}" + (f" [{j}]" if isinstance(conteudo, list) else "")
                # Drop-in sobre embutido pode trazer só os campos que mudam
                if isinstance(entrada, dict) and entrada.get("id") in embutidos:
                    entrada = base.mesclar(
                        _provedor_para_dict(embutidos[entrada["id"]]),
                        {k: entrada[k] for k in _CAMPOS_PROVEDOR if k in entrada},
                    )
                sanit = _validar_entrada(entrada, avisos, origem)
                if not sanit:
                    continue
                pid = sanit["id"]
                if pid in embutidos:
                    mesclado = base.mesclar(_provedor_para_dict(embutidos[pid]), sanit)
                    embutidos[pid] = _dict_para_provedor(mesclado, personalizado=False, origem=embutidos[pid].origem)
                elif pid in personalizados:
                    mesclado = base.mesclar(_provedor_para_dict(personalizados[pid]), sanit)
                    personalizados[pid] = _dict_para_provedor(mesclado, personalizado=True, origem=caminho)
                else:
                    personalizados[pid] = _dict_para_provedor(sanit, personalizado=True, origem=caminho)

    return Registro(url_local, embutidos, personalizados, ordem_embutidos, avisos)


def _provedor_para_dict(p: base.Provedor) -> dict:
    return {
        "id": p.id,
        "nome": p.nome,
        "protocolo": p.protocolo,
        "base_url": p.base_url,
        "nuvem": p.nuvem,
        "descricao": p.descricao,
        "auth": p.auth,
        "cabecalhos": p.cabecalhos,
        "modelos": p.modelos,
        "capacidades": p.capacidades,
        "extras": p.extras,
        "compat": p.compat,
        "cli": p.cli,
        "chave_url": p.chave_url,
        "oauth": p.oauth,
        "aviso": p.aviso,
        "experimental": p.experimental,
    }


def parse_ref(valor: str, registro: Registro) -> base.Alvo:
    if not valor or not str(valor).strip():
        return base.Alvo(registro.local(), "")
    valor = str(valor).strip()
    if valor[0] in "/~" or valor.startswith("."):
        return base.Alvo(registro.local(), os.path.expanduser(valor))
    m = _REF_PROVEDOR.match(valor)
    if m:
        prefixo, resto = m.group(1), m.group(2).strip()
        if prefixo == "local":
            return base.Alvo(registro.local(), resto)
        provedor = registro.obter(prefixo)
        if provedor is None:
            raise erros.ErroConfiguracao(
                f"O provedor '{prefixo}' não existe "
                "(veja Configurações → Inteligência artificial → Nuvem e assinaturas).")
        partes = [p.strip() for p in resto.split("|") if p.strip()]
        if not partes:
            raise erros.ErroConfiguracao(
                f"Referência de modelo vazia para o provedor '{prefixo}'.")
        return base.Alvo(provedor, partes[0], partes[1:])
    if ":" in valor:
        prefixo, resto = valor.split(":", 1)
        pid = prefixo.strip().lower()
        if _ID_VALIDO.match(pid):
            provedor = registro.obter(pid)
            if provedor is not None:
                partes = [p.strip() for p in resto.split("|") if p.strip()]
                if not partes:
                    raise erros.ErroConfiguracao(
                        f"Referência de modelo vazia para o provedor '{pid}'.")
                return base.Alvo(provedor, partes[0], partes[1:])
    # Retrocompat: valor antigo sem ':' = caminho de modelo local
    return base.Alvo(registro.local(), os.path.expanduser(valor))


def formatar_ref(provedor_id: str, modelo: str, alternativos=()) -> str:
    if provedor_id == "local":
        return modelo or ""
    alts = "|".join(alternativos) if alternativos else ""
    corpo = modelo
    if alts:
        corpo = f"{modelo}|{alts}" if modelo else alts
    return f"{provedor_id}:{corpo}"


def adicionar_personalizado(config_dir: str, dados: dict) -> base.Provedor:
    nome = (dados.get("nome") or "").strip()
    if not nome:
        raise erros.ErroConfiguracao("Informe o nome do provedor.")
    pid = (dados.get("id") or _slug(nome)).strip().lower()
    if not _ID_VALIDO.match(pid):
        raise erros.ErroConfiguracao(f"O id '{pid}' não é válido.")
    if pid == "local":
        raise erros.ErroConfiguracao("O id 'local' é reservado.")
    protocolo = dados.get("protocolo") or "openai"
    base_url = (dados.get("base_url") or "").strip()
    if protocolo in ("openai", "anthropic"):
        if not base_url:
            raise erros.ErroConfiguracao("Informe o endereço do provedor (https://… ou http://localhost…).")
        # Com o nome digitado, a mensagem de erro fala do provedor certo ("Casa precisa de https…").
        rede.validar_url(base_url, SimpleNamespace(nome=nome, id=None))
    precisa = dados.get("precisa_chave", True)
    auth = {"tipo": "bearer"} if precisa else {"tipo": "nenhuma"}

    # Recarrega só para checar ids embutidos/personalizados existentes
    reg = carregar(config_dir)
    if reg.obter(pid) is not None:
        raise erros.ErroConfiguracao(f"Já existe um provedor com o id '{pid}'.")

    registro_dict = {
        "id": pid,
        "nome": nome,
        "protocolo": protocolo,
        "base_url": base_url,
        "auth": auth,
        "modelos": {
            "fonte": {"metodo": "GET", "caminho": "/models"},
            "formato": "openai",
        },
        "capacidades": {"stream": True, "tools": True, "visao": False, "rapido": True},
        "nuvem": _inferir_nuvem({"protocolo": protocolo, "base_url": base_url}),
    }

    prov_dir = os.path.join(config_dir, "provedores.d")
    os.makedirs(prov_dir, exist_ok=True)
    destino = os.path.join(prov_dir, f"{pid}.json")
    fd, tmp = tempfile.mkstemp(dir=prov_dir, suffix=".tmp")
    try:
        with os.fdopen(fd, "w", encoding="utf-8") as f:
            json.dump(registro_dict, f, ensure_ascii=False, indent=2)
            f.write("\n")
        os.replace(tmp, destino)
    except Exception:
        try:
            os.unlink(tmp)
        except OSError:
            pass
        raise

    return _dict_para_provedor(registro_dict, personalizado=True, origem=destino)


def remover_personalizado(config_dir: str, id: str) -> None:
    if id == "local":
        raise erros.ErroConfiguracao("O provedor 'local' é embutido e não pode ser removido.")
    reg = carregar(config_dir)
    p = reg.obter(id)
    if p is None:
        raise erros.ErroConfiguracao(f"O provedor '{id}' não existe.")
    if not p.personalizado:
        raise erros.ErroConfiguracao(f"O provedor '{id}' é embutido e não pode ser removido.")
    caminho = os.path.join(config_dir, "provedores.d", f"{id}.json")
    if not os.path.isfile(caminho):
        raise erros.ErroConfiguracao(f"Arquivo do provedor '{id}' não encontrado.")
    os.unlink(caminho)

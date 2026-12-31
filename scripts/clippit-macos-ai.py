#!/usr/bin/env python3
"""Ponte JSON por stdin/stdout: usa provedores existentes, sem servidor HTTP ou dependências GNOME."""

from __future__ import annotations

import ipaddress
import json
import os
from pathlib import Path
import sys
import urllib.parse

# -I remove a pasta do script; somente o pacote distribuído junto entra no caminho.
sys.path.insert(0, str(Path(__file__).resolve().parent))
from clippit_ia import base, cliente, erros, rede, registro  # noqa: E402
from clippit_ia.textos import TRANSFORMS as SHARED_TRANSFORMS  # noqa: E402

MAX_REQUEST = 512 * 1024
MAX_TEXT = 256 * 1024
PROVIDERS = frozenset({"mac-local", "openai", "anthropic", "openrouter", "gemini"})
TRANSFORMS = {**SHARED_TRANSFORMS,
              "corrigir": "Corrija ortografia e gramática, preservando idioma, sentido e formato. Só o texto corrigido."}


def text(value, name, limit=MAX_TEXT):
    if not isinstance(value, str) or not value.strip() or len(value.encode("utf-8")) > limit:
        raise ValueError(f"{name} vazio ou acima do limite.")
    return value


class RequestSecret:
    """A chave vem do Keychain pelo pipe privado, nunca por argumentos, ambiente ou arquivo."""

    def __init__(self, provider, key):
        if not isinstance(key, str) or len(key) > 4096 or any(c in key for c in "\r\n\0"):
            raise ValueError("Chave inválida.")
        self.provider = provider
        self.key = key.strip()

    def ler(self, provider):
        return self.key if provider.id == self.provider else None


class RequestClient(cliente.Cliente):
    def __init__(self, catalog, *args):
        self._catalog = catalog
        super().__init__(*args)

    def recarregar_registro(self):
        self._assinatura = ()
        self._registro = self._catalog

    def _assinatura_registro(self):
        return ()


def complete(payload, *, client_factory=RequestClient):
    if not isinstance(payload, dict):
        raise ValueError("Pedido deve ser um objeto JSON.")
    provider = payload.get("provider")
    if provider not in PROVIDERS:
        raise ValueError("Provedor não suportado nesta interface.")
    model = text(payload.get("model"), "Modelo", 200).strip()
    if "|" in model or any(c in model for c in "\r\n\0"):
        raise ValueError("Escolha somente um modelo.")
    cloud = payload.get("cloud", False)
    if not isinstance(cloud, bool):
        raise ValueError("Consentimento de nuvem inválido.")
    if provider != "mac-local" and not cloud:
        raise ValueError("Nuvem desligada. Ative somente se aceitar enviar o texto ao provedor.")
    action = payload.get("action", "chat")
    task = "chat" if action == "chat" else "acoes"
    if action == "chat":
        history = payload.get("messages")
        if not isinstance(history, list) or not 1 <= len(history) <= 60:
            raise ValueError("Conversa deve ter entre 1 e 60 mensagens.")
        messages = [{"role": "system", "content": "Responda em português do Brasil, com clareza. "
                     "Você conversa por texto; não pode executar comandos nem acessar o computador."}]
        for message in history:
            if not isinstance(message, dict) or message.get("role") not in ("user", "assistant"):
                raise ValueError("Mensagem inválida.")
            messages.append({"role": message["role"], "content": text(message.get("content"), "Mensagem")})
        if history[-1]["role"] != "user":
            raise ValueError("A última mensagem deve ser do usuário.")
    elif action in TRANSFORMS:
        messages = [{"role": "system", "content": TRANSFORMS[action]},
                    {"role": "user", "content": text(payload.get("text"), "Texto")}]
    else:
        raise ValueError("Ação desconhecida.")
    support = Path.home() / "Library/Application Support/clippit"
    config = Path(os.environ.get("CLIPPIT_CONFIG_DIR") or support)
    state = Path(os.environ.get("CLIPPIT_DATA_DIR") or support) / "ai-state"
    cfg = {f"modelo_{task}": f"{provider}:{model}", "nuvem": str(cloud).lower(),
           "nuvem_limite_dia": "500", "nuvem_fallback_local": "false",
           "openrouter_negar_coleta": "true"}
    # O registro embutido não lê provedores.d: esta interface só envia aos destinos exibidos.
    catalog = registro.carregar(str(config), incluir_personalizados=False)
    if provider == "mac-local":
        endpoint = text(payload.get("endpoint"), "Endereço local", 2048).rstrip("/")
        rede.validar_url(endpoint)
        parts = urllib.parse.urlsplit(endpoint)
        try:
            loopback = ipaddress.ip_address(parts.hostname).is_loopback
        except ValueError:
            loopback = parts.hostname == "localhost"
        if not loopback or parts.query or parts.fragment:
            raise ValueError("Servidor local deve usar localhost ou IP de loopback, sem query/fragmento.")
        catalog._personalizados[provider] = base.Provedor(
            id=provider, nome="Servidor local", protocolo="openai", base_url=endpoint,
            nuvem=False, auth={"tipo": "nenhuma"})
    client = client_factory(catalog, str(config), str(state), str(state / "cache"), None, lambda: cfg)
    client.segredos = RequestSecret(provider, payload.get("key", ""))
    result = client.completar(task, {"messages": messages, "max_tokens": 2048},
                              stream=False, timeout=90)
    content = result.get("content", "")
    text(content, "Resposta")
    return {"ok": True, "text": content}


def main():
    payload = {}
    try:
        raw = sys.stdin.buffer.read(MAX_REQUEST + 1)
        if len(raw) > MAX_REQUEST:
            raise ValueError("Pedido acima de 512 KiB.")
        payload = json.loads(raw)
        result = complete(payload)
    except (ValueError, TypeError, erros.ErroProvedor) as error:
        key = payload.get("key", "") if isinstance(payload, dict) else ""
        if not isinstance(key, str):
            key = ""
        result = {"ok": False, "error": rede.redigir(str(error), key)[:1000]}
    except Exception:
        # Nunca devolver traceback, texto enviado ou credenciais ao log do aplicativo.
        result = {"ok": False, "error": "Falha no backend de IA. Confira Python 3.9+ e configuração do provedor."}
    sys.stdout.write(json.dumps(result, ensure_ascii=False) + "\n")


if __name__ == "__main__":
    main()

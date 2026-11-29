"""Texto final e ao vivo das mensagens do agente (Codex: phase no item, não no delta)."""

from __future__ import annotations

from typing import Optional


def _norm_phase(phase) -> Optional[str]:
    if phase is None:
        return None
    return str(phase).lower().replace("-", "_")


class GestorMensagensAgente:
    def __init__(self) -> None:
        self._por_id: dict = {}
        self._ordem: list = []
        self._vivo_id: Optional[str] = None
        self.texto_vivo: str = ""

    def item_iniciado(self, item_id: str, *, phase=None, text: str = "") -> None:
        if not item_id:
            return
        if item_id not in self._por_id:
            self._ordem.append(item_id)
        atual = self._por_id.get(item_id, {"text": "", "phase": None})
        if phase is not None:
            atual["phase"] = _norm_phase(phase)
        if text:
            atual["text"] = text
        self._por_id[item_id] = atual

    def delta(self, item_id: str, trecho: str) -> str:
        if not item_id:
            item_id = "_sem_id"
        if item_id not in self._por_id:
            self._ordem.append(item_id)
            self._por_id[item_id] = {"text": "", "phase": None}
        if self._vivo_id != item_id:
            self._vivo_id = item_id
            self.texto_vivo = ""
        self._por_id[item_id]["text"] += trecho
        self.texto_vivo += trecho
        return self.texto_vivo

    def item_concluido(self, item_id: str, *, text: str = "", phase=None) -> None:
        if not item_id:
            return
        if item_id not in self._por_id:
            self._ordem.append(item_id)
            self._por_id[item_id] = {"text": "", "phase": None}
        if text:
            self._por_id[item_id]["text"] = text
        if phase is not None:
            self._por_id[item_id]["phase"] = _norm_phase(phase)

    def texto_final(self) -> str:
        nao_comentario: list = []
        todas: list = []
        for iid in self._ordem:
            m = self._por_id.get(iid) or {}
            txt = (m.get("text") or "").strip()
            if not txt:
                continue
            todas.append(txt)
            ph = m.get("phase")
            if ph is None or ph != "commentary":
                nao_comentario.append(txt)
        if nao_comentario:
            return nao_comentario[-1]
        if todas:
            return todas[-1]
        return ""
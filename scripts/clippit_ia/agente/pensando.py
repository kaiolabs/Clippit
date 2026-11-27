"""Quando o chat mostra “pensando” ao vivo (igual ao agente local do Clippit)."""


class ControlePensando:
  """True do início do turno até o primeiro texto ou passo; de novo após ferramenta concluir."""

  def __init__(self) -> None:
      self.ativo = True

  def inicio_turno(self) -> None:
      self.ativo = True

  def texto_chegou(self) -> None:
      self.ativo = False

  def ferramenta_iniciou(self) -> None:
      self.ativo = False

  def ferramenta_concluiu(self) -> None:
      self.ativo = True

  def aplicar(self, efeito) -> bool:
      mudou = False
      if efeito.ferramenta_iniciou:
          self.ferramenta_iniciou()
          mudou = True
      if efeito.ferramenta_concluiu:
          self.ferramenta_concluiu()
          mudou = True
      if efeito.texto_vivo is not None:
          self.texto_chegou()
          mudou = True
      if efeito.pensando is not None:
          self.ativo = efeito.pensando
          mudou = True
      return mudou
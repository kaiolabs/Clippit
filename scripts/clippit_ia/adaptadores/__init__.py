"""Adaptadores por protocolo. Cada módulo desta pasta registra o seu com @base.adaptador("...").

Achar os módulos pela pasta deixa um protocolo novo ser só um arquivo novo aqui.
"""

import importlib
import pkgutil

for _modulo in pkgutil.iter_modules(__path__):
    importlib.import_module(f"{__name__}.{_modulo.name}")

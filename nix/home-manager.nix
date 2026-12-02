self:
{
  config,
  lib,
  pkgs,
  ...
}:

let
  cfg = config.programs.clippit;
  inherit (lib) mkOption mkEnableOption types;

  defaultPackage = self.packages.${pkgs.stdenv.hostPlatform.system}.default;

  confValue = types.oneOf [
    types.bool
    types.int
    types.float
    types.str
    (types.listOf types.str)
  ];

  tomlFormat = pkgs.formats.toml { };
  jsonFormat = pkgs.formats.json { };

  knownKeys = builtins.fromJSON (builtins.readFile ./known-keys.json);

  leafPaths =
    prefix: attrs:
    lib.concatLists (
      lib.mapAttrsToList (
        name: value:
        let
          path = prefix ++ [ name ];
        in
        if lib.isAttrs value then leafPaths path value else [ (lib.concatStringsSep "." path) ]
      ) attrs
    );

  unknownKeys =
    known: keys: lib.filter (key: !(lib.elem key known)) keys;

  unknownSettings = unknownKeys knownKeys.corretor (lib.attrNames cfg.settings);
  unknownHistorySettings = unknownKeys knownKeys.config (leafPaths [ ] cfg.historySettings);

  apiKeyInSettings = lib.filter (
    k:
    k == "brave_api_key"
    || k == "api_key"
    || lib.hasSuffix "_api_key" k
    || lib.hasSuffix "_API_KEY" k
  ) (lib.attrNames cfg.settings);

  # A provider drop-in is copied as JSON into the world-readable /nix/store, so it may point at a
  # secret (`auth.arquivo` = path of an agenix/sops file, `auth.env` = name of an environment
  # variable) but never carry one. Reported: any attribute named like a secret, and any string
  # shaped like the keys the providers hand out (sk-..., gsk_..., AIza...).
  secretFieldNames = [
    "chave"
    "key"
    "api_key"
    "apikey"
    "api-key"
    "x-api-key"
    "x-goog-api-key"
    "token"
    "access_token"
    "secret"
    "client_secret"
    "senha"
    "password"
    "authorization"
    "proxy-authorization"
  ];

  looksLikeKey =
    value:
    lib.isString value
    && builtins.match "(.*[^A-Za-z0-9])?(sk-|gsk_|xai-|pplx-|AIza)[A-Za-z0-9_-]{8,}.*" value != null;

  inlineSecrets =
    prefix: attrs:
    lib.concatLists (
      lib.mapAttrsToList (
        name: value:
        let
          path = prefix ++ [ name ];
        in
        if lib.elem (lib.toLower name) secretFieldNames || looksLikeKey value then
          [ (lib.concatStringsSep "." path) ]
        else if lib.isAttrs value then
          inlineSecrets path value
        else
          [ ]
      ) attrs
    );

  secretsInProviders = lib.concatLists (
    lib.mapAttrsToList (id: body: inlineSecrets [ id ] body) cfg.providers
  );

  plan = pkgs.writeText "clippit-settings.json" (
    builtins.toJSON {
      inherit (cfg) settings historySettings;
      freeAltSpace = cfg.freeAltSpace;
      extension = if cfg.gnomeExtension then cfg.package.passthru.extensionUuid else null;
      historyShortcut =
        if cfg.historyShortcut == null then
          null
        else
          {
            # The profile path survives updates; a store path would go stale.
            command = "${config.home.profileDirectory}/bin/clippit-historico";
            binding = cfg.historyShortcut;
          };
      dconf = lib.getExe pkgs.dconf;
      systemctl = "${pkgs.systemd}/bin/systemctl";
    }
  );

  python = pkgs.python3.withPackages (ps: [ ps.tomli-w ]);

  # systemd's PATH for user services does not include the user's profile, and
  # the doctor needs gnome-extensions, systemctl and gsettings from there.
  servicePath = lib.concatStringsSep ":" [
    "${config.home.profileDirectory}/bin"
    "/run/current-system/sw/bin"
    "/usr/local/bin"
    "/usr/bin"
    "/bin"
  ];
in
{
  options.programs.clippit = {
    enable = mkEnableOption "Clippit, the clipboard history, launcher and local AI for GNOME";

    package = mkOption {
      type = types.package;
      default = defaultPackage;
      defaultText = lib.literalExpression "clippit.packages.\${system}.default";
      example = lib.literalExpression ''
        clippit.packages.''${system}.default.override {
          llama-cpp = pkgs.llama-cpp.override { vulkanSupport = true; };
        }
      '';
      description = "The Clippit package. Override `llama-cpp` for a GPU build of the AI, or set `withAI = false`.";
    };

    quickshell = mkOption {
      type = types.bool;
      default = false;
      description = ''
        Run the Quickshell interface (`clippit-shell`) instead of the GNOME extension, for Hyprland,
        Sway, niri and other wlroots-style compositors: launcher, spell checker next to the cursor,
        reply assistant and AI chat. It registers its own shortcuts with Hyprland and Sway. The
        compositor must export WAYLAND_DISPLAY (and HYPRLAND_INSTANCE_SIGNATURE) to systemd.
        On a GNOME-only install, set `package = pkgs.clippit.override { withQuickshell = false; }` to leave
        Quickshell (and Qt) out of the closure.
      '';
    };

    gnomeExtension = mkOption {
      type = types.bool;
      default = true;
      description = ''
        Turn on the GNOME Shell extension (launcher, spell checker, AI). It is added to
        `org.gnome.shell.enabled-extensions` without touching the other extensions.
      '';
    };

    historyShortcut = mkOption {
      type = types.nullOr types.str;
      default = "<Alt>c";
      description = "GNOME shortcut that opens the history. `null` leaves the GNOME shortcuts alone.";
    };

    freeAltSpace = mkOption {
      type = types.bool;
      default = true;
      description = "Free Alt+Space (GNOME's window menu) for the launcher.";
    };

    popupAutostart = mkOption {
      type = types.bool;
      default = true;
      description = "Start the history popup hidden at login, so Alt+C opens instantly.";
    };

    doctor = mkOption {
      type = types.bool;
      default = true;
      description = "Run `clippit-doutor` every 2 minutes to find and fix problems.";
    };

    settings = mkOption {
      type = types.attrsOf confValue;
      default = { };
      example = lib.literalExpression ''
        {
          device = "auto";
          ia_doutor = false;
          nomes = [ "Maria Silva" "Maria" ];
          atalho_ia = "<Super>i";
        }
      '';
      description = ''
        Keys of `~/.config/clippit/corretor.conf`: AI, models, spell checker and shortcuts.
        Every key is listed in `docs/configuration.md`. Lists become comma-separated values.
        Only these keys are written; what you change in the settings app stays, except these
        keys, which go back to the Nix value on the next `home-manager switch`.
      '';
    };

    historySettings = mkOption {
      inherit (tomlFormat) type;
      default = { };
      example = lib.literalExpression ''
        {
          general.max_history_items = 500;
          features.enable_ocr = false;
          ui.language = "pt";
        }
      '';
      description = ''
        Keys of `~/.config/clippit/config.toml`: history, privacy, OCR and language
        (see `docs/configuration.md`). Merged into the file the same way as `settings`;
        the daemon restarts when they change.
      '';
    };

    providers = mkOption {
      type = types.attrsOf (
        types.submodule {
          freeformType = jsonFormat.type;
        }
      );
      default = { };
      example = lib.literalExpression ''
        {
          meu-openai-compat = {
            nome = "Servidor interno";
            protocolo = "openai";
            base_url = "https://ia.interno.exemplo/v1";
            auth = {
              tipo = "bearer";
              arquivo = config.age.secrets.clippit_ia_interno.path;
            };
          };
        }
      '';
      description = ''
        Drop-in provider definitions under `~/.config/clippit/provedores.d/<name>.json`.
        Each attribute name becomes the provider `id` in the JSON file (overriding any `id`
        inside the value). Use this for OpenAI-compatible servers on your network: point
        `auth.arquivo` at an agenix or sops secret path so the API key never enters the Nix
        store (only the file path is stored). Keys themselves belong in the system keyring (GNOME
        Keyring, KWallet…), that file, or `~/.config/clippit/segredos/` — never in
        `programs.clippit.settings`.
        The evaluation fails if a provider carries a key inline (an attribute named like
        `token`, `key` or `authorization`, or a string shaped like `sk-...`).
        See `docs/configuration.md` (AI providers).
      '';
    };
  };

  config = lib.mkIf cfg.enable {
    assertions = [
      {
        assertion = unknownSettings == [ ];
        message = "programs.clippit.settings: unknown keys ${lib.concatStringsSep ", " unknownSettings} (see docs/configuration.md).";
      }
      {
        assertion = unknownHistorySettings == [ ];
        message = "programs.clippit.historySettings: unknown keys ${lib.concatStringsSep ", " unknownHistorySettings} (see docs/configuration.md).";
      }
      {
        assertion = lib.all (v: !(lib.isString v) || !(lib.hasInfix "#" v)) (lib.attrValues cfg.settings);
        message = "programs.clippit.settings: values cannot contain `#`, corretor.conf reads it as a comment.";
      }
      {
        assertion = apiKeyInSettings == [ ];
        message = ''
          programs.clippit.settings must not contain API keys (${lib.concatStringsSep ", " apiKeyInSettings}):
          they would be copied to the world-readable /nix/store. Store provider keys in the system
          keyring (Settings → Artificial intelligence → Cloud and subscriptions), in a secret file
          referenced by `auth.arquivo` in `programs.clippit.providers`, or in
          ~/.config/clippit/segredos/ after you allow it
          in the app. The Brave Search key is the same: set it in the app or in
          ~/.config/clippit/corretor.conf, not in Nix.
        '';
      }
      {
        assertion = secretsInProviders == [ ];
        message = ''
          programs.clippit.providers must not contain API keys or tokens (${lib.concatStringsSep ", " secretsInProviders}):
          they would be copied to the world-readable /nix/store. Point `auth.arquivo` at a secret
          file (agenix, sops) or `auth.env` at the name of an environment variable instead.
        '';
      }
    ];

    home.packages = [ cfg.package ];

    xdg.configFile = lib.mkMerge [
      {
        "autostart/clippit-popup.desktop" = lib.mkIf cfg.popupAutostart {
          source = "${cfg.package}/share/clippit/clippit-popup-autostart.desktop";
        };
      }
      (lib.mapAttrs' (name: body:
        lib.nameValuePair "clippit/provedores.d/${name}.json" {
          text = builtins.toJSON (body // { id = name; });
        }
      ) cfg.providers)
    ];

    systemd.user.services.clippit = {
      Unit = {
        Description = "Clippit Clipboard Manager";
        After = [ "graphical-session.target" ];
      };
      Service = {
        ExecStart = lib.getExe' cfg.package "clippit-daemon";
        Restart = "on-failure";
        RestartSec = "5s";
        Environment = [
          "RUST_LOG=info"
          "PATH=${servicePath}"
        ];
      };
      Install.WantedBy = [ "default.target" ];
    };

    systemd.user.services.clippit-shell = lib.mkIf cfg.quickshell {
      Unit = {
        Description = "Interface do Clippit (Quickshell, fora do GNOME)";
        PartOf = [ "graphical-session.target" ];
        After = [ "graphical-session.target" ];
        # Without WAYLAND_DISPLAY in the user manager the shell can only fail: do not loop.
        ConditionEnvironment = "WAYLAND_DISPLAY";
        StartLimitIntervalSec = 60;
        StartLimitBurst = 5;
      };
      Service = {
        ExecStart = lib.getExe' cfg.package "clippit-shell";
        Restart = "on-failure";
        RestartSec = "3s";
        Environment = [ "PATH=${servicePath}" ];
      };
      Install.WantedBy = [ "graphical-session.target" ];
    };

    systemd.user.services.clippit-doutor = lib.mkIf cfg.doctor {
      Unit.Description = "Doutor do Clippit (acha e corrige problemas do Clippit)";
      Service = {
        Type = "oneshot";
        ExecStart = lib.getExe' cfg.package "clippit-doutor";
        Nice = 10;
        TimeoutStartSec = 300;
        Environment = [ "PATH=${servicePath}" ];
      };
    };

    systemd.user.timers.clippit-doutor = lib.mkIf cfg.doctor {
      Unit.Description = "Roda o doutor do Clippit a cada 2 minutos";
      Timer = {
        OnStartupSec = "90s";
        OnUnitActiveSec = "2min";
        AccuracySec = "15s";
      };
      Install.WantedBy = [ "timers.target" ];
    };

    home.activation.clippit = lib.hm.dag.entryAfter [ "writeBoundary" "dconfSettings" ] ''
      run ${python.interpreter} ${./apply-settings.py} ${plan}
    '';
  };
}

{
  description = "scoretk — boîte à outils de conversion de partitions (MuseScore, MusicXML, LilyPond, ABC, MIDI), bibliothèque portable (wasm32, Android, iOS) et CLI";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    flake-utils.url = "github:numtide/flake-utils";
    rust-overlay = {
      url = "github:oxalica/rust-overlay";
      inputs.nixpkgs.follows = "nixpkgs";
    };
    # crane est une librairie pure (mkLib pkgs), elle n'a pas d'entrée nixpkgs
    # à faire suivre.
    crane.url = "github:ipetkov/crane";
  };

  outputs = {
    self,
    nixpkgs,
    flake-utils,
    rust-overlay,
    crane,
  }:
    flake-utils.lib.eachDefaultSystem (
      system: let
        # Instance nixpkgs « normale » : rien d'unfree n'y entre, donc le
        # shell par défaut reste utilisable sans accepter de licence.
        pkgs = import nixpkgs {
          inherit system;
          overlays = [(import rust-overlay)];
        };

        # Instance distincte pour Android : le SDK et le NDK sont marqués
        # unfree et exigent l'acceptation explicite de leur licence.
        pkgsAndroid = import nixpkgs {
          inherit system;
          config = {
            allowUnfree = true;
            android_sdk.accept_license = true;
          };
          overlays = [(import rust-overlay)];
        };

        # La toolchain vient de rust-toolchain.toml : une seule source de
        # vérité pour le channel, les composants et les cibles.
        rustToolchain = pkgs.rust-bin.fromRustupToolchainFile ./rust-toolchain.toml;
        # Le shell Android a sa propre toolchain, construite dans l'instance
        # nixpkgs qui fournit aussi le SDK/NDK. rust-toolchain.toml déclare
        # les quatre cibles Android : leur std est ainsi fournie par Nix,
        # sans rustup ni ~/.cargo, y compris sur un runner CI.
        androidRustToolchain = pkgsAndroid.rust-bin.fromRustupToolchainFile ./rust-toolchain.toml;
        craneLib = (crane.mkLib pkgs).overrideToolchain rustToolchain;

        # cleanCargoSource ne garde que ce qui influence la compilation Cargo
        # (.rs, *.toml, Cargo.lock, .cargo/config, plus les répertoires) : pas
        # besoin de reconstruire quand la doc change. Il faut y ajouter toutes
        # les données de test, quelle que soit leur extension :
        # - `tests/corpus/` (.mscx/.mscz/.musicxml/.ly/.abc/.mid/.gabc), lu par les
        #   tests d'intégration via CARGO_MANIFEST_DIR/../../tests/corpus ;
        # - les fixtures sous `crates/*/tests/` (.mscx, .ly, …), lues à la
        #   compilation par include_str! (section_pause_jump.mscx) ou à
        #   l'exécution via CARGO_MANIFEST_DIR (scheme_variants/*.ly).
        # Sans elles, le check `tests` échoue (« No such file or directory »),
        # crane ne conservant que le répertoire vide.
        # buildDepsOnly n'est pas alourdi par ces données : crane y remplace
        # les sources par un dummy src, donc les dépendances ne sont pas
        # recompilées quand elles changent. Le filtre reste limité aux deux
        # arborescences de test : aucun élargissement aux données non test.
        isTestData = path:
          let
            p = toString path;
          in
          pkgs.lib.hasPrefix (toString ./tests/corpus + "/") p
          || (
            pkgs.lib.hasPrefix (toString ./crates + "/") p
            && builtins.match ".*/tests/.*" p != null
          );
        src = pkgs.lib.cleanSourceWith {
          src = pkgs.lib.cleanSource ./.;
          filter = path: type: craneLib.filterCargoSources path type || isTestData path;
          name = "scoretk-source";
        };

        # Une seule source de vérité pour la version, partagée par les
        # dérivations et par le package.json du paquet navigateur.
        version = "0.1.0";

        commonArgs = {
          inherit src version;
          strictDeps = true;
          nativeBuildInputs = [pkgs.pkg-config];
          # Le Cargo.toml racine sera un manifeste de workspace (pas de
          # [package]), donc crane ne peut pas en déduire nom et version :
          # on les fixe ici. Ils ne servent qu'à nommer les dérivations.
          pname = "scoretk";
        };

        # Dépendances compilées une seule fois et partagées par la CLI et par
        # les checks (clippy, tests, wasm).
        #
        # ATTENTION : crane dérive les dépendances à partir de Cargo.lock, qui
        # n'existe pas encore dans ce dépôt (les crates sont écrites en
        # parallèle). `nix build` et `nix flake check` échoueront tant qu'il
        # manque ; `nix develop` et `nix flake show` fonctionnent. Dès que le
        # workspace Cargo est en place, lancer `cargo generate-lockfile` : rien
        # à changer dans les expressions ci-dessous.
        cargoArtifacts = craneLib.buildDepsOnly commonArgs;

        # Dépendances précompilées pour wasm32. Crane impose que
        # buildDepsOnly et la construction qui consomme ses artefacts aient le
        # même CARGO_BUILD_TARGET et le même CARGO_PROFILE : d'où une
        # dérivation distincte des artefacts hôte. Le profil `wasm` garde les
        # réglages de taille de l'ancien profil `release`, désormais optimisé
        # pour la CLI.
        wasmCargoArtifacts = craneLib.buildDepsOnly (commonArgs
          // {
            CARGO_BUILD_TARGET = "wasm32-unknown-unknown";
            CARGO_PROFILE = "wasm";
          });

        # --- Paquet navigateur (`nix build .#wasm`) ----------------------
        #
        # Compilation wasm32 de l'enveloppe de la façade (crate scoretk-wasm)
        # avec les dépendances déjà compilées (wasmCargoArtifacts), puis
        # wasm-bindgen et wasm-opt. C'est le seul paquet wasm du dépôt.
        wasm32Build = craneLib.cargoBuild (commonArgs
          // {
            cargoArtifacts = wasmCargoArtifacts;
            CARGO_BUILD_TARGET = "wasm32-unknown-unknown";
            CARGO_PROFILE = "wasm";
            cargoExtraArgs = "--locked -p scoretk-wasm";
            doCheck = false;
            doInstallCargoArtifacts = false;
            installPhaseCommand = ''
              mkdir -p $out
              cp target/wasm32-unknown-unknown/wasm/scoretk_wasm.wasm $out/
            '';
          });

        # Variante optionnelle avec la gravure (feature `engrave`). Le paquet
        # principal garde la façade de conversion seule : cantus ne télécharge
        # ce second module que quand l'engravement est demandé.
        wasmEngraveBuild = craneLib.cargoBuild (commonArgs
          // {
            cargoArtifacts = wasmCargoArtifacts;
            CARGO_BUILD_TARGET = "wasm32-unknown-unknown";
            CARGO_PROFILE = "wasm";
            cargoExtraArgs = "--locked -p scoretk-wasm --features engrave";
            doCheck = false;
            doInstallCargoArtifacts = false;
            installPhaseCommand = ''
              mkdir -p $out
              cp target/wasm32-unknown-unknown/wasm/scoretk_wasm.wasm $out/scoretk_engrave.wasm
            '';
          });

        wasmPackageJson = pkgs.writeText "scoretk-package.json" (builtins.toJSON {
          name = "scoretk";
          inherit version;
          description = "Conversion de partitions (MuseScore, MusicXML, LilyPond, ABC, MIDI) dans le navigateur, WebAssembly";
          license = "GPL-3.0-only";
          repository = {
            type = "git";
            url = "https://github.com/jperon/scoretk";
          };
          type = "module";
          main = "./esm/scoretk_wasm.js";
          types = "./esm/scoretk_wasm.d.ts";
          exports = {
            "." = {
              types = "./esm/scoretk_wasm.d.ts";
              default = "./esm/scoretk_wasm.js";
            };
            "./classic/scoretk.js" = "./classic/scoretk.js";
            "./classic/scoretk-engrave.js" = "./classic/scoretk-engrave.js";
            "./classic/*" = "./classic/*";
            "./package.json" = "./package.json";
          };
          files = ["esm" "classic" "README.md" "LICENSE" "NOTICE"];
          sideEffects = ["./classic/scoretk.js"];
        });

        wasmLicenseBanner = pkgs.writeText "scoretk-wasm-license-banner.js" ''
          /*! @license GPL-3.0-only — scoretk (façade multi-formats, WebAssembly)
           * Copyright (C) 2026 jperon
           * Portage de MuseScore Studio, Copyright (C) MuseScore Limited and others,
           * modifié (réécrit en Rust) en 2026.
           * source : https://github.com/jperon/scoretk
           * Distribué SANS AUCUNE GARANTIE ; licence complète dans LICENSE.
           */
        '';

        wasm = pkgs.runCommand "scoretk-wasm-${version}" {
          nativeBuildInputs = [pkgs.wasm-bindgen-cli pkgs.binaryen pkgs.gzip];
        } ''
          mkdir -p $out/esm $out/classic $out/fonts

          wasm-bindgen --target web \
            --out-dir $out/esm --out-name scoretk_wasm \
            ${wasm32Build}/scoretk_wasm.wasm

          wasm-bindgen --target no-modules \
            --out-dir $out/classic --out-name scoretk_wasm \
            ${wasm32Build}/scoretk_wasm.wasm

          # Module optionnel : mêmes API de conversion + gravure, noms préfixés.
          wasm-bindgen --target web \
            --out-dir $out/esm --out-name scoretk_engrave \
            ${wasmEngraveBuild}/scoretk_engrave.wasm
          wasm-bindgen --target no-modules \
            --out-dir $out/classic --out-name scoretk_engrave \
            ${wasmEngraveBuild}/scoretk_engrave.wasm

          for module in $out/esm/scoretk_wasm_bg.wasm $out/classic/scoretk_wasm_bg.wasm \
                        $out/esm/scoretk_engrave_bg.wasm $out/classic/scoretk_engrave_bg.wasm; do
            echo "avant wasm-opt : $(stat -c%s "$module") octets ($module)"
            wasm-opt -Oz --strip-debug --converge "$module" -o "$module.opt"
            mv "$module.opt" "$module"
          done

          raw=$(stat -c%s $out/esm/scoretk_wasm_bg.wasm)
          gz=$(gzip -9 -c $out/esm/scoretk_wasm_bg.wasm | wc -c)
          echo "scoretk : $raw octets ($gz octets gzip)"
          echo "$raw octets ($gz gzip)" > $out/SIZE
          raw_engrave=$(stat -c%s $out/esm/scoretk_engrave_bg.wasm)
          gz_engrave=$(gzip -9 -c $out/esm/scoretk_engrave_bg.wasm | wc -c)
          echo "scoretk-engrave : $raw_engrave octets ($gz_engrave octets gzip)"
          echo "$raw_engrave octets ($gz_engrave gzip)" >> $out/SIZE

          install -m 0644 ${./crates/scoretk-wasm/pkg/classic/scoretk.js} \
            $out/classic/scoretk.js
          install -m 0644 ${./crates/scoretk-wasm/pkg/classic/scoretk-engrave.js} \
            $out/classic/scoretk-engrave.js

          for module in $out/esm/scoretk_wasm.js $out/classic/scoretk_wasm.js \
                        $out/esm/scoretk_engrave.js $out/classic/scoretk_engrave.js; do
            cat ${wasmLicenseBanner} "$module" > "$module.banner"
            mv "$module.banner" "$module"
          done

          # The engraving backend now emits real SVG <text> runs in Edwin.
          # Ship the OFL-licensed Roman/Bold binaries so a consumer can serve
          # them via @font-face; the LICENSE and font log travel with them.
          for font in Edwin-Roman.otf Edwin-Bold.otf LICENSE.txt README.md FONTLOG.txt; do
            install -m 0644 ${./crates/scoretk-smufl/fonts/edwin}/$font $out/fonts/$font
          done

          install -m 0644 ${wasmPackageJson} $out/package.json
          install -m 0644 ${./crates/scoretk-wasm/pkg/README.md} $out/README.md
          install -m 0644 ${./LICENSE} $out/LICENSE
          install -m 0644 ${./NOTICE} $out/NOTICE
        '';

        wasmNodeSmoke = pkgs.runCommand "scoretk-wasm-node-smoke" {
          nativeBuildInputs = [pkgs.nodejs];
        } ''
          export SCORETK_PKG_DIR=${wasm}
          export SCORETK_CORPUS=${./tests/corpus}
          node ${./crates/scoretk-wasm/tests/node-smoke.mjs}
          touch $out
        '';

        # La toolchain est passée en argument : le shell Android utilise
        # celle qui contient la std des quatre cibles Android.
        sharedDevTools = toolchain: with pkgs; [
          toolchain
          cargo-ndk
          wasm-pack
          wasm-bindgen-cli
          binaryen
          cargo-nextest
          pkg-config
        ];

        androidPackages = pkgsAndroid.androidenv.composeAndroidPackages {
          # Versions « latest » du dépôt androidenv : pas de version figée à
          # maintenir quand Google publie un nouveau NDK.
          includeNDK = true;
          includeEmulator = false;
          includeSystemImages = false;
          includeSources = false;
        };
        androidSdk = androidPackages.androidsdk;
      in {
        devShells.default = pkgs.mkShell {
          packages = sharedDevTools rustToolchain;
          # Pour rust-analyzer : les sources de la bibliothèque standard.
          RUST_SRC_PATH = "${rustToolchain}/lib/rustlib/src/rust/library";
          # Active le hook versionné dès l'entrée dans le shell, sans écrire
          # quoi que ce soit hors dépôt (§ 9 de docs/agents/developpement.md).
          shellHook = ''
            if git rev-parse --is-inside-work-tree >/dev/null 2>&1; then
              git config core.hooksPath .githooks
            fi
          '';
        };

        # Shell Android : même outillage, avec la toolchain Nix qui contient
        # les quatre cibles Android, le SDK/NDK et les variables que
        # cargo-ndk attend.
        devShells.android = pkgsAndroid.mkShell {
          packages = sharedDevTools androidRustToolchain ++ [androidSdk];
          RUST_SRC_PATH = "${androidRustToolchain}/lib/rustlib/src/rust/library";
          ANDROID_HOME = "${androidSdk}/libexec/android-sdk";
          ANDROID_SDK_ROOT = "${androidSdk}/libexec/android-sdk";
          # cargo-ndk attend la racine du NDK (contenant toolchains/llvm/...).
          ANDROID_NDK_HOME = "${androidSdk}/libexec/android-sdk/ndk-bundle";
          ANDROID_NDK_ROOT = "${androidSdk}/libexec/android-sdk/ndk-bundle";
          NDK_HOME = "${androidSdk}/libexec/android-sdk/ndk-bundle";
          # RUSTC/CARGO explicites : un environnement CI peut définir ces
          # variables pour un rustup sans cibles Android. Forcer les chemins
          # Nix garantit que ni cargo ni rustc ne sortent du shell.
          RUSTC = "${androidRustToolchain}/bin/rustc";
          CARGO = "${androidRustToolchain}/bin/cargo";
          shellHook = ''
            export PATH="${androidRustToolchain}/bin:$PATH"
            unset RUSTUP_TOOLCHAIN RUSTUP_HOME
          '';
        };

        # `nix run .` et `nix build .` utilisent exactement la même dérivation
        # que `nix build .#scoretk` (une seule construction, un seul binaire).
        packages.default = self.packages.${system}.scoretk;

        # Paquet navigateur : `nix build .#wasm` → result/{esm,classic,package.json,README.md}.
        packages.wasm = wasm;

        # Façade multi-formats et sa CLI (`nix build .#scoretk`).
        # `checks.tests` exécute déjà toute la suite : la reconstruction
        # quotidienne n'a pas à la rejouer.
        packages.scoretk = craneLib.buildPackage (commonArgs
          // {
            inherit cargoArtifacts;
            pname = "scoretk";
            cargoExtraArgs = "-p scoretk-cli";
            doCheck = false;
          });

        # `nix run .#scoretk -- entrée.mscz -o sortie.musicxml`.
        apps.scoretk = flake-utils.lib.mkApp {
          drv = self.packages.${system}.scoretk;
          name = "scoretk";
        } // {
          meta.description = "Conversion de partitions entre formats (MuseScore, MusicXML, MIDI, …)";
        };

        checks = {
          # `-D warnings` : un warning casse le check, comme en CI.
          clippy = craneLib.cargoClippy (commonArgs
            // {
              inherit cargoArtifacts;
              cargoClippyExtraArgs = "--all-targets -- -D warnings";
            });

          tests = craneLib.cargoTest (commonArgs
            // {
              inherit cargoArtifacts;
            });

          fmt = craneLib.cargoFmt commonArgs;

          # Vérifie que les licences des crates liées restent compatibles avec
          # GPL-3.0-only (docs/licences-tierces.md). crane vend les sources des
          # dépendances et pose CARGO_NET_OFFLINE : `cargo tree --offline` ne
          # fait aucun accès réseau pendant le check.
          licences = craneLib.mkCargoDerivation {
            pname = "scoretk-licences";
            inherit version;
            src = pkgs.lib.cleanSource ./.;
            cargoArtifacts = null;
            nativeBuildInputs = [pkgs.python3];
            buildPhaseCargoCommand = "python3 scripts/check-licences.py";
            doInstallCargoArtifacts = false;
            installPhaseCommand = ''
              mkdir -p $out
              cp docs/licences-tierces.md $out/
            '';
          };

          # Test Node du paquet produit par `packages.wasm` : il vérifie la
          # variante ESM telle que livrée (initSync, conversion du corpus,
          # entrée invalide).
          wasm-node-smoke = wasmNodeSmoke;

          # Test Node du module optionnel de gravure livré avec le paquet.
          wasm-node-engraving = pkgs.runCommand "scoretk-wasm-node-engraving" {
            nativeBuildInputs = [pkgs.nodejs];
          } ''
            export SCORETK_PKG_DIR=${wasm}
            export SCORETK_CORPUS=${./tests/corpus}
            node ${./crates/scoretk-wasm/tests/node-engraving.mjs}
            touch $out
          '';

          # La librairie doit au moins compiler pour wasm32 ; pas de tests ici
          # (doCheck = false) puisqu'on ne peut pas les exécuter sur cette cible.
          wasm32-unknown-unknown = craneLib.cargoBuild (commonArgs
            // {
              cargoArtifacts = wasmCargoArtifacts;
              CARGO_BUILD_TARGET = "wasm32-unknown-unknown";
              CARGO_PROFILE = "wasm";
              cargoExtraArgs = "-p scoretk-core -p scoretk-xml-common -p scoretk-mei-common -p scoretk-mei-import -p scoretk-mei-export -p scoretk-musescore-import -p scoretk-musescore-export -p scoretk-musicxml-import -p scoretk-musicxml-export -p scoretk-midi-common -p scoretk-midi-import -p scoretk-midi-export -p scoretk-lilypond-common -p scoretk-lilypond-import -p scoretk-lilypond-export -p scoretk-abc-common -p scoretk-abc-import -p scoretk-abc-export -p scoretk -p scoretk-wasm";
              doCheck = false;
            });
        };

        formatter = pkgs.nixpkgs-fmt;
      });
}

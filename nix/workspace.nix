# Every binary of this repo's Cargo workspace from one build; the packages copy theirs.
# The Spectra repos it depends on (nix/deps.nix) are Cargo git dependencies; here
# a [patch] points them at the flake's inputs (or flake.lock's revisions), so Nix
# never fetches them by git and one pin decides what the build sees.
{
    lib,
    callPackage,
    formats,
    craneLib ? callPackage ./crane.nix {},
    # Repo name -> its source tree.
    spectraDeps ? lib.genAttrs (import ./deps.nix) (n: (import ./sources.nix).${n}),
    # Test-only examples (passthru.examples).
    examples ? [],
    # The tree the tests see (the shell's has the QML of its links.txt in it).
    testSrc ? ../.,
}: let
    org = "https://github.com/spectra-org";
    cargoExtraArgs = "--locked --workspace";
    toml = formats.toml {};
    root = ../.;

    sourceFiles =
        lib.fileset.difference root
        (lib.fileset.unions [
            (lib.fileset.maybeMissing ../shell)
            (lib.fileset.maybeMissing ../qml)
            (lib.fileset.maybeMissing ../docs)
            (lib.fileset.maybeMissing ../tools)
            (lib.fileset.maybeMissing ../flake.nix)
            (lib.fileset.maybeMissing ../flake.lock)
            (lib.fileset.fileFilter (f: f.hasExt "md") root)
            (lib.fileset.difference ./. (lib.fileset.maybeMissing ./options/generated))
        ]);
    src = lib.fileset.toSource {
        inherit root;
        fileset = sourceFiles;
    };

    members = (lib.importTOML ../Cargo.toml).workspace.members;
    nameOf = dir: m: (lib.importTOML (dir + "/${m}/Cargo.toml")).package.name;
    own = map (nameOf root) members;

    # [patch."<org>/<repo>"] <crate> = { path = <its source> } for every crate of a
    # dependency that Cargo.lock has (an unused patch would change the lock).
    locked = map (p: p.name) (lib.importTOML ../Cargo.lock).package;
    patches = toml.generate "cargo-config.toml" {
        patch = lib.mapAttrs' (repo: dir:
            lib.nameValuePair "${org}/${repo}" (lib.listToAttrs (lib.filter (c: lib.elem c.name locked)
                (map (m: lib.nameValuePair (nameOf "${dir}" m) {path = "${dir}/${m}";})
                    (lib.importTOML "${dir}/Cargo.toml").workspace.members))))
        spectraDeps;
    };
    # The lock with the dependencies' git sources dropped: a patched crate has none.
    # Temporary: an unreleased pin is a git source on a local checkout (Cargo.toml's
    # [patch]); the flake's input replaces it the same way.
    local = "file:///home/jesse/Projects/Private/spectra-org/";
    lock = let
        l = lib.importTOML ../Cargo.lock;
        patched = s: lib.hasPrefix "git+${org}/" s || lib.hasPrefix "git+${local}" s;
    in
        l // {package = map (p: removeAttrs p (lib.optional (patched (p.source or "")) "source")) l.package;};
    lockFile = toml.generate "Cargo.lock" lock;
    # The dependency builds see our own crates as 0.0.0: a release bump rebuilds no third-party crate.
    depsLock = lock // {package = map (p: p // lib.optionalAttrs (lib.elem p.name own) {version = "0.0.0";}) lock.package;};
    patchConfig = ''
        mkdir -p .cargo
        cp ${patches} .cargo/config.toml
    '';

    commonArgs = {
        pname = "spectra-workspace";
        version = "0.0.0";
        inherit src;
        strictDeps = true;
        inherit cargoExtraArgs;
        cargoVendorDir = craneLib.vendorCargoDeps {cargoLockParsed = lock;};
        postPatch = patchConfig + "cp ${lockFile} Cargo.lock\n";
    };
    dummySrc = craneLib.mkDummySrc {
        src = lib.fileset.toSource {
            inherit root;
            fileset = lib.fileset.difference sourceFiles ../Cargo.lock;
        };
        cargoLock = toml.generate "Cargo.lock" depsLock;
        cleanCargoTomlFilter = path: craneLib.filters.cargoTomlDefault path && path != ["package" "version"];
    };
    depsArgs = a:
        removeAttrs a ["src"]
        // {
            inherit dummySrc;
            cargoLockParsed = depsLock;
            postPatch = patchConfig;
        };

    deps = craneLib.buildDepsOnly (depsArgs commonArgs
        // {
            doCheck = false;
            buildPhaseCargoCommand = "cargoWithProfile build ${cargoExtraArgs}";
        });

    # Dev profile for clippy and tests: a debug build is ~3x faster than release.
    devArgs = commonArgs // {CARGO_PROFILE = "";};
    devDeps = craneLib.buildDepsOnly (depsArgs devArgs
        // {
            pname = "spectra-workspace-dev";
            buildPhaseCargoCommand = "cargoWithProfile check ${cargoExtraArgs} --all-targets";
        });
    withDevDeps = devArgs // {cargoArtifacts = devDeps;};
in
    craneLib.buildPackage (commonArgs
        // {
            cargoArtifacts = deps;
            doCheck = false;

            passthru = {
                inherit craneLib commonArgs deps devDeps;
                clippy = craneLib.cargoClippy (withDevDeps
                    // {
                        cargoClippyExtraArgs = "--all-targets -- -D warnings";
                        doInstallCargoArtifacts = false;
                    });
                # The whole tree: some tests read files beside the crates.
                tests = craneLib.cargoTest (withDevDeps
                    // {
                        src = testSrc;
                        doInstallCargoArtifacts = false;
                    });
                examples = craneLib.mkCargoDerivation (withDevDeps
                    // {
                        pname = "spectra-workspace-examples";
                        buildPhaseCargoCommand = "cargoWithProfile build ${cargoExtraArgs} ${lib.concatMapStringsSep " " (e: "--example ${e}") examples}";
                        doInstallCargoArtifacts = false;
                        installPhaseCommand = ''
                            for e in ${toString examples}; do
                              install -Dm755 target/debug/examples/$e $out/bin/$e
                            done
                        '';
                    });
            };

            meta = {
                description = "This repo's binaries, built together (the packages take theirs from here)";
                license = lib.licenses.gpl3Only;
            };
        })

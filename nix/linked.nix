# A source tree with the links links.txt lists filled in: the kit's from the kit
# package (shaders built, fonts), another repo's from `sources` (repo -> its tree).
# As files (what a package installs and a QML probe loads), or, with asLinks, as
# links into the store (what the Rust tests see in a checkout: links they skip).
{
    lib,
    runCommand,
    spectra-qml-kit,
    sources ? {},
    asLinks ? false,
}: src:
runCommand "spectra-linked-tree" {} ''
    cp -r ${src} $out
    chmod -R u+w $out
    cd $out
    [ -f links.txt ] || exit 0
    ${lib.optionalString (!asLinks) ''
        for d in $(sed -n 's|^\([^#/ ][^/ ]*\)[/ ].* kit .*|\1|p' links.txt | sort -u); do
          ${spectra-qml-kit.linkIn} "$d"
        done
    ''}
    while read -r p repo t; do
      case "$repo" in
      ${lib.optionalString asLinks "kit) from=${spectra-qml-kit} t=\${t#qml/} ;;\n"}${lib.concatStrings (lib.mapAttrsToList (n: s: "${n}) from=${s} ;;\n") sources)}
      *) continue ;;
      esac
      [ -d "$(dirname "$p")" ] || continue
      rm -rf "$p"
      ${
        if asLinks
        then ''ln -s "$from/$t" "$p"''
        else ''cp -r --no-preserve=mode "$from/$t" "$p"''
    }
    done <links.txt
''

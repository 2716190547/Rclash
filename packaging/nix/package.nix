{
  lib,
  stdenv,
  fetchurl,
  autoPatchelfHook,
  dpkg,
  fontconfig,
  freetype,
  glib,
  libx11,
  libxcb,
  libxkbcommon,
  vulkan-loader,
  wayland,
}:

stdenv.mkDerivation (finalAttrs: {
  pname = "rclash-bin";
  version = "0.2.8-beta.5";

  src = fetchurl {
    name = "Rclash-v${finalAttrs.version}-linux-x86_64.deb";
    url = "https://github.com/2716190547/Rclash/releases/download/v${finalAttrs.version}/Rclash-v${finalAttrs.version}-linux-x86_64.deb";
    hash = "sha256-txfbZZuS4GcLRZiT52dBK1L8QnxXQ8PCVfL4lxwmuqM=";
  };

  nativeBuildInputs = [
    autoPatchelfHook
    dpkg
  ];
  buildInputs = [ stdenv.cc.cc.lib ] ++ finalAttrs.runtimeDependencies;

  # Rune also opens its Linux backends with dlopen.
  runtimeDependencies = [
    fontconfig
    freetype
    glib
    libx11
    libxcb
    libxkbcommon
    vulkan-loader
    wayland
  ];

  dontUnpack = true;
  dontStrip = true;
  installPhase = ''
    runHook preInstall
    dpkg-deb -x "$src" unpacked
    mv unpacked/usr "$out"
    ln -s rclash_app "$out/bin/rclash"
    substituteInPlace "$out/lib/systemd/system/rclash-service.service" \
      --replace-fail "/usr/lib/rclash/rclash_service" "$out/lib/rclash/rclash_service"
    substituteInPlace "$out/share/applications/rclash.desktop" \
      --replace-fail "Exec=rclash_app" "Exec=$out/bin/rclash_app"
    runHook postInstall
  '';

  meta = {
    description = "Rune desktop proxy client with the Concord core";
    homepage = "https://github.com/2716190547/Rclash";
    license = with lib.licenses; [
      mit
      asl20
      gpl3Plus
      ofl
      cc-by-40
    ];
    sourceProvenance = [ lib.sourceTypes.binaryNativeCode ];
    mainProgram = "rclash";
    platforms = [ "x86_64-linux" ];
  };
})

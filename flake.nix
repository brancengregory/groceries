{
  description = "demo-crossplatform-rust — one Rust core, a GPUI desktop shell, and a Compose Multiplatform mobile shell";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";

  outputs = {
    self,
    nixpkgs,
  }: let
    systems = [
      "x86_64-linux"
      "aarch64-linux"
      "aarch64-darwin"
    ];

    # Mirror factorseal's mobile setup: compileSdk 37.1, build-tools 36.0.0,
    # NDK 28.2.13676358 and a single x86_64 Google APIs emulator image.
    androidPlatformVersions = ["36" "37.1"];
    androidBuildToolsVersions = ["36.0.0"];
    androidNdkVersion = "28.2.13676358";
    androidNdkPath = "libexec/android-sdk/ndk/${androidNdkVersion}";

    mobileRustTargets = [
      "aarch64-linux-android"
      "armv7-linux-androideabi"
      "x86_64-linux-android"
      "aarch64-apple-ios"
      "aarch64-apple-ios-sim"
      # Rust ships prebuilt std for arm64 watchOS devices (Series 9+/Ultra)
      # and the arm64 simulator; arm64_32 remains a build-std-only target.
      "aarch64-apple-watchos"
      "aarch64-apple-watchos-sim"
    ];

    perSystem = nixpkgs.lib.genAttrs systems (
      system: let
        pkgs = import nixpkgs {
          inherit system;
          # The Android SDK/NDK/system image carry Google's unfree licences.
          # Allow only the SDK bundle, not unfree packages in general.
          # The Android SDK/NDK/system image carry Google's unfree licences and
          # require accepting the SDK license when this project is evaluated.
          config = {
            allowUnfree = true;
            android_sdk.accept_license = true;
          };
        };
        inherit (pkgs) lib stdenv;
        isLinux = stdenv.hostPlatform.isLinux;
        isDarwin = stdenv.hostPlatform.isDarwin;

        rustTools = with pkgs; [rustc cargo clippy rustfmt rust-analyzer];

        # GPUI loads X11/Wayland and Vulkan at runtime and uses fontconfig,
        # freetype, xkbcommon and pkg-config while building.
        gpuiLinuxLibraries = with pkgs; [
          dbus
          fontconfig
          freetype
          gtk4
          libGL
          libX11
          libXcursor
          libXdamage
          libXext
          libXfixes
          libXi
          libXrandr
          libXrender
          libxcb
          libxkbcommon
          mesa
          pkg-config
          udev
          vulkan-loader
          wayland
        ];

        android = pkgs.androidenv.composeAndroidPackages {
          platformVersions = androidPlatformVersions;
          buildToolsVersions = androidBuildToolsVersions;
          includeNDK = true;
          ndkVersion = androidNdkVersion;
          includeEmulator = true;
          includeSystemImages = true;
          systemImageTypes = ["google_apis"];
          abiVersions = ["x86_64"];
          useGoogleAPIs = true;
          includeSources = false;
          includeCmake = false;
        };
        androidSdk = android.androidsdk;

        commonEnv = {
          CARGO_BUILD_JOBS = "-1";
          RUST_BACKTRACE = "1";
        };
      in {
        devShells.default = pkgs.mkShell {
          name = "demo-crossplatform-rust-desktop";
          packages =
            rustTools
            ++ [
              pkgs.git
              pkgs.pkg-config
            ]
            ++ lib.optionals isLinux gpuiLinuxLibraries
            # macOS frameworks (AppKit, Metal, QuartzCore, CoreText, ...) come
            # from the SDK; no extra Nix packages are needed in the shell.
            ++ lib.optionals isDarwin [pkgs.cmake];

          env = commonEnv;

          # GPUI dlopens Vulkan/X11/Wayland/GL libraries at runtime; mkShell
          # does not put every `packages` entry on LD_LIBRARY_PATH.
          shellHook = lib.optionalString isLinux ''
            export LD_LIBRARY_PATH="${lib.makeLibraryPath gpuiLinuxLibraries}:''${LD_LIBRARY_PATH:-}"
          '';
        };

        devShells.mobile = pkgs.mkShell {
          name = "demo-crossplatform-rust-mobile";
          packages =
            [
              # rustup installs the stable toolchain plus the cross targets
              # on first entry; Nixpkgs' rustc only ships the host stdlib.
              pkgs.rustup
              pkgs.cargo-ndk
              pkgs.git
              # Bootstrap Gradle; the wrapper in mobile/ pins the AGP 9-compatible
              # Gradle 9.8.2 distribution.
              pkgs.gradle
              pkgs.jdk21
              pkgs.ktlint
              pkgs.pkg-config
              pkgs.python3
              pkgs.unzip
              pkgs.which
              androidSdk
            ]
            ++ lib.optionals isLinux [
              pkgs.openssl
              pkgs.zlib
            ]
            ++ lib.optionals isDarwin [pkgs.xcodegen];

          env = commonEnv;

          shellHook = ''
            export ANDROID_HOME="${androidSdk}/libexec/android-sdk"
            export ANDROID_SDK_ROOT="$ANDROID_HOME"
            export ANDROID_NDK_HOME="${androidSdk}/${androidNdkPath}"
            export ANDROID_NDK_ROOT="$ANDROID_NDK_HOME"
            export JAVA_HOME="${pkgs.jdk21}"
            # Maven's aapt2 binary uses glibc's generic ELF interpreter and
            # cannot exec on NixOS; point AGP at the SDK's patched copy.
            export GRADLE_OPTS="''${GRADLE_OPTS:-} -Dorg.gradle.project.android.aapt2FromMavenOverride=$ANDROID_HOME/build-tools/36.0.0/aapt2"
            export RUSTUP_HOME="''${RUSTUP_HOME:-$PWD/.rustup}"
            export CARGO_HOME="''${CARGO_HOME:-$PWD/.cargo-home}"
            export GRADLE_USER_HOME="''${GRADLE_USER_HOME:-$PWD/.gradle}"
            export ANDROID_USER_HOME="''${ANDROID_USER_HOME:-$PWD/.android}"
            export KONAN_DATA_DIR="''${KONAN_DATA_DIR:-$PWD/.kotlin}"

            # rustup syncs against static.rust-lang.org on every invocation, so
            # only run the install once per project-local RUSTUP_HOME.
            if [ ! -f "$RUSTUP_HOME/.demo-mobile-ready-v2" ]; then
              rustup toolchain install stable --profile minimal \
                --component clippy --component rustfmt --component rust-analyzer \
                ${lib.concatMapStringsSep " " (target: "--target ${target}") mobileRustTargets}
              touch "$RUSTUP_HOME/.demo-mobile-ready-v2"
            fi

            ${lib.optionalString isDarwin ''
              # nixpkgs' apple-sdk setup hook points DEVELOPER_DIR and SDKROOT at
              # the Nix macOS-only SDK. Xcode's xcodebuild/xcrun need the real
              # developer dir to find the iOS/watchOS SDKs, so drop them here.
              unset DEVELOPER_DIR SDKROOT
            ''}
          '';
        };

        formatter = pkgs.alejandra;
      }
    );
  in {
    devShells = nixpkgs.lib.mapAttrs (_: outputs: outputs.devShells) perSystem;
    formatter = nixpkgs.lib.mapAttrs (_: outputs: outputs.formatter) perSystem;
  };
}

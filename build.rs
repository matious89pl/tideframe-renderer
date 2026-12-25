use std::{env, path::PathBuf, process::Command};

fn main() {
    assert_eq!(
        env::var("CARGO_CFG_TARGET_OS").unwrap(),
        "macos",
        "Tideframe uses the macOS graphics frameworks"
    );
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    println!("cargo:rerun-if-changed=native/track.h");
    println!("cargo:rerun-if-changed=native/path.h");
    println!("cargo:rerun-if-changed=native/effects.h");
    println!("cargo:rerun-if-changed=native/filters.h");
    println!("cargo:rerun-if-changed=native/projective.h");
    let mut objects = vec![];
    for name in ["graphics", "encoder", "media", "buffer"] {
        let src = format!("native/{name}.m");
        let object = out.join(format!("{name}.o"));
        println!("cargo:rerun-if-changed={src}");
        let status = Command::new("xcrun")
            .args([
                "clang",
                "-O3",
                "-Wall",
                "-Wextra",
                "-Werror",
                "-fobjc-arc",
                "-fobjc-arc-exceptions",
                "-fblocks",
                "-mmacosx-version-min=13.0",
                "-c",
                &src,
                "-o",
            ])
            .arg(&object)
            .status()
            .expect("install Xcode command line tools");
        assert!(status.success(), "could not compile {src}");
        objects.push(object);
    }
    let status = Command::new("xcrun")
        .args(["libtool", "-static", "-o"])
        .arg(out.join("libtide_native.a"))
        .args(objects)
        .status()
        .unwrap();
    assert!(status.success());
    println!("cargo:rustc-link-search=native={}", out.display());
    println!("cargo:rustc-link-lib=static=tide_native");
    println!("cargo:rustc-link-lib=objc");
    for framework in [
        "Accelerate",
        "CoreFoundation",
        "Foundation",
        "CoreText",
        "CoreGraphics",
        "ImageIO",
        "AVFoundation",
        "VideoToolbox",
        "CoreMedia",
        "CoreVideo",
    ] {
        println!("cargo:rustc-link-lib=framework={framework}");
    }
}

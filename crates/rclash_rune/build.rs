use std::collections::BTreeMap;
use std::fmt::Write;
use std::path::PathBuf;

fn main() {
    index_node_icons();
    println!("cargo:rustc-check-cfg=cfg(rclash_desktop)");
    let os = std::env::var("CARGO_CFG_TARGET_OS").unwrap();
    if matches!(os.as_str(), "macos" | "linux" | "windows") {
        println!("cargo:rustc-cfg=rclash_desktop");
    }
    if os == "windows" {
        embed_windows_resources();
    }
    println!("cargo:rustc-check-cfg=cfg(rclash_ios_device)");
    if os == "ios" && std::env::var("TARGET").unwrap() == "aarch64-apple-ios" {
        println!("cargo:rustc-cfg=rclash_ios_device");
        let bridge = "../../packaging/ios/VPNManager.m";
        println!("cargo:rerun-if-changed={bridge}");
        cc::Build::new()
            .file(bridge)
            .flag("-fobjc-arc")
            .flag("-fblocks")
            .compile("rclash_vpn");
        println!("cargo:rustc-link-lib=framework=NetworkExtension");
    }
    if os == "ios" {
        let source = "../../packaging/ios/SubscriptionScanner.m";
        println!("cargo:rerun-if-changed={source}");
        cc::Build::new()
            .file(source)
            .flag("-fobjc-arc")
            .flag("-fblocks")
            .compile("subscription_scanner");
        println!("cargo:rustc-link-lib=framework=AVFoundation");
    }
}

// Keep first use of a single flag from scanning every SVG into the working set.
fn index_node_icons() {
    let path = "../../assets/emoji/node-icons.tsv";
    println!("cargo:rerun-if-changed={path}");
    let data = std::fs::read_to_string(path).expect("failed to read node icons");
    let icons: BTreeMap<_, _> = data
        .lines()
        .map(|line| {
            line.split_once('\t')
                .expect("expected an emoji and its SVG")
        })
        .collect();
    let mut source = String::from("&[\n");
    for (name, body) in icons {
        writeln!(source, "    Icon::svg({name:?}, {body:?}),").unwrap();
    }
    source.push(']');
    let out = PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    std::fs::write(out.join("node_icons.rs"), source).expect("failed to write node icon index");
}

fn embed_windows_resources() {
    let resource = "../../packaging/windows/rclash.rc";
    let resources = concat!(env!("CARGO_MANIFEST_DIR"), "/../../packaging/windows");
    println!("cargo:rerun-if-changed={resource}");
    println!("cargo:rerun-if-changed={resources}/rclash.ico");
    println!("cargo:rerun-if-changed={resources}/rclash.manifest");
    let version = env!("CARGO_PKG_VERSION");
    let numeric = version.split('-').next().unwrap_or(version);
    let defines = [
        format!("RCLASH_VERSION={version}"),
        format!("VERSION_NUM={},0", numeric.replace('.', ",")),
    ];
    embed_resource::compile_for(
        resource,
        [env!("CARGO_PKG_NAME")],
        embed_resource::ParamsMacrosAndIncludeDirs(defines, [resources]),
    )
    .manifest_required()
    .expect("failed to embed Rclash Windows resources");
}

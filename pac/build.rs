use std::{env, path::Path};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Only build if the SVD changed
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../../svd");

    let out_dir = env::var("OUT_DIR").unwrap();
    let svd_root = Path::new("../../svd");
    println!("cargo::warning={:?}", out_dir);
    let check_path = Path::new(&out_dir);
    let check_file = check_path.join("pac.rs");

    if !check_file.exists() {
        let chip_name = atsamd_hal_pac_builder::get_chip_name()?;
        atsamd_hal_pac_builder::generate_pac(chip_name, &out_dir, svd_root)?;
        atsamd_hal_pac_builder::include_linker_script(&out_dir)?;
    }

    Ok(())
}

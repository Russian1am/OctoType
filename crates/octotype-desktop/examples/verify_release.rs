fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args_os().skip(1);
    let manifest = std::fs::read(args.next().ok_or("missing manifest")?)?;
    let signature = std::fs::read(args.next().ok_or("missing signature")?)?;
    let package = args.next().ok_or("missing package")?;
    octotype_desktop::updater::verify_release(
        &manifest,
        &signature,
        std::path::Path::new(&package),
    )?;
    Ok(())
}

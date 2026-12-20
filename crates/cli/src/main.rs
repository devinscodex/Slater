//! slater: the command-line face of slater-core. Every feature gets a
//! command here before it gets a button, so it can be tested without a GUI.

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result: slater_core::Result<()> =
        match args.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
            ["info", path] => slater_core::info(path).map(|i| println!("{{\"pages\":{}}}", i.pages)),
            ["render", path, page, out] => (|| {
                let png = slater_core::render_png(path, page.parse()?, 1.0)?;
                std::fs::write(out, png)?;
                Ok(())
            })(),
            _ => {
                eprintln!("usage: slater info FILE | slater render FILE PAGE OUT.png");
                std::process::exit(2);
            }
        };
    if let Err(e) = result {
        eprintln!("slater: {e}");
        std::process::exit(1);
    }
}

//! Signs Moody's update files for the release workflow, and makes the key once.
//!
//!   moody-sign key PRIVATE.pk8       make a key pair: the private key into PRIVATE.pk8, the
//!                                    public key, in hex, printed
//!   moody-sign public PRIVATE.pk8    print the public key of a private one
//!   moody-sign PRIVATE.pk8 FILE ...  write FILE.sig beside each FILE

use std::fs;
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["key", private] => moody_update::sign::generate().and_then(|(pkcs8, public)| {
            if fs::exists(private).unwrap_or(true) {
                return Err(format!("{private} is there already: a key is made once"));
            }
            fs::write(private, pkcs8).map_err(|e| e.to_string())?;
            println!("{public}");
            Ok(())
        }),
        ["public", private] => {
            fs::read(private).map_err(|e| e.to_string()).and_then(|k| moody_update::sign::public_of(&k)).map(|p| println!("{p}"))
        }
        [private, files @ ..] if !files.is_empty() => fs::read(private).map_err(|e| format!("{private}: {e}")).and_then(|key| {
            files.iter().try_for_each(|file| {
                let bytes = fs::read(file).map_err(|e| format!("{file}: {e}"))?;
                fs::write(format!("{file}.sig"), moody_update::sign::sign(&key, &bytes)?).map_err(|e| e.to_string())
            })
        }),
        _ => Err("usage: moody-sign key PRIVATE.pk8 | moody-sign public PRIVATE.pk8 | moody-sign PRIVATE.pk8 FILE ...".into()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("moody-sign: {e}");
            ExitCode::FAILURE
        }
    }
}

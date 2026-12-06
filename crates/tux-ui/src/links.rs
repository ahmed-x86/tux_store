//! "Open this package on the web" and generic URL opening.

use std::process::{Command, Stdio};

pub fn package_url(repo: &str, name: &str) -> String {
    tux_prime_package_manager::detect_engine().package_url(repo, name)
}

/// Open with the desktop's default handler; the child is reaped in the
/// background so it never lingers as a zombie.
pub fn open(url: &str) {
    match Command::new("xdg-open")
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(mut child) => {
            std::thread::spawn(move || {
                let _ = child.wait();
            });
        }
        Err(e) => log::warn!("xdg-open failed: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn package_url_never_panics() {
        let _ = package_url("extra", "vlc");
    }
}

use std::fs;
use std::io;
use std::path::Path;

const ICON_SVG: &str = include_str!("../../assets/rustman.svg");

pub fn format_desktop_entry(exec_path: &Path) -> String {
    let escaped = exec_path
        .to_string_lossy()
        .replace('\\', "\\\\")
        .replace('"', "\\\"");
    format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name=Rustman\n\
         Comment=Fast, local HTTP and API client\n\
         Exec=\"{escaped}\"\n\
         Icon=rustman\n\
         Terminal=false\n\
         Categories=Development;Network;\n\
         StartupWMClass=rustman\n"
    )
}

pub fn install_in_dir(data_dir: &Path, exec_path: &Path) -> io::Result<()> {
    let  icon_dir = data_dir.join("icons/hicolor/scalable/apps");
    let app_dir = data_dir.join("applications");
    fs::create_dir_all(&icon_dir)?;
    fs::create_dir_all(&app_dir)?;
    fs::write(icon_dir.join("rustman.svg"), ICON_SVG)?;
    fs::write(app_dir.join("rustman.desktop"), format_desktop_entry(exec_path))?;
    Ok(())
}

#[cfg(target_os = "linux")]
pub fn ensure_linux_desktop_entry() {
    let Ok(exe_path) = std::env::current_exe() else {
        return;
    };
    if exe_path
        .components()
        .any(|c| c.as_os_str() == "deps")
    {
        return;
    }
    let Some(data_dir) = dirs::data_local_dir() else {
        return;
    };
    let _ = install_in_dir(&data_dir, &exe_path);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_svg_icon_and_desktop_entry() {
        let dir = tempfile::tempdir().unwrap();
        let exec = Path::new("/opt/rustman/rustman");
        install_in_dir(dir.path(), exec).unwrap();

        let svg = fs::read_to_string(dir.path().join("icons/hicolor/scalable/apps/rustman.svg"))
            .unwrap();
        assert!(svg.contains("<svg"));
        assert!(svg.contains("#3b82f6"));

        let desktop =
            fs::read_to_string(dir.path().join("applications/rustman.desktop")).unwrap();
        assert!(desktop.contains("Name=Rustman"));
        assert!(desktop.contains("Exec=\"/opt/rustman/rustman\""));
        assert!(desktop.contains("Icon=rustman"));
        assert!(desktop.contains("StartupWMClass=rustman"));
    }
}

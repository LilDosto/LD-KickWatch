use crate::error::AppError;
use std::process::Command;

pub struct ShortcutService;

impl ShortcutService {
    /// Repairs Desktop / Start Menu shortcuts that still point at an older
    /// installation path (e.g. the legacy `…\Programs\LD KickWatch` build).
    pub fn repair_shortcuts() -> Result<usize, AppError> {
        let current_exe = std::env::current_exe().map_err(AppError::Io)?;
        let exe_path_str = current_exe.to_string_lossy().to_string();

        let ps_script = r#"
            $target = $env:LDKW_SHORTCUT_TARGET
            if ([string]::IsNullOrWhiteSpace($target)) { Write-Output "FIXED=0"; exit 0 }
            $dir = [System.IO.Path]::GetDirectoryName($target)
            $shell = New-Object -ComObject WScript.Shell
            $paths = @(
                (Join-Path ([System.Environment]::GetFolderPath([System.Environment+SpecialFolder]::DesktopDirectory)) "LD KickWatch.lnk"),
                (Join-Path ([System.Environment]::GetFolderPath([System.Environment+SpecialFolder]::Programs)) "LD KickWatch.lnk")
            )
            $fixed = 0
            foreach ($p in $paths) {
                if (Test-Path $p) {
                    $s = $shell.CreateShortcut($p)
                    $changed = $false
                    if ($s.TargetPath -ne $target) { $s.TargetPath = $target; $changed = $true }
                    if ($s.WorkingDirectory -ne $dir) { $s.WorkingDirectory = $dir; $changed = $true }
                    if ($s.IconLocation -ne "$target,0") { $s.IconLocation = "$target,0"; $changed = $true }
                    if ($changed) { $s.Save(); $fixed++ }
                }
            }
            Write-Output "FIXED=$fixed"
        "#;

        let mut cmd = Command::new("powershell");
        cmd.args(["-NoProfile", "-NonInteractive", "-Command", ps_script])
            .env("LDKW_SHORTCUT_TARGET", &exe_path_str);

        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x08000000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }

        let output = cmd.output().map_err(AppError::Io)?;
        if !output.status.success() {
            return Err(AppError::General(
                "Kısayollar onarılamadı".to_string(),
            ));
        }

        let stdout = String::from_utf8_lossy(&output.stdout);
        let fixed = stdout
            .lines()
            .find_map(|line| line.trim().strip_prefix("FIXED="))
            .and_then(|value| value.trim().parse::<usize>().ok())
            .unwrap_or(0);

        if fixed > 0 {
            log::info!("{} kısayol güncel kurulum yoluna onarıldı", fixed);
        }

        Ok(fixed)
    }

    pub fn create_desktop_shortcut() -> Result<String, AppError> {
        let current_exe = std::env::current_exe().map_err(AppError::Io)?;
        let exe_path_str = current_exe.to_string_lossy().to_string();

        let ps_script = r#"
            $target = $env:LDKW_SHORTCUT_TARGET
            if ([string]::IsNullOrWhiteSpace($target)) {
                Write-Error "Hedef dosya yolu bulunamadı"
                exit 1
            }
            $WshShell = New-Object -ComObject WScript.Shell
            $Desktop = [System.Environment]::GetFolderPath([System.Environment+SpecialFolder]::DesktopDirectory)
            $ShortcutPath = [System.IO.Path]::Combine($Desktop, "LD KickWatch.lnk")
            $Shortcut = $WshShell.CreateShortcut($ShortcutPath)
            $Shortcut.TargetPath = $target
            $Shortcut.WorkingDirectory = [System.IO.Path]::GetDirectoryName($target)
            $Shortcut.Description = "LD KickWatch - Kick.com Canlı Yayın İzleme Stüdyosu"
            $Shortcut.IconLocation = "$target,0"
            $Shortcut.Save()
            Write-Output "OK"
        "#;

        let mut cmd = Command::new("powershell");
        cmd.args(["-NoProfile", "-NonInteractive", "-Command", ps_script])
            .env("LDKW_SHORTCUT_TARGET", &exe_path_str);

        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x08000000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }

        let output = cmd.output().map_err(AppError::Io)?;

        if output.status.success() {
            log::info!("Masaüstü kısayolu oluşturuldu: {}", exe_path_str);
            Ok("Masaüstü kısayolu başarıyla oluşturuldu!".to_string())
        } else {
            let err = String::from_utf8_lossy(&output.stderr).to_string();
            log::error!("Masaüstü kısayolu oluşturulamadı: {}", err);
            Err(AppError::General(format!(
                "Kısayol oluşturulamadı: {}",
                err
            )))
        }
    }
}

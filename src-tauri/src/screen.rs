//! Recorte de tela escolhido pelo usuário, salvo em PNG.
//!
//! Usa o seletor de área nativo de cada sistema em vez de uma sobreposição própria:
//! menos código, e o recorte funciona igual ao que a pessoa já conhece.

use std::path::Path;
#[cfg(not(target_os = "linux"))]
use std::process::Command;

use anyhow::{Context, Result, bail};

/// Abre o seletor de área e grava o recorte em `out`. Bloqueia até a pessoa escolher.
pub fn capture_region(out: &Path) -> Result<()> {
    capture(out)?;
    if !out.exists() {
        bail!("recorte cancelado");
    }
    Ok(())
}

/// GNOME/KDE em Wayland e X11: portal `Screenshot` interativo (o sistema desenha o seletor).
#[cfg(target_os = "linux")]
fn capture(out: &Path) -> Result<()> {
    use ashpd::desktop::screenshot::Screenshot;
    // Thread própria: `block_on` não pode rodar dentro de uma tarefa do runtime.
    let uri = std::thread::spawn(|| {
        tauri::async_runtime::block_on(async { Screenshot::request().interactive(true).send().await?.response() })
    })
    .join()
    .map_err(|_| anyhow::anyhow!("o portal de captura falhou"))?
    .context("recorte cancelado ou negado pelo sistema")?
    .uri()
    .as_str()
    .to_owned();
    // `file:///home/x/Imagens/Captura%20de%20tela.png` → caminho local.
    let encoded = uri.strip_prefix("file://").with_context(|| format!("o portal devolveu um endereço inesperado: {uri}"))?;
    let (mut bytes, mut rest) = (Vec::new(), encoded.as_bytes());
    while let [first, tail @ ..] = rest {
        let hex = (*first == b'%' && tail.len() >= 2).then(|| std::str::from_utf8(&tail[..2]).ok().and_then(|h| u8::from_str_radix(h, 16).ok())).flatten();
        bytes.push(hex.unwrap_or(*first));
        rest = if hex.is_some() { &tail[2..] } else { tail };
    }
    let shot = std::path::PathBuf::from(String::from_utf8(bytes)?);
    std::fs::copy(&shot, out)?;
    let _ = std::fs::remove_file(shot); // o portal deixa uma cópia em Imagens
    Ok(())
}

/// `screencapture -i` é o seletor do próprio macOS.
#[cfg(target_os = "macos")]
fn capture(out: &Path) -> Result<()> {
    Command::new("screencapture").args(["-i", "-x"]).arg(out).status().context("executando screencapture")?;
    Ok(())
}

/// Recorte do Windows (`ms-screenclip:`): o resultado vai para a área de transferência,
/// de onde o PowerShell salva o PNG. A área de transferência não é apagada; só se
/// espera o número de sequência dela mudar.
// ponytail: via PowerShell para não escrever API Win32 sem poder compilar aqui;
// trocar por Windows.Graphics.Capture se o atraso de ~0,5 s do PowerShell incomodar.
#[cfg(windows)]
fn capture(out: &Path) -> Result<()> {
    use std::os::windows::process::CommandExt;
    const SCRIPT: &str = r#"
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type -Namespace Copilot -Name Clip -MemberDefinition '[DllImport("user32.dll")] public static extern uint GetClipboardSequenceNumber();'
$before = [Copilot.Clip]::GetClipboardSequenceNumber()
Start-Process 'ms-screenclip:'
for ($i = 0; $i -lt 240; $i++) {
  Start-Sleep -Milliseconds 250
  if ([Copilot.Clip]::GetClipboardSequenceNumber() -ne $before) {
    $image = [System.Windows.Forms.Clipboard]::GetImage()
    if ($image) { $image.Save($env:COPILOT_SHOT, [System.Drawing.Imaging.ImageFormat]::Png); exit 0 }
  }
}
exit 1
"#;
    let status = Command::new("powershell")
        .args(["-NoProfile", "-STA", "-Command", SCRIPT])
        .env("COPILOT_SHOT", out)
        .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
        .status()
        .context("executando o PowerShell")?;
    if !status.success() {
        bail!("recorte cancelado (nada chegou à área de transferência em 60 s)");
    }
    Ok(())
}

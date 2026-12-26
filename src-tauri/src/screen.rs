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
    capture(out, true)?;
    if !out.exists() {
        bail!("recorte cancelado");
    }
    Ok(())
}

/// Grava a tela inteira em `out`, sem interação: é o contexto periódico da reunião.
pub fn capture_full(out: &Path) -> Result<()> {
    capture(out, false)?;
    if !out.exists() {
        bail!("a captura de tela não gerou arquivo");
    }
    Ok(())
}

/// Miniatura 32×18 em tons de cinza: o suficiente para saber se a tela mudou,
/// sem guardar nem comparar a imagem inteira.
pub fn fingerprint(png_file: &Path) -> Result<Vec<u8>> {
    let mut decoder = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(png_file)?));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info()?;
    let mut pixels = vec![0; reader.output_buffer_size().context("imagem grande demais")?];
    let info = reader.next_frame(&mut pixels)?;
    let (w, h, channels) = (info.width as usize, info.height as usize, info.color_type.samples());
    let color = channels.min(3); // ignora o canal alfa
    let mut grid = Vec::with_capacity(32 * 18);
    for gy in 0..18 {
        for gx in 0..32 {
            let at = ((gy * h / 18) * w + gx * w / 32) * channels;
            let sum: usize = pixels[at..at + color].iter().map(|&v| v as usize).sum();
            grid.push((sum / color) as u8);
        }
    }
    Ok(grid)
}

/// Diferença média acima da qual duas telas contam como diferentes (0 a 255).
// Ajuste se relógio ou cursor piscando estiverem gerando capturas demais.
const CHANGE_THRESHOLD: usize = 6;

pub fn changed(before: &[u8], after: &[u8]) -> bool {
    let total: usize = before.iter().zip(after).map(|(a, b)| a.abs_diff(*b) as usize).sum();
    before.len() != after.len() || total / before.len().max(1) > CHANGE_THRESHOLD
}

/// GNOME/KDE em Wayland e X11: portal `Screenshot`. Interativo, o sistema desenha o
/// seletor; sem interação, devolve a tela inteira (o GNOME pede permissão na primeira vez).
#[cfg(target_os = "linux")]
fn capture(out: &Path, interactive: bool) -> Result<()> {
    use ashpd::desktop::screenshot::Screenshot;
    // Thread própria: `block_on` não pode rodar dentro de uma tarefa do runtime.
    let uri = std::thread::spawn(move || {
        tauri::async_runtime::block_on(async { Screenshot::request().interactive(interactive).send().await?.response() })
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

/// `screencapture` do próprio macOS: `-i` abre o seletor, sem ele grava a tela inteira.
#[cfg(target_os = "macos")]
fn capture(out: &Path, interactive: bool) -> Result<()> {
    let mode: &[&str] = if interactive { &["-i", "-x"] } else { &["-x"] };
    Command::new("screencapture").args(mode).arg(out).status().context("executando screencapture")?;
    Ok(())
}

/// Recorte do Windows (`ms-screenclip:`): o resultado vai para a área de transferência,
/// de onde o PowerShell salva o PNG. A área de transferência não é apagada; só se
/// espera o número de sequência dela mudar.
// ponytail: via PowerShell para não escrever API Win32 sem poder compilar aqui;
// trocar por Windows.Graphics.Capture se o atraso de ~0,5 s do PowerShell incomodar.
#[cfg(windows)]
fn capture(out: &Path, interactive: bool) -> Result<()> {
    use std::os::windows::process::CommandExt;
    // Tela inteira: cópia direta do desktop virtual (todos os monitores).
    // ponytail: o PowerShell não é DPI-aware; com escala acima de 100% a imagem sai
    // menor que a tela real. Serve como contexto; para precisão, Windows.Graphics.Capture.
    const FULL: &str = r#"
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
$area = [System.Windows.Forms.SystemInformation]::VirtualScreen
$bitmap = New-Object System.Drawing.Bitmap $area.Width, $area.Height
$graphics = [System.Drawing.Graphics]::FromImage($bitmap)
$graphics.CopyFromScreen($area.Left, $area.Top, 0, 0, $bitmap.Size)
$bitmap.Save($env:COPILOT_SHOT, [System.Drawing.Imaging.ImageFormat]::Png)
"#;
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
        .args(["-NoProfile", "-STA", "-Command", if interactive { SCRIPT } else { FULL }])
        .env("COPILOT_SHOT", out)
        .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
        .status()
        .context("executando o PowerShell")?;
    if !status.success() {
        bail!(if interactive { "recorte cancelado (nada chegou à área de transferência em 60 s)" } else { "a captura da tela falhou" });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// PNG RGB 64×36 de uma cor só, com um retângulo opcional de outra cor.
    fn image(path: &Path, background: u8, patch: Option<u8>) {
        let mut encoder = png::Encoder::new(std::io::BufWriter::new(std::fs::File::create(path).unwrap()), 64, 36);
        encoder.set_color(png::ColorType::Rgb);
        let mut data = vec![background; 64 * 36 * 3];
        if let Some(color) = patch {
            for y in 0..18 {
                data[y * 64 * 3..y * 64 * 3 + 40 * 3].fill(color);
            }
        }
        encoder.write_header().unwrap().write_image_data(&data).unwrap();
    }

    #[test]
    fn detects_slide_change_but_not_small_noise() {
        let dir = std::env::temp_dir().join(format!("copilot-screen-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (a, b, c) = (dir.join("a.png"), dir.join("b.png"), dir.join("c.png"));
        image(&a, 30, None);
        image(&b, 32, None); // ruído leve: mesma tela
        image(&c, 30, Some(230)); // um bloco grande mudou: outro slide
        let (fa, fb, fc) = (fingerprint(&a).unwrap(), fingerprint(&b).unwrap(), fingerprint(&c).unwrap());
        assert_eq!(fa.len(), 32 * 18);
        assert!(!changed(&fa, &fb));
        assert!(changed(&fa, &fc));
        std::fs::remove_dir_all(dir).unwrap();
    }
}

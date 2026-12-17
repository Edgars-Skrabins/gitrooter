use std::path::{Path, PathBuf};

use anyhow::{Context, bail};
use resvg::{tiny_skia, usvg};

const ICO_SIZES: [u32; 6] = [16, 24, 32, 48, 64, 256];
const PNG_SIZE: u32 = 512;

fn main() -> anyhow::Result<()> {
    let Some(assets) = std::env::args_os().nth(1).map(PathBuf::from) else {
        bail!("usage: icon-gen <assets directory>");
    };
    let svg = std::fs::read(assets.join("icon.svg")).context("could not read icon.svg")?;
    let tree = usvg::Tree::from_data(&svg, &usvg::Options::default(), &usvg::Resolvers::default())?;
    std::fs::write(assets.join("icon.png"), render_png(&tree, PNG_SIZE)?)?;
    let images = ICO_SIZES
        .iter()
        .map(|&size| render_png(&tree, size).map(|png| (size, png)))
        .collect::<anyhow::Result<Vec<_>>>()?;
    write_ico(&assets.join("icon.ico"), &images)
}

fn render_png(tree: &usvg::Tree, size: u32) -> anyhow::Result<Vec<u8>> {
    let mut pixmap = tiny_skia::Pixmap::new(size, size).context("invalid icon size")?;
    let scale = size as f32 / tree.size().width();
    resvg::render(
        tree,
        tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    Ok(pixmap.encode_png()?)
}

fn write_ico(path: &Path, images: &[(u32, Vec<u8>)]) -> anyhow::Result<()> {
    let count = u16::try_from(images.len())?;
    let mut bytes = Vec::new();
    bytes.extend_from_slice(&0u16.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&count.to_le_bytes());
    let mut offset = 6 + 16 * images.len();
    for (size, png) in images {
        let dimension = if *size >= 256 { 0 } else { *size as u8 };
        bytes.push(dimension);
        bytes.push(dimension);
        bytes.push(0);
        bytes.push(0);
        bytes.extend_from_slice(&1u16.to_le_bytes());
        bytes.extend_from_slice(&32u16.to_le_bytes());
        bytes.extend_from_slice(&u32::try_from(png.len())?.to_le_bytes());
        bytes.extend_from_slice(&u32::try_from(offset)?.to_le_bytes());
        offset += png.len();
    }
    for (_, png) in images {
        bytes.extend_from_slice(png);
    }
    std::fs::write(path, bytes)?;
    Ok(())
}

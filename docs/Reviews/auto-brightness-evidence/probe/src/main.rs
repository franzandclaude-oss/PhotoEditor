//! Independent review diagnostic; no changes to the reviewed engine.
//! Fixed native-resolution grid, every eighth pixel, central 96% per axis.
//! Counts output white after the actual colour transform, before quantization.
use std::{error::Error, path::Path, sync::{Arc, atomic::AtomicBool}};
use pe_engine::{AutoMode, Develop, EditDoc, Linearizer, Progress, Renderer,
    ScanMemory, SourceFile, TileCache, classify, load_scan, scan_bytes_needed};
use pe_color::{Ch, FromWorking, IccProfile};
use pe_io::{Channels, Samples};

fn main() -> Result<(), Box<dyn Error>> {
    for arg in std::env::args().skip(1) { run(Path::new(&arg))?; }
    Ok(())
}
fn run(path: &Path) -> Result<(), Box<dyn Error>> {
    let mut src = SourceFile::open(path)?;
    let opened = src.stamp()?;
    let header = src.header()?;
    let grey = header.image.channels == Channels::Gray;
    let memory = ScanMemory::new(4 << 30);
    let grant = memory.reserve(scan_bytes_needed(&header).ok_or("too large")?)
        .ok_or("over budget")?;
    let cancel = AtomicBool::new(false);
    let progress = Progress { report: &|_| {}, cancel: &cancel };
    let scan = load_scan(&mut src, opened, &Linearizer::identity(), 0, grant, &progress)?;
    let bare = EditDoc { film: classify(&header.meta, header.image.channels, None),
        ..EditDoc::default() };
    let renderer = Renderer::new(scan.clone(), Arc::new(TileCache::new(32 << 20)));
    let auto = renderer.auto_conversion(&bare, AutoMode::Start, None, true, None)?;
    println!("FRAME\t{}\tbase={:?}\tfrom={:?}\tblack={:?}\twhite={:?}",
        path.file_name().unwrap().to_string_lossy(), auto.conversion.base,
        auto.conversion.base_from, auto.conversion.shadows, auto.conversion.highlights);
    let raster = &scan.level0;
    let (w,h,ch) = (raster.width as usize, raster.height as usize, raster.channels as usize);
    let mut samples = Vec::new();
    for y in (h*2/100 .. h-h*2/100).step_by(8) {
        for x in (w*2/100 .. w-w*2/100).step_by(8) {
            let start=(y*w+x)*ch;
            for c in 0..ch {
                samples.push(match &raster.samples {
                    Samples::U8(s) => s[start+c] as f32/255.0,
                    Samples::U16(s) => s[start+c] as f32/65535.0,
                });
            }
        }
    }
    let count=samples.len()/ch;
    let profile=if grey { IccProfile::gray_gamma22() } else { IccProfile::srgb() };
    let kind=if grey { Ch::Gray } else { Ch::Rgb };
    let transform=FromWorking::new(&profile,kind,kind)?;
    println!("exposure\tsamples\tany_white_count\tall_white_count\tany_black_count\tmean_Lstar");
    for e in [0.0,0.7,1.0,1.1,1.2] {
        let mut conversion=auto.conversion.clone();
        conversion.exposure=e;
        let doc=EditDoc { conversion:Some(conversion), ..bare.clone() };
        let develop=Develop::build(&doc,raster.channels);
        let mut working=vec![0.0;samples.len()];
        develop.apply(&samples,&mut working);
        let mut encoded=vec![0.0;samples.len()];
        transform.apply(&working,&mut encoded);
        let (mut any_white,mut all_white,mut any_black)=(0,0,0);
        let mut sum_l=0.0f64;
        for pixel in encoded.chunks_exact(ch) {
            any_white+=usize::from(pixel.iter().any(|&v| v>=1.0));
            all_white+=usize::from(pixel.iter().all(|&v| v>=1.0));
            any_black+=usize::from(pixel.iter().any(|&v| v<=0.0));
            let y=if grey { (pixel[0] as f64).powf(2.2) } else {
                let lin=|v:f32| {let v=v as f64; if v<=0.04045 {v/12.92}
                    else {((v+0.055)/1.055).powf(2.4)}};
                0.2126729*lin(pixel[0])+0.7151522*lin(pixel[1])+0.0721750*lin(pixel[2])
            };
            sum_l+=if y>216.0/24389.0 {116.0*y.cbrt()-16.0} else {(24389.0/27.0)*y};
        }
        println!("{e:.1}\t{count}\t{any_white}\t{all_white}\t{any_black}\t{:.5}",sum_l/count as f64);
    }
    Ok(())
}

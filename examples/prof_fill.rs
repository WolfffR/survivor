// Где время в кадре 1080x2400: заливка, рисование, копия.
use std::fs;
use std::time::Instant;
use survivor::{load_dir, Battle, Camera, Frame};
fn pct(s:&[f64],p:f64)->f64{ s[((s.len() as f64-1.0)*p).round() as usize] }
fn main(){
    let (w,h)=(1080u32,2400u32);
    let dir=std::env::temp_dir().join("surv-fill");
    let _=fs::remove_dir_all(&dir); fs::create_dir_all(&dir).unwrap();
    let waves:Vec<String>=(0..2).map(|i|format!(r#"{{"id":"w{i}","at":{at},"spawns":[{{"enemy":"core:slime","count":64}}]}}"#,at=i+1)).collect();
    fs::write(dir.join("c.json"),format!(r#"{{"mod":"core","seed":5,"hero":{{"hp":1000000,"speed":0}},"limits":{{"max_alive":20000}},"enemies":[{{"id":"slime","hp":1000000,"speed":0}}],"waves":[{}]}}"#,waves.join(","))).unwrap();
    let mut b=Battle::new(load_dir(&dir).unwrap()).unwrap();
    b.run(2,None).unwrap();
    let (hx,hy)=b.hero_pos(); let cam=Camera::new(hx,hy,0.0008);
    let n=300;

    let mut f=Frame::new(w,h);
    let mut reuse=Vec::new();
    for _ in 0..n { let t=Instant::now(); f.reuse(w,h); reuse.push(t.elapsed().as_secs_f64()*1000.0); }

    let mut draw=Vec::new();
    for _ in 0..n { let t=Instant::now(); f.draw_into(&b,w,h,cam,None); draw.push(t.elapsed().as_secs_f64()*1000.0); }

    let src=f.pixels.clone();
    let mut dst=vec![0u8; src.len()];
    let mut copy=Vec::new();
    for _ in 0..n { let t=Instant::now(); dst.copy_from_slice(&src); copy.push(t.elapsed().as_secs_f64()*1000.0); }

    for (name,mut v) in [("reuse (заливка)",reuse),("draw_into (всё)",draw),("копия 7.4МБ",copy)] {
        v.sort_by(|x,y|x.partial_cmp(y).unwrap());
        println!("{name:18} p50 {:6.2} | p99 {:6.2} мс", pct(&v,0.5),pct(&v,0.99));
    }
}

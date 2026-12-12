// Сколько в кадре стоит кодирование PNG против чистой отрисовки в буфер.
use std::fs;
use std::time::Instant;
use survivor::{load_dir, Battle, Camera, Frame};
fn pct(s:&[f64],p:f64)->f64{ s[((s.len() as f64-1.0)*p).round() as usize] }
fn main(){
    for (w,h) in [(540u32,1200u32),(1080u32,2400u32)] {
        let dir=std::env::temp_dir().join(format!("surv-png-{w}"));
        let _=fs::remove_dir_all(&dir); fs::create_dir_all(&dir).unwrap();
        let waves:Vec<String>=(0..2).map(|i|format!(r#"{{"id":"w{i}","at":{at},"spawns":[{{"enemy":"core:slime","count":64}}]}}"#,at=i+1)).collect();
        fs::write(dir.join("c.json"),format!(r#"{{"mod":"core","seed":5,"hero":{{"hp":1000000,"speed":0}},"limits":{{"max_alive":20000}},"enemies":[{{"id":"slime","hp":1000000,"speed":0}}],"waves":[{}]}}"#,waves.join(","))).unwrap();
        let mut b=Battle::new(load_dir(&dir).unwrap()).unwrap();
        b.run(2,None).unwrap();
        let (hx,hy)=b.hero_pos(); let cam=Camera::new(hx,hy,0.0008);
        let n=120;
        let out=dir.join("f.png");

        let mut f=Frame::new(w,h);
        let mut draw=Vec::new();
        for _ in 0..n { let t=Instant::now(); f.draw_into(&b,w,h,cam,None); std::hint::black_box(&f.pixels); draw.push(t.elapsed().as_secs_f64()*1000.0); }

        let mut png=Vec::new();
        for _ in 0..n { let t=Instant::now(); f.save_png(&out).unwrap(); png.push(t.elapsed().as_secs_f64()*1000.0); }

        let mut d=draw; d.sort_by(|x,y|x.partial_cmp(y).unwrap());
        let mut p=png; p.sort_by(|x,y|x.partial_cmp(y).unwrap());
        let total=pct(&d,0.99)+pct(&p,0.99);
        println!("{w}x{h}: рисование p99 {:6.2} | PNG p99 {:6.2} | вместе {:6.2} мс | PNG это {:.0}%",
            pct(&d,0.99),pct(&p,0.99),total, pct(&p,0.99)/total*100.0);
    }
}

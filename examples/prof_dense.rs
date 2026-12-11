// reuse против свежего кадра при разной плотности рисунка.
use std::fs;
use std::time::Instant;
use survivor::{load_dir, Battle, Camera, Frame};
fn pct(s:&[f64],p:f64)->f64{ s[((s.len() as f64-1.0)*p).round() as usize] }
fn main(){
    let (w,h)=(1080u32,2400u32);
    for enemies in [128i32, 1024, 4096, 16384] {
        let dir=std::env::temp_dir().join(format!("surv-dense-{enemies}"));
        let _=fs::remove_dir_all(&dir); fs::create_dir_all(&dir).unwrap();
        let waves:Vec<String>=(0..(enemies/64).max(1)).map(|i|format!(r#"{{"id":"w{i}","at":{at},"spawns":[{{"enemy":"core:slime","count":64}}]}}"#,at=i+1)).collect();
        fs::write(dir.join("c.json"),format!(r#"{{"mod":"core","seed":5,"hero":{{"hp":1000000,"speed":0}},"limits":{{"max_alive":200000}},"enemies":[{{"id":"slime","hp":1000000,"speed":0}}],"waves":[{}]}}"#,waves.join(","))).unwrap();
        let mut b=Battle::new(load_dir(&dir).unwrap()).unwrap();
        b.run(2,None).unwrap();
        let (hx,hy)=b.hero_pos(); let cam=Camera::new(hx,hy,0.0008);
        let n=200;

        let mut fresh=Vec::new();
        for _ in 0..n { let t=Instant::now(); let f=Frame::render(&b,w,h,cam); std::hint::black_box(&f.pixels); fresh.push(t.elapsed().as_secs_f64()*1e6); }

        let mut f=Frame::new(w,h);
        let mut reused=Vec::new();
        for _ in 0..n { let t=Instant::now(); f.draw_into(&b,w,h,cam,None); std::hint::black_box(&f.pixels); reused.push(t.elapsed().as_secs_f64()*1e6); }

        let mut a=fresh; a.sort_by(|x,y|x.partial_cmp(y).unwrap());
        let mut r2=reused; r2.sort_by(|x,y|x.partial_cmp(y).unwrap());
        println!("врагов {enemies:6} | свежий p50 {:7.1} p99 {:7.1} | reuse p50 {:7.1} p99 {:7.1} | reuse/new p99 {:.2}x",
            pct(&a,0.5),pct(&a,0.99),pct(&r2,0.5),pct(&r2,0.99), pct(&a,0.99)/pct(&r2,0.99));
    }
}

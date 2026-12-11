// Сколько стоит пересоздание боя на кадр (текущий C-ABI) против шага по одному тику.
use std::fs;
use std::time::Instant;
use survivor::{load_dir, Battle, Camera, Frame};

fn pct(s:&[f64],p:f64)->f64{ s[((s.len() as f64-1.0)*p).round() as usize] }

fn main(){
    let dir=std::env::temp_dir().join("surv-reload");
    let _=fs::remove_dir_all(&dir); fs::create_dir_all(&dir).unwrap();
    let waves:Vec<String>=(0..2).map(|i|format!(r#"{{"id":"w{i}","at":{at},"spawns":[{{"enemy":"core:slime","count":64}}]}}"#,at=i+1)).collect();
    fs::write(dir.join("c.json"),format!(r#"{{"mod":"core","seed":5,"hero":{{"hp":1000000,"speed":0}},"limits":{{"max_alive":20000}},"enemies":[{{"id":"slime","hp":1000000,"speed":0}}],"waves":[{}]}}"#,waves.join(","))).unwrap();

    // A: пересоздание каждый кадр (как сейчас в C-ABI)
    let n=60u32; let mut a=Vec::new();
    for i in 0..n {
        let t=Instant::now();
        let c=load_dir(&dir).unwrap();
        let mut b=Battle::new(c).unwrap();
        b.run(i+1,None).unwrap();
        let (hx,hy)=b.hero_pos();
        let f=Frame::render(&b,540,1200,Camera::new(hx,hy,0.0008));
        std::hint::black_box(&f);
        a.push(t.elapsed().as_secs_f64()*1000.0);
    }
    a.sort_by(|x,y|x.partial_cmp(y).unwrap());

    // B: один бой, шаг на кадр (как должно быть)
    let c=load_dir(&dir).unwrap();
    let mut b=Battle::new(c).unwrap();
    b.run(1,None).unwrap();
    let mut s=Vec::new(); let mut abs=1u32;
    for _ in 0..n {
        abs+=1;
        let t=Instant::now();
        b.run(abs,None).unwrap();
        let (hx,hy)=b.hero_pos();
        let f=Frame::render(&b,540,1200,Camera::new(hx,hy,0.0008));
        std::hint::black_box(&f);
        s.push(t.elapsed().as_secs_f64()*1000.0);
    }
    s.sort_by(|x,y|x.partial_cmp(y).unwrap());

    println!("- пересоздание на кадр: p50 {:6.2} p99 {:6.2} мс", pct(&a,0.5), pct(&a,0.99));
    println!("- шаг поверх боя:      p50 {:6.2} p99 {:6.2} мс", pct(&s,0.5), pct(&s,0.99));
    println!("- выигрыш: {:.1}x", pct(&a,0.99)/pct(&s,0.99));
}

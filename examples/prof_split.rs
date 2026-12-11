// Разложить кадр на составляющие: аллокация кадра, рисование, кодирование PNG.
use std::fs;
use std::time::Instant;
use survivor::{load_dir, Battle, Camera, Frame};

fn pct(s:&[f64],p:f64)->f64{ s[((s.len() as f64-1.0)*p).round() as usize] }

fn main(){
    let (w,h)=(1080u32,2400u32);
    let dir=std::env::temp_dir().join("surv-split");
    let _=fs::remove_dir_all(&dir); fs::create_dir_all(&dir).unwrap();
    let waves:Vec<String>=(0..2).map(|i|format!(r#"{{"id":"w{i}","at":{at},"spawns":[{{"enemy":"core:slime","count":64}}]}}"#,at=i+1)).collect();
    fs::write(dir.join("c.json"),format!(r#"{{"mod":"core","seed":5,"hero":{{"hp":1000000,"speed":0}},"limits":{{"max_alive":20000}},"enemies":[{{"id":"slime","hp":1000000,"speed":0}}],"waves":[{}]}}"#,waves.join(","))).unwrap();

    let content=load_dir(&dir).unwrap();
    let mut b=Battle::new(content).unwrap();
    b.run(2,None).unwrap();
    let (hx,hy)=b.hero_pos();
    let cam=Camera::new(hx,hy,0.0008);
    let out=dir.join("f.png");
    let n=40;

    // 1. аллокация+заливка кадра
    let mut a=Vec::new();
    for _ in 0..n { let t=Instant::now(); let f=Frame::new(w,h); std::hint::black_box(&f); a.push(t.elapsed().as_secs_f64()*1000.0); }

    // 2. только рисование (кадр уже создан)
    let mut d=Vec::new();
    for _ in 0..n { let mut f=Frame::new(w,h); let t=Instant::now(); f.disc(500,1200,20,[255,0,0]); d.push(t.elapsed().as_secs_f64()*1000.0); }

    // 3. полный рендер (аллокация + рисование всех)
    let mut r=Vec::new();
    for _ in 0..n { let t=Instant::now(); let f=Frame::render(&b,w,h,cam); std::hint::black_box(&f); r.push(t.elapsed().as_secs_f64()*1000.0); }

    // 4. кодирование PNG (кадр готов)
    let f=Frame::render(&b,w,h,cam);
    let mut e=Vec::new();
    for _ in 0..n { let t=Instant::now(); f.save_png(&out).unwrap(); e.push(t.elapsed().as_secs_f64()*1000.0); }

    for (name,v) in [("Frame::new (alloc+fill)",a),("render (alloc+draw)",r),("save_png (encode+write)",e)] {
        let mut v=v; v.sort_by(|x,y|x.partial_cmp(y).unwrap());
        println!("{name:26} p50 {:7.2} | p99 {:7.2} мс", pct(&v,0.5), pct(&v,0.99));
    }
    let _=d;
    println!("\nпикселей: {} ({:.1} МБ)", w*h, (w*h*3) as f64/1048576.0);
}

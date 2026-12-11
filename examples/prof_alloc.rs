// Выделение памяти под кадр против переиспользования того же буфера.
use std::time::Instant;
fn pct(s:&[f64],p:f64)->f64{ s[((s.len() as f64-1.0)*p).round() as usize] }
fn main(){
    let (w,h)=(1080u32,2400u32);
    let bytes=(w*h*3) as usize;
    let n=200;

    // A: свежий Vec каждый кадр (как сейчас)
    let mut fresh=Vec::new();
    for _ in 0..n {
        let t=Instant::now();
        let v:Vec<u8>=vec![7u8; bytes];
        std::hint::black_box(&v);
        fresh.push(t.elapsed().as_secs_f64()*1000.0);
        std::hint::black_box(v);
    }
    // B: тот же буфер, только заливка
    let mut buf:Vec<u8>=vec![0u8; bytes];
    let mut reused=Vec::new();
    for _ in 0..n {
        let t=Instant::now();
        buf.fill(7u8);
        std::hint::black_box(&buf);
        reused.push(t.elapsed().as_secs_f64()*1000.0);
    }
    let mut f=fresh; f.sort_by(|a,b|a.partial_cmp(b).unwrap());
    let mut r=reused; r.sort_by(|a,b|a.partial_cmp(b).unwrap());
    println!("новый Vec на кадр:   p50 {:6.2} | p99 {:6.2} мс",pct(&f,0.5),pct(&f,0.99));
    println!("переиспользование:   p50 {:6.2} | p99 {:6.2} мс",pct(&r,0.5),pct(&r,0.99));
    println!("выигрыш p99: {:.1}x", pct(&f,0.99)/pct(&r,0.99));
}

// Замер C-ABI: 60 кадров подряд, как это делает Android.
use std::ffi::CString;
use std::fs;
use std::time::Instant;

fn pct(s:&[f64],p:f64)->f64{ s[((s.len() as f64-1.0)*p).round() as usize] }

fn args()->(u32,u32){ let mut a=std::env::args().skip(1); (a.next().and_then(|s|s.parse().ok()).unwrap_or(540), a.next().and_then(|s|s.parse().ok()).unwrap_or(1200)) }

fn main(){
    let dir=std::env::temp_dir().join("surv-abi");
    let _=fs::remove_dir_all(&dir); fs::create_dir_all(&dir).unwrap();
    let waves:Vec<String>=(0..2).map(|i|format!(r#"{{"id":"w{i}","at":{at},"spawns":[{{"enemy":"core:slime","count":64}}]}}"#,at=i+1)).collect();
    fs::write(dir.join("c.json"),format!(r#"{{"mod":"core","seed":5,"hero":{{"hp":1000000,"speed":0}},"limits":{{"max_alive":20000}},"enemies":[{{"id":"slime","hp":1000000,"speed":0}}],"waves":[{}]}}"#,waves.join(","))).unwrap();

    let d=CString::new(dir.to_str().unwrap()).unwrap();
    let o=CString::new(dir.join("f.png").to_str().unwrap()).unwrap();
    let (w,h)=(args().0,args().1);

    survivor::ffi_reset();
    let mut s=Vec::new();
    for i in 0..400u32 {
        let t=Instant::now();
        let c=survivor::ffi_render_frame(&d,&o,i+1,w,h);
        assert_eq!(c,0,"кадр {i} упал: {c}");
        s.push(t.elapsed().as_secs_f64()*1000.0);
    }
    s.sort_by(|a,b|a.partial_cmp(b).unwrap());
    println!("C-ABI, 400 кадров подряд, {w}x{h}:");
    println!("  p50 {:6.2} | p99 {:6.2} | max {:6.2} мс", pct(&s,0.5),pct(&s,0.99),s.last().unwrap());
    println!("  бюджет 60 Гц = 16.67 мс, запас {:.1}x", 16.67/pct(&s,0.99));
}

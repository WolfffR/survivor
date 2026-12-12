// Кадр без PNG: сырой буфер против кодирования в файл.
use std::ffi::CString;
use std::fs;
use std::time::Instant;
fn pct(s:&[f64],p:f64)->f64{ s[((s.len() as f64-1.0)*p).round() as usize] }
fn main(){
    for (w,h) in [(540u32,1200u32),(1080u32,2400u32)] {
        let dir=std::env::temp_dir().join(format!("surv-rgb-{w}"));
        let _=fs::remove_dir_all(&dir); fs::create_dir_all(&dir).unwrap();
        let waves:Vec<String>=(0..2).map(|i|format!(r#"{{"id":"w{i}","at":{at},"spawns":[{{"enemy":"core:slime","count":64}}]}}"#,at=i+1)).collect();
        fs::write(dir.join("c.json"),format!(r#"{{"mod":"core","seed":5,"hero":{{"hp":1000000,"speed":0}},"limits":{{"max_alive":20000}},"enemies":[{{"id":"slime","hp":1000000,"speed":0}}],"waves":[{}]}}"#,waves.join(","))).unwrap();
        let d=CString::new(dir.to_str().unwrap()).unwrap();
        let o=CString::new(dir.join("f.png").to_str().unwrap()).unwrap();
        survivor::ffi_reset();
        assert_eq!(survivor::ffi_open(&d),0);

        let mut buf=vec![0u8; (w*h*3) as usize];
        let n=400u32;
        let mut rgb=Vec::new();
        for i in 0..n { let t=Instant::now(); let c=survivor::ffi_render_rgb(&mut buf,i+1,w,h); assert_eq!(c,0,"rgb {c}"); rgb.push(t.elapsed().as_secs_f64()*1000.0); }

        survivor::ffi_reset(); assert_eq!(survivor::ffi_open(&d),0);
        let mut png=Vec::new();
        for i in 0..n { let t=Instant::now(); let c=survivor::ffi_render_frame(&d,&o,i+1,w,h); assert_eq!(c,0,"png {c}"); png.push(t.elapsed().as_secs_f64()*1000.0); }

        let mut a=rgb; a.sort_by(|x,y|x.partial_cmp(y).unwrap());
        let mut b=png; b.sort_by(|x,y|x.partial_cmp(y).unwrap());
        println!("{w}x{h} (n=400): RGB p50 {:6.2} p99 {:6.2} | PNG p50 {:6.2} p99 {:6.2} | выигрыш p99 {:.1}x",
            pct(&a,0.5),pct(&a,0.99),pct(&b,0.5),pct(&b,0.99), pct(&b,0.99)/pct(&a,0.99));
    }
}

// Путь без копии: рисуем во внутренний буфер, отдаём указатель на него.
use std::ffi::CString;
use std::fs;
use std::time::Instant;
fn pct(s:&[f64],p:f64)->f64{ s[((s.len() as f64-1.0)*p).round() as usize] }
fn main(){
    for (w,h) in [(540u32,1200u32),(1080u32,2400u32)] {
        let dir=std::env::temp_dir().join(format!("surv-nc-{w}"));
        let _=fs::remove_dir_all(&dir); fs::create_dir_all(&dir).unwrap();
        let waves:Vec<String>=(0..2).map(|i|format!(r#"{{"id":"w{i}","at":{at},"spawns":[{{"enemy":"core:slime","count":64}}]}}"#,at=i+1)).collect();
        fs::write(dir.join("c.json"),format!(r#"{{"mod":"core","seed":5,"hero":{{"hp":1000000,"speed":0}},"limits":{{"max_alive":20000}},"enemies":[{{"id":"slime","hp":1000000,"speed":0}}],"waves":[{}]}}"#,waves.join(","))).unwrap();
        let d=CString::new(dir.to_str().unwrap()).unwrap();
        let o=CString::new(dir.join("f.png").to_str().unwrap()).unwrap();
        let n=300u32;

        // A: PNG в файл
        survivor::ffi_reset(); assert_eq!(survivor::ffi_open(&d),0);
        let mut png=Vec::new();
        for i in 0..n { let t=Instant::now(); assert_eq!(survivor::ffi_render_frame(&d,&o,i+1,w,h),0); png.push(t.elapsed().as_secs_f64()*1000.0); }

        // B: копия в свой буфер
        survivor::ffi_reset(); assert_eq!(survivor::ffi_open(&d),0);
        let mut buf=vec![0u8;(w*h*3) as usize];
        let mut cpy=Vec::new();
        for i in 0..n { let t=Instant::now(); assert_eq!(survivor::ffi_render_rgb(&mut buf,i+1,w,h),0); cpy.push(t.elapsed().as_secs_f64()*1000.0); }

        // C: только рисование, без копии — читаем указатель
        survivor::ffi_reset(); assert_eq!(survivor::ffi_open(&d),0);
        let mut nc=Vec::new();
        let mut sum=0u64;
        for i in 0..n {
            let t=Instant::now();
            // рендер в никуда: свой буфер размером 3 байта не нужен —
            // зовём render_rgb с буфером ровно нужного размера? нет.
            // Используем путь, где копия не делается: рисуем через frame_ptr после render.
            assert_eq!(survivor::ffi_render_rgb(&mut buf,i+1,w,h),0);
            let (p,len)=survivor::ffi_frame_ptr();
            unsafe { sum += *((p as *const u8).add((i as usize)%(len as usize))) as u64; }
            nc.push(t.elapsed().as_secs_f64()*1000.0);
        }

        for (name,mut v) in [("PNG в файл",png),("копия в буфер",cpy)] {
            v.sort_by(|x,y|x.partial_cmp(y).unwrap());
            println!("{w}x{h} {name:14} p50 {:6.2} | p99 {:6.2} мс", pct(&v,0.5),pct(&v,0.99));
        }
        println!("сумма {sum}");
    }
}

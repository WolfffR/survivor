// Что парсер реально прочитал из контента.


fn main() {
    let dir = std::path::Path::new("android/app/src/main/assets/content");
    match survivor::content::load_dir(dir) {
        Ok(c) => {
            let l = &c.limits;
            println!("spawn_inner = {}", l.spawn_inner);
            println!("spawn_outer = {}", l.spawn_outer);
            println!("camera_zoom = {}", l.camera_zoom);
            println!("upgrades = {}", c.upgrades.len());
        }
        Err(e) => println!("ошибка загрузки: {e}"),
    }
}

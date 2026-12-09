//! DevSweep çekirdeği: tarama, boyut hesaplama ve (ileride) silme mantığı burada.
//! CLI ve Tauri arayüzü bu kütüphaneyi kullanır; kendileri iş mantığı içermez.

// `mod` = bu klasördeki başka bir dosyayı projeye dahil et (PHP'deki require gibi).
pub mod loader;
pub mod rules;
mod scan;
mod size;
pub mod vars;
pub mod wildcard;

// `pub use` = dışarıya açılan fonksiyonlar. CLI bunları `devsweep_core::...` diye çağırır.
pub use scan::{Entry, Item, ScanResult, scan_projects};
pub use size::{dir_size, format_size};

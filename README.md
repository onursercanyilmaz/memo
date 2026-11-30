# Memo — Ultra-Hafif Rust Pano Yöneticisi

**Memo**, Ditto'nun güçlü arka plan pano yakalama ve otomatik yapıştırma mantığını **Saf Rust + Win32 API + Direct2D/DirectWrite** ile birleştiren, **< 5 MB bellek** hedefli, anında açılan modern bir Windows pano yöneticisidir.

## Özellikler
- **Olay Tabanlı Dinleme (%0 Boşta CPU):** Windows `AddClipboardFormatListener` ile yalnızca kopyalama anında tetiklenir.
- **Çoklu Format Desteği:** Düz metin, kod, link, zengin metin (HTML/RTF), görsel (`PNG`) ve dosya listesi (`CF_HDROP`).
- **Klasörler & Sabitleme:** Özel klasörler oluşturun; klasöre eklenen veya sabitlenen (`📌`) öğeler otomatik temizlikten **asla silinmez**.
- **Anında Otomatik Yapıştırma:** Önceki aktif pencereyi hatırlar, öğe seçildiğinde odağı iade edip `Ctrl + V` gönderir.
- **Özelleştirilebilir Tuş Atamaları:** Ayarlar panelindeki **Tuş Kaydedici** ile global açma/kapama kısayolunu ve tüm pencere içi kısayolları değiştirebilirsiniz.
- **Gizlilik Koruması:** Parola yöneticilerinin gizli pano işaretlerini ve kara liste uygulamalarını (`keepass.exe`, `1password.exe`, `bitwarden.exe`) otomatik atlar.
- **Karanlık & Aydınlık Tema:** Tek tıkla tema değişimi, çerçevesiz sürüklenebilir modern pencere.

## Varsayılan Kısayollar
| Kısayol | İşlev |
| :--- | :--- |
| `Ctrl + Shift + V` | Memo'yu Aç / Kapat *(Ayarlardan değiştirilebilir)* |
| `Enter` | Seçili öğeyi otomatik yapıştır |
| `Shift + Enter` | Formatı temizleyip **düz metin** yapıştır |
| `Ctrl + C` | Sadece panoya kopyala |
| `Ctrl + P` | Sabitle / Sabitlemeyi kaldır |
| `Alt + 1..9` | İlk 9 öğeyi tek tuşla yapıştır |
| `Delete` | Öğeyi sil |
| `Esc` | Aramayı temizle veya pencereyi gizle |

## Derleme ve Test
```powershell
cargo test
cargo build --release
```
Derlenen tek dosya: `target/release/memo.exe`

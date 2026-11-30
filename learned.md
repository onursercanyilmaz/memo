# Memo — Baştan Sona Öğrenilenler ve Cross-Platform Mühendislik Rehberi (`learned.md`)

Bu doküman, **Memo** (Windows, macOS ve Linux için saf Rust ile yazılmış pano yöneticisi) geliştirilirken edinilen tüm mimari kararları, performans/donma çözümlerini, işletim sistemi entegrasyonlarını, **npm** dağıtım modelini, **GitHub Actions CI/CD** paketleme süreçlerini ve **GitHub Pages** yapılandırmasını bir sonraki projelerde doğrudan referans alınabilecek şekilde özetler.

---

## 1. Mimari Felsefe ve Hibrit Platform Yaklaşımı

Tek bir UI çatısını her platforma zorlamak yerine **ortak çekirdek + platforma uygun arayüz/sistem katmanı** kullanıldı:

- **Ortak Çekirdek (`db.rs`, `config.rs`):**
  - Veritabanı: `rusqlite` (`bundled` özelliği sayesinde hedef sistemde SQLite kurulu olmasını gerektirmez) + **SQLite WAL** modu + **FTS5** tam metin arama.
  - Ayarlar: `serde` + `serde_json` ile platforma özgü uygulama veri dizininde (`%APPDATA%\memo`, `~/Library/Application Support/memo`, `~/.local/share/memo`) `settings.json`.
- **Windows Katmanı (`main.rs::win_app`, `ui.rs`, `clipboard.rs`, `paste.rs`, `tray.rs`):**
  - Saf `Win32 API + Direct2D + DirectWrite` (`windows` crate). WebView veya ağır GUI bağımlılığı olmadığı için tek `.exe` boyutu `~1.5 MB`, boşta RAM `~2.4 MB` ve boşta CPU `%0`.
- **macOS & Linux Katmanı (`unix_app.rs`, `unix_clipboard.rs`, `unix_platform.rs`):**
  - Arayüz: `eframe` (`egui` + `egui_glow`).
  - Pano ve Sistem: `arboard` + `tray-icon` + `global-hotkey` + macOS için doğrudan `objc2` / `objc2-app-kit` / `objc2-foundation` / `core-graphics`.

### `Cargo.toml` Boyut ve Hız Optimizasyonu
```toml
[profile.release]
opt-level = "s"      # Küçük binary boyutu + önbellek dostu kod
lto = true           # Link-Time Optimization ile ölü kodları tamamen temizler
codegen-units = 1    # Maksimum optimizasyon
panic = "abort"      # Unwind tablolarını kaldırarak boyutu ciddi oranda düşürür
strip = true         # Sembol tablolarını otomatik temizler
```
> **Ders:** Platform bağımlılıklarını `[target.'cfg(target_os = "windows")'.dependencies]`, `[target.'cfg(not(target_os = "windows"))'.dependencies]` ve `[target.'cfg(target_os = "macos")'.dependencies]` olarak ayırmak hem derleme süresini kısaltır hem de çapraz platform derleme hatalarını önler.

---

## 2. Donma ve Kasmaları Önleme (120 FPS / %0 Idle CPU Kuralları)

Masaüstü araçlarında arayüz takılmalarının (stutter/freeze) 5 ana nedeni ve uygulanan çözümler:

1. **Asla UI Thread Üzerinde Pano Okuma ve PNG Sıkıştırma Yapma:**
   - *Sorun:* `eframe::App::update()` içinde her 350 ms'de `cb.get_text()` / `cb.get_image()` çağırmak, Retina ekran görüntülerinde her saniye onca MB RGBA veriyi decode edip SHA-256 hesaplayarak arayüzü dondurur.
   - *Çözüm (`unix_clipboard.rs`):* Pano izleme, SHA-256 hash alma, PNG kodlama (`PngEncoder`) ve eski kayıt temizliği (`enforce_retention`) tamamen ayrı bir arka plan `std::thread`'ine taşındı. Arayüz ile iletişim bloklamayan `std::sync::mpsc` kanallarıyla sağlandı.

2. **macOS'te `NSPasteboard.changeCount()` ile $O(1)$ Kontrol:**
   - *Sorun:* Pano değişmemiş olsa bile pano içeriğini okumak IPC ve bellek tahsisi maliyeti yaratır.
   - *Çözüm (`unix_platform.rs`):* macOS'te `NSPasteboard::generalPasteboard().changeCount()` yalnızca bir tamsayı döndürür. Sayı değişmediyse pano **hiç okunmaz** (sıfır tahsis, sıfır decode).

3. **Sürekli Zamanlayıcıyla (`request_repaint_after`) Ekran Çizdirmeyi Kaldır:**
   - *Sorun:* Sabit `ctx.request_repaint_after(Duration::from_millis(350))` pencere boştayken bile GPU'yu saniyede ~3 kez uyandırır.
   - *Çözüm:* Yalnızca arka plan pano işçisi yeni bir kayıt yakaladığında veya global kısayol / menü çubuğu olayı geldiğinde `ctx.request_repaint()` çağrılır. Uygulama boştayken **%0.0 CPU** tüketir.

4. **Her Karede (Frame) Pahalı Hesaplama ve Büyük Klonlama Yapma:**
   - *Sorun:* Seçili kaydın JSON pretty-print dönüşümünü (`serde_json`) her frame'de (saniyede 60-120 kez) çalıştırmak büyük JSON metinlerinde kasmalara yol açar.
   - *Çözüm (`CachedPreview`):* `clip_id` ve `updated_at` değişmedikçe parse edilmiş JSON, hex renk değeri ve dosya listesi önbellekte tutulur.

5. **Görsel Önizlemelerinde Boyut Sınırı ve Sınırlı GPU Texture Önbelleği:**
   - *Sorun:* 4K PNG dosyalarını her çizimde diskten okumak veya sınırsız GPU texture'ı biriktirmek hem takılma hem RAM şişmesi yaratır.
   - *Çözüm (`texture_cache`):* Görseller ilk görüntülemede maksimum `1024×1024` boyuta küçültülür ve en fazla **24 görsel** tutan sınırlı bir `HashMap<String, egui::TextureHandle>` önbelleğinde saklanır.

---

## 3. Veritabanı Mimarisi (SQLite + WAL + FTS5 + Sayfalama)

- **Eşzamanlı Okuma/Yazma (`WAL` Modu):**
  ```sql
  PRAGMA journal_mode = WAL;
  PRAGMA synchronous = NORMAL;
  PRAGMA foreign_keys = ON;
  PRAGMA cache_size = -2000;
  PRAGMA temp_store = MEMORY;
  ```
  Bu ayarlar sayesinde arka plan thread'i yeni klip yazarken UI thread'i hiçbir kilitlenme (`SQLITE_BUSY`) yaşamadan arama yapabilir.

- **Görselleri Veritabanı Dışında Tutma:**
  - Görseller veritabanına `BLOB` olarak gömülmez; `images/<sha256>.png` olarak diske kaydedilir, SQLite'ta yalnızca dosya yolu ve boyutları tutulur. Kayıt silindiğinde veya retention çalıştığında yetim kalan görseller (`cleanup_orphan_images`) temizlenir.

- **FTS5 + `LIKE` Hibrit Arama Deseni (`db.rs`):**
  - Kullanıcı girdisindeki alfanümerik kelimeler ayrıştırılıp `"kelime1"* AND "kelime2"*` biçiminde güvenli bir FTS5 sorgusuna dönüştürülür (`build_fts_query`). Tırnak içine alındığı için `AND`, `OR`, `NOT` gibi FTS5 anahtar kelimeleri sözdizimi hatası üretmez.
  - Eğer FTS5 sonuç döndürmezse (ör. kelime ortası alt dize araması `"gination"`) veya girdi yalnızca sembollerden oluşuyorsa (`"=>"` veya `"100%"`), `%` ve `_` joker karakterleri kaçışlanarak (`ESCAPE '\'`) otomatik olarak `LIKE` sorgusuna düşülür. Böylece hem $O(\log N)$ hız hem de %100 alt dize kapsama elde edilir.

- **Veri Koruma ve Dinamik Sayfalama:**
  - Sabitlenen (`pinned = 1`) ve klasöre taşınan (`folder_id IS NOT NULL`) kayıtlar otomatik temizlemeden (`enforce_retention`) ve toplu geçmiş silmeden (`clear_unpinned`) muaftır.
  - Klasör silindiğinde `ON DELETE SET NULL` sayesinde içindeki klipler silinmez, yalnızca klasör bağı kalkar.
  - Listede sabit limit yerine `loaded_limit + 1` kayıt çekilerek `has_more` kontrolü yapılır ve aşağıda **Load more... / Daha fazla yükle...** ile sayfalama sağlanır.

---

## 4. Platforma Özgü Sistem Entegrasyonları

### macOS (`objc2`, `NSPasteboard`, `NSWorkspace`, `CGEvent`)
- **Bellek Yönetimi:** Objective-C nesneleri arka plan döngüsünde çağrılırken mutlaka `objc2::rc::autoreleasepool` bloğu içine alınmalıdır; aksi halde arka plan thread'inde bellek sızıntısı oluşur.
- **Çoklu Format Yakalama ve Geri Yazma:**
  - Zengin metin için `public.html` ve `public.rtf` okunur; yapıştırılırken hem düz metin hem HTML/RTF aynı anda `NSPasteboard`'a yazılır (`Shift+Enter` ile yalnızca düz metin yazılır).
  - Finder dosya kopyalamaları `NSFilenamesPboardType` üzerinden yakalanır ve yapıştırılırken tekrar `setPropertyList_forType` ile gerçek dosya listesi olarak panoya yazılır.
- **Otomatik Yapıştırma (`Cmd + V`) ve Erişilebilirlik İzni:**
  - Pencere açılmadan önce `NSWorkspace::sharedWorkspace().frontmostApplication()` ile önceki uygulamanın `PID` değeri saklanır.
  - Seçim yapıldığında `NSRunningApplication::runningApplicationWithProcessIdentifier(pid)` ile hedef uygulama öne getirilir.
  - `ApplicationServices` çatısındaki `AXIsProcessTrusted()` kontrol edilir; izin varsa `CGEvent` ile sanal tuş `0x09` (`V`) + `CGEventFlagCommand` gönderilir. İzin yoksa uygulama çökmez, panoya kopyalar ve Ayarlar içinden doğrudan `x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility` ekranını açan bir buton sunar.
- **Menü Çubuğu Modu (`LSUIElement`):**
  - `Memo.app/Contents/Info.plist` içine `<key>LSUIElement</key><true/>` eklenerek uygulamanın Dock'ta kalabalık yapmadan yalnızca üst menü çubuğunda (tray) çalışması sağlanır.
- **Kendi Kopyaladığını Yoksayma (`IgnoreHash`):**
  - Uygulama panoya veri yazdığında oluşan SHA-256 özetini arka plan işçisine `ClipboardCmd::IgnoreHash` olarak gönderir; böylece kendi yapıştırdığı öğeyi yeni kopyalanmış gibi tekrar yakalamaz.

### Linux (`X11` & `Wayland`)
- Pencere sınıfı tespiti için `xdotool getactivewindow getwindowclassname`, otomatik yapıştırma için önce `xdotool key --clearmodifiers ctrl+v` (X11), başarısız olursa `wtype -M ctrl -k v -m ctrl` (Wayland) denenir; ikisi de kurulu değilse sessizce panoya kopyalama moduna düşer.
- Otomatik başlatma için `~/.config/autostart/memo.desktop` oluşturulur.

### Windows (`Win32` & `Inno Setup`)
- `AddClipboardFormatListener` (`WM_CLIPBOARDUPDATE`) ile sıfır polling.
- `build.rs` içinde `winres` ile `.ico` gömme ve `memo.manifest` ile `PerMonitorV2` HiDPI netliği.
- Kayıt Defteri (`HKCU\Software\Microsoft\Windows\CurrentVersion\Run`) üzerinden yönetici izni gerektirmeden otomatik başlatma.

---

## 5. Güvenlik ve Gizlilik Kuralları

Bir pano yöneticisinde en kritik konu şifre yöneticisi verilerini kaydetmemektir:
1. **macOS Gizli Pano Türleri:** `org.nspasteboard.ConcealedType`, `org.nspasteboard.TransientType`, `org.nspasteboard.AutoGeneratedType` ve `com.agilebits.onepassword` türlerinden biri panoda varsa kayıt tamamen atlanır.
2. **Windows Gizli Pano Bayrakları:** `ExcludeClipboardContentFromMonitorProcessing`, `Clipboard Viewer Ignore` ve `CanIncludeInClipboardHistory = 0` formatları kontrol edilir.
3. **Uygulama Kara Listesi:** `1Password`, `Bitwarden`, `KeePass`, `KeePassXC`, `Passwords`, `Keychain Access` varsayılan olarak kara listededir (`.exe` ve `.app` uzantıları normalize edilerek karşılaştırılır).

---

## 6. npm ile Native Rust Binary Dağıtımı (`package.json` & `bin/memo.js`)

> **Yaşanan hata (v0.2.0):** npm'e yalnızca ~50 KB'lık başlatıcı script yüklendi, içinde hiç binary yoktu. CI'daki `npm publish` adımı `NPM_TOKEN` tanımlı olmadığı için sessizce atlandı (`skipped`), bu yüzden v0.2.1 hiç yayınlanmadı. **Çözüm (v0.2.2):** `package.json` içine `"files": ["bin/**/*", "prebuilds/**/*", ...]` eklendi. `scripts/prepare-npm.js` (`prepublishOnly`) dört platformun binary'sini (`macos-arm64`, `macos-x64`, `linux-x64`, `windows-x64`) `prebuilds/` klasörüne koyuyor. CI ise bu binary'leri `dist/` klasöründen `prebuilds/` klasörüne kopyalayıp öyle yayınlıyor. Ayrıca prebuild binary'nin süreç adı `memo` değil `memo-macos-arm64` olduğu için `pgrep -x memo` çalışan kopyayı bulamıyordu. Bu yüzden süreç tespiti `ps -axo pid=,comm=` çıktısında bilinen dosya adlarını arayacak şekilde değiştirildi.

Kullanıcıların `npx memo-clipboard` veya `npm i -g memo-clipboard` ile Rust derleyicisine ihtiyaç duymadan uygulamayı kurabilmesi için uygulanan desen:

- **Sıfır npm Bağımlılığı:** `bin/memo.js` yalnızca yerleşik Node.js modüllerini (`https`, `fs`, `path`, `os`, `child_process`) kullanır; `node_modules` şişkinliği ve tedarik zinciri riski sıfırdır.
- **Platform/Mimari Eşlemesi:**
  - `win32` → `memo-windows-x64.exe` (`%LOCALAPPDATA%\Memo\memo.exe`)
  - `darwin` + `arm64` / `x64` → `memo-macos-arm64` / `memo-macos-x64` (`~/.local/bin/memo`)
  - `linux` → `memo-linux-x64` (`~/.local/bin/memo`)
- **GitHub Releases İndirme İncelikleri:**
  - GitHub Releases indirme linkleri AWS S3'e `HTTP 302` yönlendirmesi yapar; `https.get` içinde `res.statusCode >= 300 && res.statusCode < 400 && res.headers.location` mutlaka takip edilmelidir (maks. 5 yönlendirme sınırı ile).
  - İndirme bittiğinde Unix sistemlerde `fs.chmodSync(dest, 0o755)` verilmelidir.
  - Arka plan GUI uygulamasını başlatırken terminali kilitlememek için:
    ```js
    const child = spawn(exePath, process.argv.slice(2), {
      detached: true,
      stdio: "ignore",
    });
    child.unref();
    ```

---

## 7. GitHub Actions CI/CD ve Çoklu Platform Paketleme

### 1. Sürekli Entegrasyon (`.github/workflows/ci.yml`)
- `matrix.os: [windows-latest, ubuntu-latest, macos-latest]` ile her push/PR'da 3 işletim sisteminde `cargo test`, `cargo build --release` ve `node -c bin/memo.js` çalıştırılır.
- **Kritik Linux Bağımlılıkları:** `eframe`, `tray-icon` ve `global-hotkey` kütüphanelerinin Ubuntu runner üzerinde hatasız derlenmesi için şu paketler şarttır:
  ```bash
  sudo apt-get update
  sudo apt-get install -y \
    libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev \
    libxkbcommon-dev libgtk-3-dev libxdo-dev libayatana-appindicator3-dev
  ```

### 2. Sürüm ve Paketleme (`.github/workflows/release.yml`)
`v*` etiketi (tag) gönderildiğinde veya `workflow_dispatch` tetiklendiğinde otomatik üretilen paketler:
- **Windows:**
  - `memo-windows-x64.exe` (npm başlatıcısı için sabit isim) ve `Memo-Portable-<ver>.exe`.
  - `Inno Setup` (`installer/memo.iss`) ile `Memo-Setup-<ver>.exe` (`PrivilegesRequired=lowest` sayesinde UAC/admin şifresi istemeden `%LOCALAPPDATA%\Memo` dizinine kurar).
- **macOS (`arm64` + `x64`, Apple Developer ID İmzalama & Notarization):**
  - Apple `Developer ID Application` sertifikası (`.p12`) **uygulamaya özel değil, geliştirici hesabına (`Team ID`) aittir**; bir kez üretildikten sonra tüm macOS projelerinde (`storytel-client`, `memo` vb.) aynı 5 GitHub Actions Secret'ı (`CSC_LINK`, `CSC_KEY_PASSWORD`, `APPLE_ID`, `APPLE_TEAM_ID`, `APPLE_APP_SPECIFIC_PASSWORD`) ile doğrudan yeniden kullanılır.
  - GitHub Actions `macos-latest` üzerinde geçici keychain oluşturulurken `DeveloperIDG2CA.cer` ara sertifikası da import edilmeli ve `security list-keychains -d user -s` ile kullanıcı keychain listesine eklenmelidir.
  - Saf Rust binary'si Electron gibi V8 JIT izinlerine ihtiyaç duymadığı için doğrudan `--options runtime --timestamp` (Hardened Runtime) ile imzalanır; ardından `xcrun notarytool submit --wait` ve `xcrun stapler staple` ile `.dmg` üzerine notarization bileti zımbalanır (secret yoksa otomatik olarak ad-hoc `--sign -` moduna düşer).
  - Tek bir `assets/memo.png` dosyasından `sips` ve `iconutil -c icns` ile `.icns` uygulama ikonu üretilir; `aarch64-apple-darwin` (`arm64`) ve `x86_64-apple-darwin` (`x64`) hedeflerinin ikisi de derlenerek hem Apple Silicon hem Intel Mac paketleri çıkarılır.
- **Linux:**
  - `dpkg-deb --build` ile `.deb` paketi üretilir.
  - `appimagetool` ile `.AppImage` üretilirken GitHub Actions konteynerlerinde FUSE hatası almamak için `--appimage-extract-and-run` bayrağı kullanılır (`fuse libfuse2` paketleriyle birlikte).
- **Yayınlama (`publish-release` işi):**
  - Tüm platform çıktıları indirilir, `sha256sum * > SHA256SUMS.txt` oluşturulur.
  - `softprops/action-gh-release@v2` ile GitHub Release açılır.
  - `NPM_TOKEN` tanımlıysa aynı iş akışı sonunda otomatik olarak `npm publish --access public` çalıştırılır.

---

## 8. GitHub Pages Dağıtımı ve Dikkat Edilecek Tuzaklar

- Tanıtım sayfası, gizlilik politikası ve kullanım koşulları `docs/` dizininde (`index.html`, `privacy.html`, `terms.html`, `style.css`, `favicon.svg`) statik olarak tutulur.
- `.github/workflows/deploy-pages.yml` içinde `actions/upload-pages-artifact@v3` (`path: "docs"`) ve `actions/deploy-pages@v4` kullanılır (`permissions: pages: write, id-token: write`).
- **Önemli Tuzak:** GitHub arayüzünden Pages açılırken otomatik eklenen şablon iş akışları (`static.yml` gibi `path: '.'` yükleyen dosyalar) mevcut `deploy-pages.yml` (`path: 'docs'`) ile çakışır ve tüm kaynak kod dizinini site köküne yükleyebilir. Repoda **yalnızca tek bir Pages dağıtım workflow'u** (`path: "docs"`) bulunmalıdır.

---

## 9. Test Disiplini ve Canlı Doğrulama Yöntemleri

1. **Birim ve Entegrasyon Testleri (`cargo test`):**
   - `Database::open_in_memory()` ile diske dokunmadan milisaniyeler içinde dedup, retention koruması, klasör silme davranışı, Türkçe karakter araması, FTS5 + `LIKE` joker karakter kaçışı (`100%`), zengin metin (`HTML`/`RTF`) ve `Files` sorguları test edilir.
   - Kısayol tuş eşlemeleri (`egui::Key` → `VK` → `global_hotkey::Code`) ve gömülü PNG ikonlarının (`include_bytes!`) yüklenebilirliği birim testleriyle güvenceye alınır.
2. **Sıfır Uyarı Politikası:**
   - Her değişiklik sonrası `cargo clippy --all-targets -- -D warnings` çalıştırılarak ölü kod ve olası hatalar derleme aşamasında yakalanır.
3. **macOS Canlı Uçtan Uca Pano Testi:**
   - `pbcopy` ile UTF-8 Türkçe metin, URL, JSON ve Hex renk kopyalama.
   - `osascript` ile gerçek PNG görseli panoya basıp `images/` klasörüne yazıldığını doğrulama.
   - `swift -e` ile `NSPasteboard` üzerine `org.nspasteboard.ConcealedType` (şifre), `public.html` ve `NSFilenamesPboardType` yazıp SQLite üzerinden gizli verinin reddedildiğini ve zengin formatların yakalandığını doğrulama.
   - `ps -o pid,%cpu,rss` ile uygulama açıkken boşta CPU kullanımının `%0.0` olduğunu doğrulama.

---

## 10. Bir Sonraki Cross-Platform Proje İçin Hızlı Kontrol Listesi

- [ ] Ağır I/O, görsel işleme ve sistem sorgularını ilk günden arka plan thread'ine ayır; UI'ı yalnızca `mpsc` + `request_repaint()` ile olay güdümlü güncelle.
- [ ] SQLite kullanıyorsan `WAL` modunu aç, büyük ikili dosyaları (görsel/ses) DB dışındaki klasörde `<sha256>.ext` olarak sakla.
- [ ] Arama için FTS5 kullanırken girdi kelimelerini sanitize et ve kelime ortası eşleşmeler için kaçışlı (`ESCAPE '\'`) `LIKE` yedeği ekle.
- [ ] macOS arka plan thread'lerinde Objective-C API çağrılarını `autoreleasepool` içine al; menü çubuğu araçlarında `Info.plist`'e `LSUIElement` ekle.
- [ ] Şifre yöneticisi gizlilik türlerini (`ConcealedType` / `ExcludeClipboardContentFromMonitorProcessing`) her iki işletim sisteminde de filtrele.
- [ ] `bin/<cli>.js` npm sarmalayıcısında sıfır bağımlılık kullan, HTTP 302 yönlendirmelerini takip et ve GUI sürecini `detached: true` + `unref()` ile başlat.
- [ ] GitHub Actions `ubuntu-latest` üzerinde sistem tepsisi ve global kısayol için `libxdo-dev` ve `libayatana-appindicator3-dev` paketlerini kur; AppImage için `--appimage-extract-and-run` kullan.
- [ ] GitHub Pages için yalnızca `docs/` dizinini yayınlayan tek bir workflow dosyası bulundur.

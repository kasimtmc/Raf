# Raf

<p align="center">
  <a href="https://github.com/kasimtmc/KompozR"><img src="https://raw.githubusercontent.com/kasimtmc/KompozR/main/docs/badges/kompozr-badge-animated.svg" alt="Powered by KompozR · Written in Rust"></a>
</p>

Rust ile [KompozR](https://github.com/kasimtmc/KompozR) üzerinde **𐰖𐰆𐰺𐱃 / Yurt** projesi için yazılan bir dosya
yöneticisi. Önce Android; Linux ve Windows arkasından gelecek. Klasörler yerinde açılan bir ağaçta, iki panel yan yana
gezilir; arşivler, önizlemeler ve [Konrul](https://github.com/kasimtmc/Konrul) ile dosyaları diğer cihazlara gönderme
de gelecek.

English: [README.md](README.md).

## Durum

Yeni başladı. Klasörleri yerinde açılan bir ağaç gösteriyor: masaüstünde ev klasörünü ve sürücüleri, Android'de depolama birimlerini (bir kartla istenen "Tüm dosyalar" izniyle), her birinin boş alanıyla. İki paneli var, her biri kendi ağacıyla: geniş pencerede yan yana, telefonda birer birer, öbürü bir kaydırma ötede. Bir menü gizli dosyaları gösterip gizliyor ve sırayı seçiyor (ada, boyuta, tarihe ya da uzantıya göre; ters; önce klasörler).

Sırada: çift panel, gizli dosyalar, sıralama ve yer imleri; ardından dosya işlemleri,
önizlemeler, arşivler ve Konrul.

## Düzen

```text
app/                    uygulama (KompozR üzerinde): ekran, ağaç
  kompozResources/      metinler (İngilizce, Türkçe)
crates/raf-vfs/         konumlar: bir klasörün girdileri, ayrıntıları, sıralama
android/                Android projesi (uygulamanın kitaplığını gösteren KompozActivity)
```

## Derleme

Rust (kararlı; Cargo [KompozR](https://github.com/kasimtmc/KompozR)'ı `Cargo.toml`'un belirttiği etiketten alır, ya da
kendi `.cargo/config.toml`'unuzdaki bir `[patch]` ile yerel bir kopyayı kullanır); Android için SDK, NDK
29.0.14206865, `cargo-ndk` ve `aarch64-linux-android` hedefi. Uygulamanın Rust kitaplığını Gradle kendisi derler.

```bash
cargo test --workspace
cargo run -p raf                        # masaüstü
cd android && ./gradlew assembleDebug   # telefonun APK'sı (app/build/outputs/apk/debug/)
```

Yayın APK'sı, plyGround uygulamaları gibi Konrul'un anahtarıyla imzalanır: `./gradlew assembleRelease` için
`RAF_KEYSTORE`, `RAF_KEYSTORE_PASSWORD`, `RAF_KEY_ALIAS` ve `RAF_KEY_PASSWORD`.

## Lisans

GPL-3.0-or-later (bkz. [LICENSE](LICENSE)).

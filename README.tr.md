# Raf

<p align="center">
  <a href="https://github.com/kasimtmc/KompozR"><img src="https://raw.githubusercontent.com/kasimtmc/KompozR/main/docs/badges/kompozr-badge-animated.svg" alt="Powered by KompozR · Written in Rust"></a>
</p>

Rust ile [KompozR](https://github.com/kasimtmc/KompozR) üzerinde **𐰖𐰆𐰺𐱃 / Yurt** projesi için yazılan bir dosya
yöneticisi. Android'de ve Linux'ta çalışır; Windows arkasından gelecek. Klasörler yerler panelinin yanında sekmelerde gezilir,
dik tutulan telefonda sıkıştırılmış hâliyle; [Konrul](https://github.com/kasimtmc/Konrul) ile diğer cihazlarınızın
dosyaları da; geniş ekranda yan yana iki panelde. Dosyalar zip ya da tar.gz olarak
sıkıştırılabilir; arşiv açma gelecek.

English: [README.md](README.md).

## Durum

Sürüm 0.2.0 (bkz. [Kurulum](#kurulum)); kendini güncelliyor. Yerleri gösteriyor: masaüstünde ev klasörünü ve sürücüleri, Android'de depolama birimlerini (telefonun kendi deposu "Dahili depolama" adıyla; bir kartla istenen "Tüm dosyalar" izniyle ya da izin verilmezse sistemin seçicisinden seçilen bir klasörle), her birinin boş alanıyla. Dik tutulan telefonda aynı düzenin sıkıştırılmış hâli var: yerler sol kenardan çekilen (ya da ☰ ile açılan) buzlu bir çekmecede; sekmeler; geri, yukarı, yol, dokununca arama kutusuna genişleyen 🔍 ve ⓘ düğmeleriyle bir araç çubuğu; klasör, daha küçük simge ve yazıyla yan yana dört öğelik bir ızgara. Bir öğeye dokununca açılıyor, sağ üst köşesindeki soluk kutu onu seçiyor, bir şey seçiliyken araç çubuğunun altında kendi tonunda bir satır ona en çok yapılanları tutuyor (aç, tek bir klasörde yer imlerine ekle; kes, kopyala, çöpe at, ayrıntılar; birden çoğunda kalıcı sil de), uzun basmak onunla yapılabilecekleri sistemin yüzen araç çubuğunda açıyor (seçili değilse onu seçmeden, yalnız onun için), bir klasörden geri çıkınca hiçbir şey seçili kalmıyor; ayrıntılar alttan açılan buzlu bir sayfada çıkıyor; geri hareketi sekmenin geçmişinde geri gidiyor. Bilgisayarda, tablette ya da yan çevrilmiş geniş bir telefonda solda yerler (ev klasörü ve Resimler, Müzik gibi kendi klasörlerin, yer imleri, Depolama başlığı altında her biri doluluğuyla sürücüler; sağ kenarının ortasındaki, oku dönen bir tutamaç paneli simgelerine daraltır ve yeniden açar; sağ kenarı sürüklenerek genişletilip daraltılabilir, kenara çift tıklamak pencereye göre olan genişliğine döndürür), sağda sekmeler var; her sekme bir klasörü, adı ve sıralama menüsüyle birlikte liste, ayrıntılar (ad, boyut, değiştirilme tarihi, tür; liste darsa tarih ve tür gizlenir; sütun başlığına tıklayınca ona göre sıralanır) ya da büyük simgeli ızgara olarak gösterir (simge yerine resimlerin, videoların (bir karesi), kapağı olan şarkıların ve PDF'lerin (ilk sayfası) küçük resmi; diğer türlerin, listelerdeki gibi türüne göre renklendirilmiş simgesi; küçük resimler bir kez üretilip uygulamanın önbellek klasöründe tutuluyor, sonraki açılışta hemen geliyor); geri, ileri ve üst klasör düğmeleri, tıklanabilir parçalara bölünmüş yol çubuğu ve sağda açılıp kapanan bir ayrıntı paneli var (resimse önizlemesi, değilse büyük simgesi; seçilen öğenin adı, boyutu ve tarihi; onu açan, çöpe atan ve daha fazlasını sunan yuvarlak düğmeler: klasörü yeni sekmede açmak, aramada bulunanı kendi klasöründe göstermek, yolunu kopyalamak, kalıcı olarak silmek; türü, boyutu ya da içindekiler, oluşturulma ve değiştirilme tarihi, bağlantının hedefi, konumu); çift tıklayınca ya da Enter'a basınca klasöre girilir, dosya sistemin onun için seçtiği uygulamayla açılır; tıklarken Ctrl ya da Shift'e basarak, Ctrl+A ve Esc ile birden çok öğe seçilir ya da seçim kaldırılır; fare bir öğenin üstüne gelince sol üstünde çıkan seçim kutusu da onu seçime ekler ya da çıkarır. Geniş ekranda Ctrl+C, Ctrl+X ve Ctrl+V dosyaları sistem panosu üzerinden kopyalıyor, kesiyor ve yapıştırıyor; böylece başka dosya yöneticilerine de gidip geliyorlar. Kopyalama ve taşımalar arka planda sırayla çalışıyor; ne kadarının bittiğini gösteren bir çubuk ve durdurma düğmesi var. Aynı adda bir şey varsa Raf değiştirmeyi, ikisini de tutmayı, atlamayı ya da (iki klasörse) birleştirmeyi soruyor; tek öğe için ya da hepsi için. Bir dosya tamamlanana kadar gizli bir adla yazılıyor, bu yüzden durdurulan bir kopya yarım dosya bırakmıyor. Bilgisayarda Delete seçili öğeleri çöp kutusuna taşıyor (başka dosya yöneticileriyle ortak, freedesktop.org kuralındaki çöp kutusu); soldaki Çöp Kutusu'na bırakmak da öyle. Çöp Kutusu içindekileri asıl konumları ve atılma tarihleriyle listeliyor; seçilenleri geri yüklüyor, kalıcı olarak siliyor ya da çöp kutusunu boşaltıyor; kalıcı silmeden önce soruyor. Araç çubuğundaki arama kutusu (Ctrl+F onu açar), yazılanı yazıldıkça gösterilen klasörün ve alt klasörlerinin adlarında arıyor (i ile I, İ ile ı ayrımı yapmadan); sonuçlar her birinin nerede olduğunu gösteriyor, klasördeki öğeler gibi seçilip kopyalanabiliyor, sürüklenebiliyor ya da çöpe atılabiliyor; Esc ya da × aramayı kapatıyor. Son Kullanılanlar yeri, masaüstündeki uygulamaların son kullandığı dosya ve klasörleri (paylaştıkları freedesktop.org listesinden) en yenisi başta listeliyor. Sol panelin en altındaki Ayarlar gizli dosyaları, önce klasörleri ve görünümü, temayı (sistemdeki gibi, açık ya da koyu) ve renklerini (sistem okumaya izin veriyorsa duvar kağıdından, yoksa sistemin vurgu renginden; ya da Raf'ın kendi renkleri), dili (sistemin dili, Türkçe ya da İngilizce), Delete'in çöpe atmadan önce sorup sormayacağını ayarlıyor; Raf'ın sürümünü ve lisansını gösteriyor; bir kart daha yeni bir Raf çıkıp çıkmadığını denetliyor (elle ya da Raf açıldıktan kısa süre sonra ve sonra günde iki kez kendiliğinden) ve bu kopyayı sürümden güncelliyor (APK'yı Android'in yükleyicisiyle, AppImage'ı, Arch paketini, .deb'i, .rpm'i ya da .tar.gz'yi; bilgisayarda Yeniden başlat yenisini açıyor; Flatpak'ı Flatpak güncelliyor), dosyayı `SHA256SUMS` ile doğrulayarak. Shift+Delete seçilenleri sorduktan sonra kalıcı olarak siliyor. Dosyalar bir klasörün, soldaki bir yerin, bir sekmenin ya da yolun bir parçasının üstüne veya listeye sürüklenebiliyor; başka uygulamalardan da oraya bırakılabiliyor. Bırakılan dosyalar aynı diskteyse taşınıyor, başka diske kopyalanıyor (Ctrl ile her zaman kopyalanıyor). Bir menü gizli dosyaları gösterip gizliyor ve sırayı seçiyor (ada, boyuta, tarihe ya da uzantıya göre; ters; önce klasörler). Bir öğeye sağ tıklamak (tablette uzun basmak, her yerde Menü tuşu ya da Shift+F10) tıklanan yerde (Windows, macOS ve Android'de sistemin kendi menüsü, Linux'ta Raf'ın buzlu menüsü), seçilenlere uygulanan bir menü açıyor: aç, yeni sekmede aç, kes, kopyala, yeniden adlandır (tek öğe), sıkıştır (zip ya da tar.gz olarak, adı bir pencerede sorulur, kopyalama gibi arka planda), Konrul ile gönder (eşli, çevrimiçi cihazlardan birine), bir klasöre Konrul'dan yapıştır, klasörü özelleştir (dokuz renkten ve on altı simgeden biri; klasör simgesinde görünür, Raf'ın ayarlarında saklanır), yer imlerine ekle, kendi klasöründe göster, yolu kopyala, çöpe at, kalıcı olarak sil ve geniş ekranda özellikler (türü, boyutu ya da içindekiler, bağlantının hedefi, konumu, oluşturulma, değiştirilme ve erişilme tarihi, izinleri; birden çoğunda sayıları ve boyutları); klasörün boş yerine sağ tıklamak yeni oluştur (klasör, metin dosyası, boş dosya; Linux'ta sistemin seçicisinden seçilen bir dosyaya ya da dizine bağlantı; her birinin adı, alınmış ya da kullanılamaz adı söyleyen bir pencerede sorulur), yapıştır, Konrul'dan yapıştır (başka bir cihazda Konrul'un Dosyalar'ında kopyalanan ya da kesilenler, ya da en son gelen dosyalar; Konrul'da yapıştırılacak bir şey varken), tümünü seç, yolu kopyala ve geniş ekranda özellikler sunuyor; soldaki bir yere sağ tıklamak aç, yeni sekmede aç ve klasörse içine yapıştır, yer imlerine ekle (ya da kaldır) ve yolu kopyala sunuyor; ayrıntılardaki ⋮ menüsünde de aynıları var; yer imleri yerler arasında listeleniyor. Yalnız simgeden oluşan her düğme ne yaptığını bir araç ipucunda söylüyor; masaüstünde "…" ile kısaltılmış bir ad, fare üstünde durunca imlecin yanında tamamını gösteriyor. Raf, plyGround'un görünümünü izliyor: bilgisayarda pencere, sistemin kendi başlık çubuğunun altında buzlu cam gibi (sistem arkasını bulanıklaştırıyorsa: KDE Plasma, Windows 11, macOS; başka yerlerde yüzeyler opak kalıyor); Android'de arkasında yumuşak renkli bir resim var; açılır menüler (yuvarlak köşeli, ince kenarlı) ve diyaloglar da altlarındakini bulanıklaştıran buzlu cam (pencerenin kendi bulanıklığı olsun olmasın her yerde); seçilenler sıcak bir şeftali rengiyle, onay işaretleri maviyle gösteriliyor, ızgarada seçili kartın kenarı mavi ve onayı sağ üst köşesinde. Bilgisayarda pencere hep bu geniş düzende kalıyor ve gösterdiğinin sığmayacağı kadar küçültülemiyor; yerler, ayrıntı paneli ve klasör başlığı pencereyle büyüyüp küçülüyor, dar pencerede görünüm düğmeleri yol çubuğuna yer kalsın diye bir ⋮ menüsüne geçiyor. Yer imleri, seçilen klasörler ve klasörlerin nasıl gösterildiği (gizli dosyalar, sıra, görünüm, bilgi paneli, yerlerin daraltılmış olup olmadığı ve genişliği) Raf kapanıp açılınca korunuyor. [Konrul](https://github.com/kasimtmc/Konrul)'a eşleşmiş cihazlar (telefon, öteki bilgisayarlar) çevrimiçiyken ve Konrul burada çalışırken Cihazlar başlığı altında birer yer oluyor: her biri paylaştığı klasörde açılıyor (bilgisayarın "Dosyalarımı eşleşmiş cihazlarla paylaş" açıksa ev klasörü, Konrul'un orada tüm dosyalara erişimi varsa telefonun deposu), klasörleri öteki klasörler gibi sekmelerde geziliyor (resimleri, videoları (bir karesi) ve kapağı olan şarkıları, Konrul'un o cihazda yaptığı küçük resimleriyle; arama kutusu alt klasörlerini orada arıyor), bir resim ya da video [Sergi](https://github.com/kasimtmc/Sergi)'de açılıyor, bir şarkı [Tını](https://github.com/kasimtmc/Tini)'da çalıyor (burada kuruluysalar; Raf onu Konrul üzerinden onlara veriyor, onlar da o cihazdan kendileri okuyor), başka bir dosya önce alınıp sonra açılıyor (ne kadarının geldiğini bir çubuk gösteriyor), dosyalar bir cihazla bu cihaz arasında, bir cihazın içinde ya da bir cihazdan doğrudan başka bir cihaza (dosyalar buradan geçmeden) Konrul'un kendi aktarımlarıyla kopyalanıp kesilip yapıştırılıyor; bir cihazın öğeleri o cihazın kendi çöp kutusuna atılıyor (telefonda medya deposununkine, 30 gün duruyor), bir klasör okunamazsa Konrul'un cevabı sözle söyleniyor. Android'de Raf ekrandayken Konrul'un fırlatması seçili dosyaları alıyor (gösterilen sekmenin seçimini). Raf bir klasörle başlatılırsa onu açar; açıkken yeniden başlatılırsa klasörü açık olan Raf açar.

Sırada: arşiv açma (zip, tar, 7z; RAR dışarıdaki bir araçla); ardından Windows.

## Düzen

```text
app/                    uygulama (KompozR üzerinde): ekran, yerler, sekmeler
  kompozResources/      metinler (İngilizce, Türkçe)
crates/raf-vfs/         konumlar: bir klasörün girdileri, ayrıntıları, sıralama
android/                Android projesi (uygulamanın kitaplığını gösteren KompozActivity)
```

## Kurulum

Dosyalar [Sürümler sayfasında](https://github.com/kasimtmc/Raf/releases).

- **Android** (11 ya da daha yenisi, arm64): `raf-<sürüm>-android-arm64.apk`. plyGround'un öteki uygulamaları gibi
  Konrul'un anahtarıyla imzalı; bu yüzden buradan kurulmuş bir Raf'ı günceller ve Konrul'la konuşur. Başka bir
  anahtarla derlenmiş olanın önce kaldırılması gerekir.
- **Linux** (x86_64, glibc 2.35 ya da daha yenisi: Ubuntu 22.04, Debian 12, Fedora 36 ve sonrası, Arch; Flatpak için
  herhangi bir dağıtım): AppImage (yanında AppImage güncelleyicileri için `.zsync` ile), Flatpak (`flatpak install --user raf-<sürüm>-linux-x86_64.flatpak`), .deb, .rpm,
  Arch paketi (`sudo pacman -U raf-bin-<sürüm>-1-x86_64.pkg.tar.zst`) ya da .tar.gz (nasıl yerleştirileceğini içindeki `README.txt` anlatır). Vulkan ile, bilgisayarın kendi sürücüsüyle
  çizer.
- Diğer cihazlarınızın dosyaları için her cihazda [Konrul](https://github.com/kasimtmc/Konrul);
  [Sergi](https://github.com/kasimtmc/Sergi) ve [Tını](https://github.com/kasimtmc/Tini) kuruluysa onların resimlerini,
  videolarını ve şarkılarını açar.

Yanlarındaki `SHA256SUMS` dosyaları doğrular: `sha256sum -c --ignore-missing SHA256SUMS`.

## Derleme

Rust (kararlı; Cargo [KompozR](https://github.com/kasimtmc/KompozR)'ı `Cargo.toml`'un belirttiği etiketten alır, ya da
kendi `.cargo/config.toml`'unuzdaki bir `[patch]` ile yerel bir kopyayı kullanır); Android için SDK, NDK
29.0.14206865, `cargo-ndk` ve `aarch64-linux-android` hedefi. Uygulamanın Rust kitaplığını Gradle kendisi derler.

```bash
cargo test --workspace
cargo run -p raf                        # masaüstü
cd android && ./gradlew assembleDebug   # telefonun APK'sı (app/build/outputs/apk/debug/)
```

Hata ayıklama ve yayın APK'ları, plyGround uygulamaları gibi Konrul'un anahtarıyla imzalanır: `RAF_KEYSTORE`,
`RAF_KEYSTORE_PASSWORD`, `RAF_KEY_ALIAS` ve `RAF_KEY_PASSWORD`'den, bunlar yoksa `~/.android-keys/plyground.properties`
dosyasından (`storeFile`, `storePassword`, `keyAlias`, `keyPassword`). İkisi de yoksa yayın APK'sı imzasız çıkar,
hata ayıklama APK'sı Android'in hata ayıklama anahtarını alır.

Sürümler bir sürüm etiketinden GitHub Actions'ta derlenir: [docs/releasing.md](docs/releasing.md).

## Lisans

GPL-3.0-or-later (bkz. [LICENSE](LICENSE)). İkonlar Kryston Schwarze'nin [coolicons](https://github.com/krystonschwarze/coolicons)'unun bulk-round stili, MIT lisansıyla ([app/icons/coolicons/LICENSE](app/icons/coolicons/LICENSE)); Raf bu lisansı Ayarlar › Hakkında'da gösteriyor.
